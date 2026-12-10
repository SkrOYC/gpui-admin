//! Runtime metadata and trait glue emitted by `gpui-admin-macros` (B4).
//!
//! Derivation macros expand committed Snapshot tokens (`schema.rs`, format 2)
//! into [`Resource`] / [`FieldIdent`] implementations, `Create<Record>`
//! payloads, and [`DerivedResource`] metadata tables consumed by the boot
//! assertion sweep (`crate::registry::assert`) and runtime introspection.

use crate::provider::{FieldIdent, Resource};

/// Current Schema Snapshot format version accepted by derivation (format 2).
pub const SUPPORTED_SNAPSHOT_FORMAT: u32 = 2;

/// Maximum number of fields supported by `FieldSet<F>`'s `u128` bitmask.
pub const MAX_FIELDSET_WIDTH: usize = 128;

/// Type-faithful scalar kind mirrored from a format-2 Schema Snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DerivedFieldKind {
    /// Boolean scalar.
    Bool,
    /// Signed 32-bit integer.
    I32,
    /// Signed 64-bit integer.
    I64,
    /// 64-bit floating-point scalar.
    F64,
    /// Exact decimal (`rust_decimal::Decimal`).
    Decimal,
    /// UTF-8 text (`String`).
    Text,
    /// Calendar date without time or zone.
    Date,
    /// Wall-clock time without date or zone.
    Time,
    /// Naive timestamp without zone conversion.
    TimestampNaive,
    /// Timezone-aware instant (`time::OffsetDateTime`).
    TimestampAware,
    /// Universally unique identifier (`uuid::Uuid`).
    Uuid,
    /// Enumerated string/database enum type.
    Enum,
    /// Unstructured JSON value.
    Json,
}

/// Static per-field metadata emitted for a derived Resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)]
pub struct DerivedFieldMeta {
    /// Canonical wire/column name (e.g. `"email"`).
    pub name: &'static str,
    /// PascalCase variant name on `<Record>Field` (e.g. `"Email"`).
    pub variant: &'static str,
    /// Zero-based canonical field index matching `FieldIdent::index`.
    pub index: usize,
    /// Whether the Snapshot marks this field nullable.
    pub nullable: bool,
    /// Whether the Snapshot marks this field server-owned (excluded from `CreatePayload`).
    pub server_owned: bool,
    /// Whether the Snapshot marks this field unique.
    pub unique: bool,
    /// Format-2 scalar kind.
    pub kind: DerivedFieldKind,
}

/// Static foreign-key relation metadata emitted for a derived Resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DerivedRelationMeta {
    /// Canonical name of the source FK field (e.g. `"org_id"`).
    pub via_field: &'static str,
    /// Target Resource key (e.g. `"organizations"`).
    pub target_key: &'static str,
    /// Whether this relation targets the same Resource.
    pub self_ref: bool,
}

/// Static registration metadata emitted by derivation for one Resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DerivedResourceMeta {
    /// Canonical Resource key (e.g. `"users"`).
    pub key: &'static str,
    /// Provider binding namespace from the Snapshot banner (e.g. `"default"`).
    pub binding: &'static str,
    /// Snapshot format version this derivation was expanded from.
    pub snapshot_format: u32,
    /// Per-field metadata in Snapshot canonical order.
    pub fields: &'static [DerivedFieldMeta],
    /// Foreign-key relations captured in the Snapshot.
    pub relations: &'static [DerivedRelationMeta],
    /// Width of `FieldSet<R::Field>` (equal to `R::Field::COUNT`).
    pub fieldset_width: usize,
}

impl DerivedResourceMeta {
    /// Number of non-`server_owned` fields included in `CreatePayload`.
    #[must_use]
    pub const fn create_field_count(&self) -> usize {
        let mut count = 0;
        let mut i = 0;
        while i < self.fields.len() {
            if !self.fields[i].server_owned {
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Looks up a field by its canonical wire name.
    #[must_use]
    pub fn field_by_name(&self, name: &str) -> Option<&'static DerivedFieldMeta> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// Looks up a field by its canonical zero-based index.
    #[must_use]
    pub fn field_by_index(&self, index: usize) -> Option<&'static DerivedFieldMeta> {
        self.fields.get(index)
    }

    /// Returns `true` if `fieldset_width` fits inside `FieldSet`'s `u128` mask.
    #[must_use]
    pub const fn is_valid_fieldset_width(&self) -> bool {
        self.fieldset_width <= MAX_FIELDSET_WIDTH && self.fieldset_width == self.fields.len()
    }
}

/// Trait implemented by derivation macros for every Snapshot-derived Resource.
pub trait DerivedResource: Resource + Sized {
    /// Static Snapshot-derived metadata for this Resource.
    const DERIVED: DerivedResourceMeta;

    /// Returns a static reference to this Resource's derived metadata.
    #[must_use]
    fn derived_meta() -> &'static DerivedResourceMeta {
        &Self::DERIVED
    }

    /// Looks up the derived metadata for `field`.
    #[must_use]
    fn field_meta(field: Self::Field) -> Option<&'static DerivedFieldMeta> {
        Self::DERIVED.field_by_index(field.index())
    }

    /// Returns the derived `FieldSet` width for this Resource.
    #[must_use]
    fn fieldset_width() -> usize {
        Self::DERIVED.fieldset_width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_FIELDS: &[DerivedFieldMeta] = &[
        DerivedFieldMeta {
            name: "id",
            variant: "Id",
            index: 0,
            nullable: false,
            server_owned: true,
            unique: true,
            kind: DerivedFieldKind::Uuid,
        },
        DerivedFieldMeta {
            name: "email",
            variant: "Email",
            index: 1,
            nullable: false,
            server_owned: false,
            unique: true,
            kind: DerivedFieldKind::Text,
        },
        DerivedFieldMeta {
            name: "created_at",
            variant: "CreatedAt",
            index: 2,
            nullable: false,
            server_owned: true,
            unique: false,
            kind: DerivedFieldKind::TimestampAware,
        },
    ];

    const SAMPLE_RELATIONS: &[DerivedRelationMeta] = &[DerivedRelationMeta {
        via_field: "org_id",
        target_key: "organizations",
        self_ref: false,
    }];

    const SAMPLE_META: DerivedResourceMeta = DerivedResourceMeta {
        key: "users",
        binding: "default",
        snapshot_format: SUPPORTED_SNAPSHOT_FORMAT,
        fields: SAMPLE_FIELDS,
        relations: SAMPLE_RELATIONS,
        fieldset_width: SAMPLE_FIELDS.len(),
    };

    #[test]
    fn create_field_count_excludes_server_owned_fields() {
        assert_eq!(SAMPLE_META.create_field_count(), 1);
    }

    #[test]
    fn field_lookup_by_name_and_index() {
        let email = SAMPLE_META.field_by_name("email").expect("email field");
        assert_eq!(email.index, 1);
        assert_eq!(email.variant, "Email");
        assert_eq!(SAMPLE_META.field_by_index(1), Some(email));
        assert!(SAMPLE_META.field_by_name("missing").is_none());
        assert!(SAMPLE_META.field_by_index(99).is_none());
    }

    #[test]
    fn fieldset_width_validation_respects_u128_limit() {
        assert!(SAMPLE_META.is_valid_fieldset_width());

        let too_wide = DerivedResourceMeta {
            fieldset_width: MAX_FIELDSET_WIDTH + 1,
            ..SAMPLE_META
        };
        assert!(!too_wide.is_valid_fieldset_width());
    }
}
