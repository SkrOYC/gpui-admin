//! Hand-written Snapshot exemplar for the tracer `User` resource.
//!
//! No derivation macros are used in EPIC-M; this file matches the normative
//! `schema.rs` shape emitted by `gpui-admin snapshot` (see
//! `crates/gpui-admin-cli/tests/fixtures/equivalence/snapshots/showcase_api.snap`).

/// Logical kind of a Snapshot field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldKind {
    Uuid,
    Text,
    Enum,
    TimestampAware,
}

/// Resource `users`.
pub mod user {
    use super::FieldKind;

    /// The Record shape. Field order = Snapshot canonical order.
    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub struct User {
        pub id: uuid::Uuid,
        pub org_id: uuid::Uuid,
        pub name: String,
        pub email: String,
        pub status: UserStatus,
        pub last_seen_at: Option<time::OffsetDateTime>,
        pub created_at: time::OffsetDateTime,
    }

    /// Enum type `user_status` captured from the source.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
    pub enum UserStatus {
        #[serde(rename = "active")]
        Active,
        #[serde(rename = "suspended")]
        Suspended,
        #[serde(rename = "invited")]
        Invited,
    }

    impl UserStatus {
        /// Every variant in declaration order.
        pub const ALL: [Self; 3] = [Self::Active, Self::Suspended, Self::Invited];

        /// Canonical wire representation.
        #[must_use]
        pub const fn as_str(self) -> &'static str {
            match self {
                Self::Active => "active",
                Self::Suspended => "suspended",
                Self::Invited => "invited",
            }
        }

        /// Parses a canonical wire representation.
        #[must_use]
        pub fn parse(raw: &str) -> Option<Self> {
            match raw {
                "active" => Some(Self::Active),
                "suspended" => Some(Self::Suspended),
                "invited" => Some(Self::Invited),
                _ => None,
            }
        }
    }

    /// Typed field identity: the universal key (filters, sort, projections,
    /// dirty bitsets, invalidation, validation routing).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum UserField {
        Id,
        OrgId,
        Name,
        Email,
        Status,
        LastSeenAt,
        CreatedAt,
    }

    impl UserField {
        /// Every field in Snapshot canonical order.
        pub const ALL: [Self; 7] = [
            Self::Id,
            Self::OrgId,
            Self::Name,
            Self::Email,
            Self::Status,
            Self::LastSeenAt,
            Self::CreatedAt,
        ];
    }

    /// One metadata row per Field.
    pub struct FieldMeta {
        pub field: UserField,
        pub name: &'static str,
        pub nullable: bool,
        /// Server-owned Fields are excluded from CreatePayload generation.
        pub server_owned: bool,
        pub unique: bool,
        pub kind: FieldKind,
    }

    /// One relation from a Field to a target Resource key.
    pub struct RelationMeta {
        pub via: UserField,
        pub target_key: &'static str,
        pub self_ref: bool,
    }

    /// Per-Field metadata; one row per Field.
    pub const FIELDS: &[FieldMeta] = &[
        FieldMeta {
            field: UserField::Id,
            name: "id",
            nullable: false,
            server_owned: true,
            unique: true,
            kind: FieldKind::Uuid,
        },
        FieldMeta {
            field: UserField::OrgId,
            name: "org_id",
            nullable: false,
            server_owned: false,
            unique: false,
            kind: FieldKind::Uuid,
        },
        FieldMeta {
            field: UserField::Name,
            name: "name",
            nullable: false,
            server_owned: false,
            unique: false,
            kind: FieldKind::Text,
        },
        FieldMeta {
            field: UserField::Email,
            name: "email",
            nullable: false,
            server_owned: false,
            unique: true,
            kind: FieldKind::Text,
        },
        FieldMeta {
            field: UserField::Status,
            name: "status",
            nullable: false,
            server_owned: false,
            unique: false,
            kind: FieldKind::Enum,
        },
        FieldMeta {
            field: UserField::LastSeenAt,
            name: "last_seen_at",
            nullable: true,
            server_owned: false,
            unique: false,
            kind: FieldKind::TimestampAware,
        },
        FieldMeta {
            field: UserField::CreatedAt,
            name: "created_at",
            nullable: false,
            server_owned: true,
            unique: false,
            kind: FieldKind::TimestampAware,
        },
    ];

    /// Relations; targets are Resource keys.
    pub const RELATIONS: &[RelationMeta] = &[RelationMeta {
        via: UserField::OrgId,
        target_key: "organizations",
        self_ref: false,
    }];
}
