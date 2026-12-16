//! Boot-time presentation context.

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use jiff::tz::TimeZone;

use super::decimal::{self, DecimalSpec};
use super::error::ParseIssue;
use super::temporal;
use super::types::{FormattedValue, PresentationKind, PresentationValue};
use super::zone::{
    DisplayZone, MachineZoneResolution, UnknownDisplayZone, ZoneResolution, resolve_named_zone,
};

/// Presentation algorithm revision selected for a context.
///
/// `Canonical` is the only P0 policy. The enum is non-exhaustive so a future
/// localized or compact policy can be added without making downstream matches a
/// breaking-change trap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PresentationPolicy {
    /// Canonical RFC 9557 / ISO 8601 / exact-decimal presentation.
    #[default]
    Canonical,
}

/// Presentation state built once at boot.
///
/// The context resolves the machine zone and every declared named zone at boot,
/// carries the active [`PresentationPolicy`], and exposes a generation counter
/// that changes when [`Self::refresh_machine_zone`] is called. Formatting is
/// total: an unavailable machine zone falls back to UTC with the exact label
/// `"UTC (machine zone unavailable)"` and emits one warning per machine-zone
/// generation. Parsing returns typed values or a structured [`ParseIssue`].
pub struct PresentationContext {
    policy: PresentationPolicy,
    generation: AtomicU64,
    machine: RwLock<MachineZoneResolution>,
    named_zones: BTreeMap<&'static str, Option<TimeZone>>,
    machine_unavailable_warned: AtomicBool,
}

impl PresentationContext {
    /// Builds a context from the host machine zone and the canonical P0 policy.
    ///
    /// Machine-zone detection uses `jiff`'s system-zoneinfo path first, with
    /// the bundled IANA database available as the civil-time rule fallback. If
    /// no usable machine zone exists, the context remains valid and marks the
    /// machine zone unavailable.
    #[must_use]
    pub fn new() -> Self {
        Self::from_machine_resolution(MachineZoneResolution::system())
    }

    /// Builds a deterministic context with an optional injected machine-zone
    /// name.
    ///
    /// `None` deliberately models machine-zone detection failure. This
    /// constructor is primarily for deterministic core tests; production boot
    /// code should use [`Self::new`].
    #[must_use]
    pub fn with_machine_zone(machine_zone: Option<&'static str>) -> Self {
        Self::from_machine_resolution(MachineZoneResolution::injected(machine_zone))
    }

    /// Alias of [`Self::with_machine_zone`] using the explicit `name` wording.
    #[must_use]
    pub fn with_machine_zone_name(name: Option<&'static str>) -> Self {
        Self::with_machine_zone(name)
    }

    fn from_machine_resolution(machine: MachineZoneResolution) -> Self {
        Self {
            policy: PresentationPolicy::Canonical,
            generation: AtomicU64::new(0),
            machine: RwLock::new(machine),
            named_zones: BTreeMap::new(),
            machine_unavailable_warned: AtomicBool::new(false),
        }
    }

    /// The policy selected for this context. P0 always returns
    /// [`PresentationPolicy::Canonical`].
    #[must_use]
    pub const fn policy(&self) -> PresentationPolicy {
        self.policy
    }

    fn machine_snapshot(&self) -> MachineZoneResolution {
        match self.machine.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn replace_machine(&self, machine: MachineZoneResolution) {
        match self.machine.write() {
            Ok(mut guard) => *guard = machine,
            Err(poisoned) => *poisoned.into_inner() = machine,
        }
    }

    /// Machine-zone generation. This starts at zero and increments every time
    /// [`Self::refresh_machine_zone`] runs.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Label currently used for [`DisplayZone::Machine`].
    #[must_use]
    pub fn machine_zone_label(&self) -> String {
        self.machine_snapshot().label()
    }

    /// Total label lookup for any display zone.
    ///
    /// Valid named zones use their canonical zone name. An unvalidated or
    /// invalid name falls back to UTC text internally and receives an explicit
    /// fallback label; boot validation is still the place where invalid
    /// declared zones become boot failures.
    #[must_use]
    pub fn zone_label(&self, zone: DisplayZone) -> String {
        self.zone_resolution(zone).label
    }

    /// Re-resolves the host machine zone and increments [`Self::generation`].
    ///
    /// This hook exists for OS-level zone changes. P0 boot normally constructs
    /// one context and does not call it. Refreshing also resets the once-only
    /// machine-zone-unavailable warning for the new generation. Interior
    /// mutability lets a shell refresh the shared boot context on window
    /// activation without invalidating existing references to it.
    pub fn refresh_machine_zone(&self) {
        self.refresh_with_resolution(MachineZoneResolution::system());
    }

    #[cfg(test)]
    pub(crate) fn with_machine_resolution(machine: MachineZoneResolution) -> Self {
        Self::from_machine_resolution(machine)
    }

    #[cfg(test)]
    pub(crate) fn refresh_machine_zone_with(&self, machine_zone: Option<&'static str>) {
        self.refresh_with_resolution(MachineZoneResolution::injected(machine_zone));
    }

    #[cfg(test)]
    pub(crate) fn refresh_machine_zone_resolution(&self, machine: MachineZoneResolution) {
        self.refresh_with_resolution(machine);
    }

    fn refresh_with_resolution(&self, machine: MachineZoneResolution) {
        self.replace_machine(machine);
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.machine_unavailable_warned
            .store(false, Ordering::Relaxed);
    }

    /// Validates and resolves declared zones at boot.
    ///
    /// Every valid named zone is cached in the context. All distinct invalid
    /// names are returned, allowing boot aggregation to report every bad
    /// declaration rather than stopping at the first one.
    pub fn validate_zones<I, Z>(&mut self, zones: I) -> Result<(), Vec<UnknownDisplayZone>>
    where
        I: IntoIterator<Item = Z>,
        Z: Borrow<DisplayZone>,
    {
        let mut errors = Vec::new();
        for zone in zones {
            let DisplayZone::Named(name) = *zone.borrow() else {
                continue;
            };
            let resolution = match self.named_zones.entry(name) {
                Entry::Occupied(entry) => entry.get().clone(),
                Entry::Vacant(entry) => entry.insert(resolve_named_zone(name).ok()).clone(),
            };
            if resolution.is_none()
                && !errors
                    .iter()
                    .any(|error: &UnknownDisplayZone| error.name() == name)
            {
                errors.push(UnknownDisplayZone::new(name));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn zone_resolution(&self, zone: DisplayZone) -> ZoneResolution {
        match zone {
            DisplayZone::Machine => self.machine_snapshot().as_zone_resolution(),
            DisplayZone::Named(name) => match self.named_zones.get(name) {
                Some(Some(cached)) => ZoneResolution::from_named_zone(name, cached.clone(), false),
                Some(None) => ZoneResolution::unknown_named(name),
                None => ZoneResolution::named(name)
                    .unwrap_or_else(|_| ZoneResolution::unknown_named(name)),
            },
        }
    }

    fn warn_machine_zone_unavailable_once(&self, resolution: &ZoneResolution) {
        if !resolution.machine_unavailable {
            return;
        }
        if !self
            .machine_unavailable_warned
            .swap(true, Ordering::Relaxed)
        {
            tracing::warn!(
                zone_label = %resolution.label,
                "machine zone unavailable; rendering aware timestamps in UTC fallback"
            );
        }
    }

    /// Formats one scalar with the canonical policy.
    ///
    /// This function is total for every representable input. Naive temporal
    /// values never consult the supplied zone. Aware timestamps are rendered in
    /// the supplied zone and carry their zone label separately from the cell
    /// text.
    #[must_use]
    pub fn format(&self, value: impl Into<PresentationValue>, zone: DisplayZone) -> FormattedValue {
        let value = value.into();
        match value {
            PresentationValue::TimestampAware(value) => {
                let resolution = self.zone_resolution(zone);
                self.warn_machine_zone_unavailable_once(&resolution);
                temporal::format_timestamp_aware_value(value, &resolution)
            }
            PresentationValue::TimestampNaive(value) => FormattedValue::unzoned(
                temporal::format_naive_value(value, ' '),
                temporal::format_naive_value(value, 'T'),
            ),
            PresentationValue::Date(value) => {
                let text = temporal::format_date_value(value);
                FormattedValue::unzoned(text.clone(), text)
            }
            PresentationValue::Time(value) => {
                let text = temporal::format_time_value(value);
                FormattedValue::unzoned(text.clone(), text)
            }
            PresentationValue::Decimal(value) => {
                let text = decimal::format_decimal_value(value);
                FormattedValue::unzoned(text.clone(), text)
            }
            PresentationValue::I32(value) => {
                let text = value.to_string();
                FormattedValue::unzoned(text.clone(), text)
            }
            PresentationValue::I64(value) => {
                let text = value.to_string();
                FormattedValue::unzoned(text.clone(), text)
            }
            PresentationValue::F64(value) => {
                let text = value.to_string();
                FormattedValue::unzoned(text.clone(), text)
            }
        }
    }

    /// Alias of [`Self::format`] with argument order that mirrors projections.
    #[must_use]
    pub fn format_in_zone(
        &self,
        zone: DisplayZone,
        value: impl Into<PresentationValue>,
    ) -> FormattedValue {
        self.format(value, zone)
    }

    /// Formats and returns only Operator-visible cell text.
    #[must_use]
    pub fn display_text(&self, value: impl Into<PresentationValue>, zone: DisplayZone) -> String {
        self.format(value, zone).into_text()
    }

    /// Formats and returns only policy-independent canonical value text.
    #[must_use]
    pub fn canonical_text(&self, value: impl Into<PresentationValue>, zone: DisplayZone) -> String {
        self.format(value, zone).into_canonical()
    }

    /// Parses Operator-entered or canonical text for one scalar kind.
    ///
    /// Naive temporal kinds never consult the zone. Aware input with an
    /// explicit numeric offset or `Z` denotes an exact instant. Aware input
    /// without an offset is interpreted in the effective zone: the bracketed
    /// zone annotation if present, otherwise the supplied display zone. DST
    /// gaps and folds return structured errors instead of choosing a side.
    pub fn parse(
        &self,
        kind: PresentationKind,
        raw: &str,
        zone: DisplayZone,
    ) -> Result<PresentationValue, ParseIssue> {
        match kind {
            PresentationKind::TimestampAware => {
                let resolution = self.zone_resolution(zone);
                if !resolution.valid {
                    return Err(ParseIssue::UnknownZone {
                        zone: zone.to_string(),
                    });
                }
                temporal::parse_timestamp_aware_value(raw, &resolution)
                    .map(PresentationValue::TimestampAware)
            }
            PresentationKind::TimestampNaive => {
                temporal::parse_timestamp_naive_value(raw).map(PresentationValue::TimestampNaive)
            }
            PresentationKind::Date => temporal::parse_date_value(raw).map(PresentationValue::Date),
            PresentationKind::Time => temporal::parse_time_value(raw).map(PresentationValue::Time),
            PresentationKind::Decimal => self
                .parse_decimal(raw, DecimalSpec::UNCONSTRAINED)
                .map(PresentationValue::Decimal),
            PresentationKind::I32 => {
                raw.parse::<i32>()
                    .map(PresentationValue::I32)
                    .map_err(|_| ParseIssue::Syntax {
                        kind,
                        input: raw.to_owned(),
                        detail: "expected a base-10 32-bit integer",
                    })
            }
            PresentationKind::I64 => {
                raw.parse::<i64>()
                    .map(PresentationValue::I64)
                    .map_err(|_| ParseIssue::Syntax {
                        kind,
                        input: raw.to_owned(),
                        detail: "expected a base-10 64-bit integer",
                    })
            }
            PresentationKind::F64 => {
                raw.parse::<f64>()
                    .map(PresentationValue::F64)
                    .map_err(|_| ParseIssue::Syntax {
                        kind,
                        input: raw.to_owned(),
                        detail: "expected a finite or special 64-bit float literal",
                    })
            }
        }
    }

    /// Parses exact decimal text with captured precision/scale metadata.
    ///
    /// This always uses exact decimal parsing; decimal input never crosses a
    /// binary floating-point representation.
    pub fn parse_decimal(
        &self,
        raw: &str,
        spec: DecimalSpec,
    ) -> Result<rust_decimal::Decimal, ParseIssue> {
        decimal::parse_decimal_value(raw, spec)
    }
}

impl Default for PresentationContext {
    fn default() -> Self {
        Self::new()
    }
}

/// Cloning snapshots machine zone and generation; share `Arc<PresentationContext>` for live refreshes.
impl Clone for PresentationContext {
    fn clone(&self) -> Self {
        Self {
            policy: self.policy,
            generation: AtomicU64::new(self.generation()),
            machine: RwLock::new(self.machine_snapshot()),
            named_zones: self.named_zones.clone(),
            machine_unavailable_warned: AtomicBool::new(
                self.machine_unavailable_warned.load(Ordering::Relaxed),
            ),
        }
    }
}

impl fmt::Debug for PresentationContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PresentationContext")
            .field("policy", &self.policy)
            .field("generation", &self.generation)
            .field("machine_zone_label", &self.machine_zone_label())
            .finish_non_exhaustive()
    }
}
