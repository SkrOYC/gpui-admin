//! Startup completeness assertions over derived registrations (GA-F007, CAP-402).
//!
//! Runs once at application launch (fail-fast) so missing relation targets,
//! duplicate resource keys, empty/duplicate panel kind strings, and unknown
//! projection display zones surface as a clear, named panic at boot rather
//! than a mid-session surprise.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::derived::{
    DerivedResource, DerivedResourceMeta, MAX_FIELDSET_WIDTH, SUPPORTED_SNAPSHOT_FORMAT,
};
use crate::present::{DisplayZone, validate_zone};

/// A single panel kind claim registered at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelRegistration {
    /// Stable panel kind identifier (must be non-empty and unique across the app).
    pub kind: &'static str,
    /// Human-readable owner label (e.g. resource key or module name) for diagnostics.
    pub owner: &'static str,
}

impl PanelRegistration {
    /// Creates a panel kind registration claim.
    pub const fn new(kind: &'static str, owner: &'static str) -> Self {
        Self { kind, owner }
    }
}

/// A single display-zone claim registered at startup.
///
/// Composition code records zones extracted from typed projections here so the
/// boot sweep can reject unknown IANA names before the first window is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayZoneRegistration {
    /// Declared display zone.
    pub zone: DisplayZone,
    /// Human-readable owner label (usually the resource key and view) for diagnostics.
    pub owner: &'static str,
}

impl DisplayZoneRegistration {
    /// Creates a display-zone registration claim.
    pub const fn new(zone: DisplayZone, owner: &'static str) -> Self {
        Self { zone, owner }
    }
}

/// Complete set of derived resources, panel kinds, and display zones to validate at boot.
#[must_use]
#[derive(Clone, Debug, Default)]
pub struct RegistrationSet<'a> {
    /// Registered Snapshot-derived resources.
    pub resources: Vec<&'a DerivedResourceMeta>,
    /// Registered panel kind strings.
    pub panels: Vec<PanelRegistration>,
    /// Registered projection display-zone claims.
    pub display_zones: Vec<DisplayZoneRegistration>,
}

impl<'a> RegistrationSet<'a> {
    /// Creates an empty registration set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a `DerivedResource` type via its static `DERIVED` metadata.
    pub fn with_resource<R: DerivedResource + 'static>(mut self) -> Self {
        self.resources.push(R::derived_meta());
        self
    }

    /// Registers a `DerivedResourceMeta` directly.
    pub fn with_resource_meta(mut self, meta: &'a DerivedResourceMeta) -> Self {
        self.resources.push(meta);
        self
    }

    /// Registers a panel kind claim.
    pub fn with_panel(mut self, kind: &'static str, owner: &'static str) -> Self {
        self.panels.push(PanelRegistration::new(kind, owner));
        self
    }

    /// Registers one display-zone claim.
    pub fn with_display_zone(mut self, zone: DisplayZone, owner: &'static str) -> Self {
        self.display_zones
            .push(DisplayZoneRegistration::new(zone, owner));
        self
    }

    /// Registers every display-zone claim owned by one declaration.
    pub fn with_display_zones(
        mut self,
        zones: impl IntoIterator<Item = DisplayZone>,
        owner: &'static str,
    ) -> Self {
        self.display_zones.extend(
            zones
                .into_iter()
                .map(|zone| DisplayZoneRegistration::new(zone, owner)),
        );
        self
    }
}

/// A single startup completeness violation detected during the boot sweep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootAssertionError {
    /// A registered resource declared an empty or whitespace-only key.
    EmptyResourceKey {
        /// Zero-based index of the registration in the set.
        registration_index: usize,
    },
    /// Two registrations claimed the same resource key.
    DuplicateResourceKey {
        /// The colliding resource key.
        key: &'static str,
        /// Zero-based index of the first registration.
        first_index: usize,
        /// Zero-based index of the colliding registration.
        duplicate_index: usize,
    },
    /// A resource declared a relation whose target resource key is not registered.
    MissingRelationTarget {
        /// Source resource key declaring the relation.
        source_resource: &'static str,
        /// Field name carrying the relation on the source resource.
        relation_field: &'static str,
        /// Missing target resource key.
        missing_target: &'static str,
    },
    /// A panel registration declared an empty or whitespace-only kind string.
    EmptyPanelKind {
        /// Owner label of the offending panel registration.
        owner: &'static str,
    },
    /// Two panel registrations claimed the same panel kind string.
    DuplicatePanelKind {
        /// The colliding panel kind string.
        kind: &'static str,
        /// First claimant owner label.
        first_owner: &'static str,
        /// Second claimant owner label.
        second_owner: &'static str,
    },
    /// A resource registration carried an unsupported Snapshot format version.
    IncompatibleSnapshotFormat {
        /// Resource key with the mismatched format.
        resource: &'static str,
        /// Format version found on the registration.
        found: u32,
        /// Expected Snapshot format version.
        expected: u32,
    },
    /// A resource registration exceeded `FieldSet`'s 128-field capacity.
    FieldSetOverflow {
        /// Resource key exceeding the width limit.
        resource: &'static str,
        /// Declared field count.
        width: usize,
        /// Maximum supported width (`128`).
        max_width: usize,
    },
    /// A projection declared a named display zone that does not resolve in the
    /// IANA database available at boot.
    UnknownDisplayZone {
        /// Offending display zone.
        zone: DisplayZone,
        /// Owner label of the projection or composition entry declaring it.
        owner: &'static str,
    },
}

impl fmt::Display for BootAssertionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyResourceKey { registration_index } => write!(
                f,
                "resource registration #{registration_index} has an empty resource key"
            ),
            Self::DuplicateResourceKey {
                key,
                first_index,
                duplicate_index,
            } => write!(
                f,
                "duplicate resource key `{key}` (registered at index {first_index} and again at index {duplicate_index})"
            ),
            Self::MissingRelationTarget {
                source_resource,
                relation_field,
                missing_target,
            } => write!(
                f,
                "resource `{source_resource}` declares relation `{relation_field}` targeting missing resource `{missing_target}`"
            ),
            Self::EmptyPanelKind { owner } => {
                write!(
                    f,
                    "panel registration owned by `{owner}` has an empty panel kind"
                )
            }
            Self::DuplicatePanelKind {
                kind,
                first_owner,
                second_owner,
            } => write!(
                f,
                "panel kind `{kind}` claimed more than once (by `{first_owner}` and `{second_owner}`)"
            ),
            Self::IncompatibleSnapshotFormat {
                resource,
                found,
                expected,
            } => write!(
                f,
                "resource `{resource}` has incompatible snapshot format {found} (expected {expected})"
            ),
            Self::FieldSetOverflow {
                resource,
                width,
                max_width,
            } => write!(
                f,
                "resource `{resource}` declares {width} fields, exceeding FieldSet capacity of {max_width}"
            ),
            Self::UnknownDisplayZone { zone, owner } => write!(
                f,
                "projection display zone `{zone}` declared by `{owner}` does not resolve to an IANA time zone"
            ),
        }
    }
}

impl std::error::Error for BootAssertionError {}

/// Validates a [`RegistrationSet`] and returns every boot violation found.
///
/// Collects all violations in a single deterministic sweep so startup failures
/// report the complete picture rather than hiding subsequent issues.
pub fn check_boot_registrations(set: &RegistrationSet<'_>) -> Result<(), Vec<BootAssertionError>> {
    let mut errors = Vec::new();
    let mut seen_resources: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut registered_keys: BTreeSet<&'static str> = BTreeSet::new();

    for (index, meta) in set.resources.iter().enumerate() {
        if meta.key.trim().is_empty() {
            errors.push(BootAssertionError::EmptyResourceKey {
                registration_index: index,
            });
            continue;
        }
        if let Some(&first_index) = seen_resources.get(meta.key) {
            errors.push(BootAssertionError::DuplicateResourceKey {
                key: meta.key,
                first_index,
                duplicate_index: index,
            });
        } else {
            seen_resources.insert(meta.key, index);
            registered_keys.insert(meta.key);
        }

        if meta.snapshot_format != SUPPORTED_SNAPSHOT_FORMAT {
            errors.push(BootAssertionError::IncompatibleSnapshotFormat {
                resource: meta.key,
                found: meta.snapshot_format,
                expected: SUPPORTED_SNAPSHOT_FORMAT,
            });
        }

        if !meta.is_valid_fieldset_width() {
            errors.push(BootAssertionError::FieldSetOverflow {
                resource: meta.key,
                width: meta.fieldset_width,
                max_width: MAX_FIELDSET_WIDTH,
            });
        }
    }

    for meta in &set.resources {
        if meta.key.trim().is_empty() {
            continue;
        }
        for rel in meta.relations {
            if !registered_keys.contains(rel.target_key) {
                errors.push(BootAssertionError::MissingRelationTarget {
                    source_resource: meta.key,
                    relation_field: rel.via_field,
                    missing_target: rel.target_key,
                });
            }
        }
    }

    let mut seen_panels: BTreeMap<&'static str, &'static str> = BTreeMap::new();
    for panel in &set.panels {
        if panel.kind.trim().is_empty() {
            errors.push(BootAssertionError::EmptyPanelKind { owner: panel.owner });
            continue;
        }
        if let Some(&first_owner) = seen_panels.get(panel.kind) {
            errors.push(BootAssertionError::DuplicatePanelKind {
                kind: panel.kind,
                first_owner,
                second_owner: panel.owner,
            });
        } else {
            seen_panels.insert(panel.kind, panel.owner);
        }
    }

    for registration in &set.display_zones {
        if validate_zone(registration.zone).is_err() {
            errors.push(BootAssertionError::UnknownDisplayZone {
                zone: registration.zone,
                owner: registration.owner,
            });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Fail-fast boot assertion sweep over derived registrations (CAP-402).
///
/// Panics at startup with every violation named if any resource key collides,
/// any declared relation target is unregistered, any panel kind string is
/// empty or claimed more than once, or any named projection display zone does
/// not resolve.
pub fn assert_boot_registrations(set: &RegistrationSet<'_>) {
    if let Err(errors) = check_boot_registrations(set) {
        let mut msg = format!(
            "gpui-admin startup assertion failed with {} violation(s):",
            errors.len()
        );
        for err in &errors {
            msg.push_str("\n  - ");
            msg.push_str(&err.to_string());
        }
        panic!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::derived::{DerivedFieldKind, DerivedFieldMeta, DerivedRelationMeta};

    const USER_FIELDS: &[DerivedFieldMeta] = &[
        DerivedFieldMeta {
            name: "id",
            variant: "Id",
            index: 0,
            nullable: false,
            server_owned: true,
            unique: true,
            kind: DerivedFieldKind::I64,
        },
        DerivedFieldMeta {
            name: "org_id",
            variant: "OrgId",
            index: 1,
            nullable: false,
            server_owned: false,
            unique: false,
            kind: DerivedFieldKind::I64,
        },
    ];

    const USER_RELS: &[DerivedRelationMeta] = &[DerivedRelationMeta {
        via_field: "org_id",
        target_key: "orgs",
        self_ref: false,
    }];

    const USERS_META: DerivedResourceMeta = DerivedResourceMeta {
        key: "users",
        binding: "mock",
        snapshot_format: SUPPORTED_SNAPSHOT_FORMAT,
        fields: USER_FIELDS,
        relations: USER_RELS,
        fieldset_width: 2,
    };

    const ORGS_META: DerivedResourceMeta = DerivedResourceMeta {
        key: "orgs",
        binding: "mock",
        snapshot_format: SUPPORTED_SNAPSHOT_FORMAT,
        fields: &[],
        relations: &[],
        fieldset_width: 0,
    };

    #[test]
    fn valid_registration_set_passes_boot_sweep() {
        let set = RegistrationSet::new()
            .with_resource_meta(&USERS_META)
            .with_resource_meta(&ORGS_META)
            .with_panel("resource.users.list", "users")
            .with_panel("resource.orgs.list", "orgs");

        assert_eq!(check_boot_registrations(&set), Ok(()));
        assert_boot_registrations(&set);
    }

    #[test]
    fn missing_relation_target_fails_naming_source_relation_and_target() {
        let set = RegistrationSet::new().with_resource_meta(&USERS_META);
        let errs = check_boot_registrations(&set).expect_err("missing orgs target");
        assert_eq!(
            errs,
            vec![BootAssertionError::MissingRelationTarget {
                source_resource: "users",
                relation_field: "org_id",
                missing_target: "orgs",
            }]
        );
        let text = errs[0].to_string();
        assert!(text.contains("users"), "{text}");
        assert!(text.contains("org_id"), "{text}");
        assert!(text.contains("orgs"), "{text}");
    }

    #[test]
    #[should_panic(
        expected = "resource `users` declares relation `org_id` targeting missing resource `orgs`"
    )]
    fn assert_boot_registrations_panics_fast_on_missing_relation_target() {
        let set = RegistrationSet::new().with_resource_meta(&USERS_META);
        assert_boot_registrations(&set);
    }

    #[test]
    fn duplicate_resource_key_is_rejected() {
        let set = RegistrationSet::new()
            .with_resource_meta(&ORGS_META)
            .with_resource_meta(&ORGS_META);
        let errs = check_boot_registrations(&set).expect_err("duplicate key");
        assert_eq!(
            errs,
            vec![BootAssertionError::DuplicateResourceKey {
                key: "orgs",
                first_index: 0,
                duplicate_index: 1,
            }]
        );
    }

    #[test]
    fn empty_and_duplicate_panel_kinds_are_rejected() {
        let set = RegistrationSet::new()
            .with_resource_meta(&ORGS_META)
            .with_panel("   ", "bad_panel")
            .with_panel("resource.orgs.list", "orgs_a")
            .with_panel("resource.orgs.list", "orgs_b");

        let errs = check_boot_registrations(&set).expect_err("panel errors");
        assert_eq!(
            errs,
            vec![
                BootAssertionError::EmptyPanelKind { owner: "bad_panel" },
                BootAssertionError::DuplicatePanelKind {
                    kind: "resource.orgs.list",
                    first_owner: "orgs_a",
                    second_owner: "orgs_b",
                },
            ]
        );
    }

    #[test]
    fn self_referential_relation_passes_when_resource_is_registered() {
        const SELF_RELS: &[DerivedRelationMeta] = &[DerivedRelationMeta {
            via_field: "parent_id",
            target_key: "categories",
            self_ref: true,
        }];
        const CATEGORIES_META: DerivedResourceMeta = DerivedResourceMeta {
            key: "categories",
            binding: "mock",
            snapshot_format: SUPPORTED_SNAPSHOT_FORMAT,
            fields: &[],
            relations: SELF_RELS,
            fieldset_width: 0,
        };
        let set = RegistrationSet::new().with_resource_meta(&CATEGORIES_META);
        assert_eq!(check_boot_registrations(&set), Ok(()));
    }

    #[test]
    fn unknown_display_zone_is_rejected_with_boot_variant() {
        let set = RegistrationSet::new()
            .with_display_zone(DisplayZone::Named("Missing/Zone"), "users.list");
        let errs = check_boot_registrations(&set).expect_err("unknown display zone");
        assert_eq!(
            errs,
            vec![BootAssertionError::UnknownDisplayZone {
                zone: DisplayZone::Named("Missing/Zone"),
                owner: "users.list",
            }]
        );
    }

    #[test]
    fn valid_machine_and_named_display_zones_pass_boot_sweep() {
        let set = RegistrationSet::new().with_display_zones(
            [
                DisplayZone::Machine,
                DisplayZone::Named("UTC"),
                DisplayZone::Named("Europe/Berlin"),
            ],
            "users.list",
        );
        assert_eq!(check_boot_registrations(&set), Ok(()));
    }
}
