//! Display-zone vocabulary and private zone resolution.

use std::fmt;

use jiff::tz::TimeZone;

/// The zone in which an aware timestamp is presented.
///
/// `Machine` is the default: the Operator's machine zone, resolved once when a
/// [`PresentationContext`](super::PresentationContext) is built and again when
/// that context refreshes its machine zone. `Named` is an IANA Time Zone
/// Database name declared by an Adopter; `"UTC"` is a valid name.
///
/// This enum intentionally has no owned-name variant at P0. Projection
/// declarations are static Rust values, so a borrowed static name is enough
/// and keeps a `Projection` cheap to copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum DisplayZone {
    /// The Operator's machine zone.
    #[default]
    Machine,
    /// A declared IANA zone name, for example `"America/New_York"` or
    /// `"UTC"`.
    Named(&'static str),
}

impl fmt::Display for DisplayZone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Machine => f.write_str("machine"),
            Self::Named(name) => f.write_str(name),
        }
    }
}

/// Error returned when a declared IANA zone name cannot be resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown display zone `{name}`")]
pub struct UnknownDisplayZone {
    name: &'static str,
}

impl UnknownDisplayZone {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self { name }
    }

    /// The zone name that could not be resolved.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }
}

/// Validates a declared display zone against the zone database.
///
/// `Machine` is always structurally valid: its runtime resolution can fall
/// back to UTC without making boot fail. A `Named` zone must resolve to a real
/// IANA entry. The reserved `Etc/Unknown` zone is rejected because it is a
/// failure marker rather than a declared civil-time zone.
///
/// Resolution prefers the system zoneinfo database through `jiff` and falls
/// back to the bundled IANA database compiled into this crate.
pub fn validate_zone(zone: DisplayZone) -> Result<(), UnknownDisplayZone> {
    match zone {
        DisplayZone::Machine => Ok(()),
        DisplayZone::Named(name) => resolve_named_zone(name).map(|_| ()),
    }
}

pub(crate) fn resolve_zone_name(name: &str) -> Result<TimeZone, ()> {
    match TimeZone::get(name) {
        Ok(zone) if !zone.is_unknown() => Ok(zone),
        _ => Err(()),
    }
}

pub(crate) fn resolve_named_zone(name: &'static str) -> Result<TimeZone, UnknownDisplayZone> {
    resolve_zone_name(name).map_err(|()| UnknownDisplayZone { name })
}

/// Fully prepared zone data used by formatting and parsing. Keeping the `jiff`
/// zone here prevents the private zone engine from appearing in the public API.
#[derive(Clone)]
pub(crate) struct ZoneResolution {
    pub(crate) zone: TimeZone,
    pub(crate) canonical_name: String,
    pub(crate) label: String,
    pub(crate) machine_unavailable: bool,
    /// Whether the declared zone itself resolved. UTC fallback caused by an
    /// unavailable machine zone is still valid parse semantics; an invalid
    /// named zone is not.
    pub(crate) valid: bool,
}

impl ZoneResolution {
    pub(crate) fn named(name: &'static str) -> Result<Self, UnknownDisplayZone> {
        let zone = resolve_named_zone(name)?;
        Ok(Self::from_named_zone(name, zone, false))
    }

    pub(crate) fn named_ref(name: &str) -> Result<Self, ()> {
        let zone = resolve_zone_name(name)?;
        Ok(Self::from_named_zone(name, zone, false))
    }

    pub(crate) fn from_named_zone(
        declared_name: &str,
        zone: TimeZone,
        machine_unavailable: bool,
    ) -> Self {
        let canonical_name = zone
            .iana_name()
            .map_or_else(|| declared_name.to_owned(), str::to_owned);
        Self {
            zone,
            label: canonical_name.clone(),
            canonical_name,
            machine_unavailable,
            valid: true,
        }
    }

    pub(crate) fn utc_fallback(label: String, machine_unavailable: bool) -> Self {
        Self {
            zone: TimeZone::UTC,
            canonical_name: "UTC".to_owned(),
            label,
            machine_unavailable,
            valid: true,
        }
    }

    pub(crate) fn unknown_named(name: &'static str) -> Self {
        let mut resolution = Self::utc_fallback(format!("UTC (unknown zone: {name})"), false);
        resolution.valid = false;
        resolution
    }
}

/// The machine-zone half of a [`PresentationContext`](super::PresentationContext).
#[derive(Clone)]
pub(crate) enum MachineZoneResolution {
    /// A usable machine zone. `injected_name` is present only for the
    /// deterministic constructor; normal construction uses the name detected
    /// by `jiff` when one is available.
    Resolved {
        zone: TimeZone,
        injected_name: Option<&'static str>,
    },
    /// No machine zone could be resolved. Formatting falls back to UTC.
    Unavailable,
}

impl MachineZoneResolution {
    pub(crate) fn system() -> Self {
        match TimeZone::try_system() {
            Ok(zone) if !zone.is_unknown() => Self::Resolved {
                zone,
                injected_name: None,
            },
            _ => Self::Unavailable,
        }
    }

    pub(crate) fn injected(name: Option<&'static str>) -> Self {
        let Some(name) = name else {
            return Self::Unavailable;
        };
        match resolve_named_zone(name) {
            Ok(zone) => Self::Resolved {
                zone,
                injected_name: Some(name),
            },
            Err(_) => Self::Unavailable,
        }
    }

    pub(crate) fn as_zone_resolution(&self) -> ZoneResolution {
        match self {
            Self::Resolved {
                zone,
                injected_name,
            } => {
                let canonical_name = zone.iana_name().map_or_else(
                    || injected_name.map_or_else(|| "Etc/Unknown".to_owned(), str::to_owned),
                    str::to_owned,
                );
                let label = zone
                    .iana_name()
                    .map_or_else(|| canonical_name.clone(), str::to_owned);
                ZoneResolution {
                    zone: zone.clone(),
                    canonical_name,
                    label,
                    machine_unavailable: false,
                    valid: true,
                }
            }
            Self::Unavailable => {
                ZoneResolution::utc_fallback(super::MACHINE_ZONE_UNAVAILABLE_LABEL.to_owned(), true)
            }
        }
    }

    pub(crate) fn label(&self) -> String {
        match self {
            Self::Resolved {
                zone,
                injected_name,
            } => injected_name.map_or_else(
                || {
                    zone.iana_name()
                        .map_or_else(|| "machine zone".to_owned(), str::to_owned)
                },
                str::to_owned,
            ),
            Self::Unavailable => super::MACHINE_ZONE_UNAVAILABLE_LABEL.to_owned(),
        }
    }
}

impl fmt::Debug for MachineZoneResolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolved { injected_name, .. } => f
                .debug_struct("MachineZoneResolution::Resolved")
                .field("label", &self.label())
                .field("injected_name", injected_name)
                .finish(),
            Self::Unavailable => f.write_str("MachineZoneResolution::Unavailable"),
        }
    }
}
