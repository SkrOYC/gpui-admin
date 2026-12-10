//! The frontend-neutral Snapshot model (storage boundary B2).
//!
//! Both introspection frontends lower their source into this model and the
//! single emitter renders it. The vocabulary carries no source-dialect concept
//! (CAP-102, Snapshot invariant 2): only scalar kinds, nullability,
//! server ownership, uniqueness, enum types, and relations.

/// Format marker written into the generation banner.
pub const FORMAT: u32 = 2;

/// A captured Schema Source: one Snapshot per bound Provider/Source pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Where the capture came from (banner only; never part of the structure).
    pub source: Source,
    /// Provider binding recorded in the banner (`"default"` unless bound).
    pub binding: String,
    /// Enum types referenced by fields, by neutral type name.
    pub enums: Vec<EnumType>,
    /// Captured Resources.
    pub resources: Vec<Resource>,
}

/// Banner description of the Schema Source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A database catalog read for one schema.
    Postgres {
        /// The schema that was read.
        schema: String,
    },
    /// An API description document.
    OpenApi {
        /// `info.title`.
        title: String,
        /// `info.version`.
        version: String,
    },
}

/// One captured Resource (a table or an API schema object).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    /// The Resource key (table or collection name, e.g. `users`).
    pub key: String,
    /// Fields in Snapshot canonical order (source declaration order).
    pub fields: Vec<Field>,
    /// Relations in field order.
    pub relations: Vec<Relation>,
}

/// One captured Field.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Field {
    /// Source field name.
    pub name: String,
    /// Type-faithful scalar kind (format 2).
    pub kind: FieldKind,
    /// The enum type name when `kind` is [`FieldKind::Enum`].
    pub enum_type: Option<String>,
    /// Whether the Field admits absence/null.
    pub nullable: bool,
    /// Server-defaulted or generated: excluded from create payloads.
    pub server_owned: bool,
    /// Unique across the Resource (primary keys are unique).
    pub unique: bool,
    /// Part of the Resource key.
    pub primary_key: bool,
    /// Aspects the source left unstated, captured with the conservative
    /// reading (Snapshot invariant 5). Empty when the source states everything.
    pub inferred: Vec<Aspect>,
}

/// Type-faithful scalar kinds (Snapshot format 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldKind {
    Bool,
    I32,
    I64,
    F64,
    Decimal,
    Text,
    Date,
    Time,
    TimestampNaive,
    TimestampAware,
    Uuid,
    Enum,
    Json,
}

impl FieldKind {
    /// Every kind, in declaration order.
    pub const ALL: [FieldKind; 13] = [
        FieldKind::Bool,
        FieldKind::I32,
        FieldKind::I64,
        FieldKind::F64,
        FieldKind::Decimal,
        FieldKind::Text,
        FieldKind::Date,
        FieldKind::Time,
        FieldKind::TimestampNaive,
        FieldKind::TimestampAware,
        FieldKind::Uuid,
        FieldKind::Enum,
        FieldKind::Json,
    ];

    /// The variant name as emitted.
    pub fn name(self) -> &'static str {
        match self {
            FieldKind::Bool => "Bool",
            FieldKind::I32 => "I32",
            FieldKind::I64 => "I64",
            FieldKind::F64 => "F64",
            FieldKind::Decimal => "Decimal",
            FieldKind::Text => "Text",
            FieldKind::Date => "Date",
            FieldKind::Time => "Time",
            FieldKind::TimestampNaive => "TimestampNaive",
            FieldKind::TimestampAware => "TimestampAware",
            FieldKind::Uuid => "Uuid",
            FieldKind::Enum => "Enum",
            FieldKind::Json => "Json",
        }
    }
}

/// A weak-truth aspect: what the source left unstated for one Field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Aspect {
    /// Nullability unstated; captured as nullable.
    Nullable,
    /// Uniqueness unstated; captured as not unique.
    Unique,
    /// Reference-shaped Field with no stated relation; no relation captured.
    Relation,
    /// Scalar format unstated; captured with the widest exact kind.
    Kind,
}

impl Aspect {
    /// Every aspect, in declaration order.
    pub const ALL: [Aspect; 4] = [
        Aspect::Nullable,
        Aspect::Unique,
        Aspect::Relation,
        Aspect::Kind,
    ];

    /// The variant name as emitted.
    pub fn name(self) -> &'static str {
        match self {
            Aspect::Nullable => "Nullable",
            Aspect::Unique => "Unique",
            Aspect::Relation => "Relation",
            Aspect::Kind => "Kind",
        }
    }
}

/// A captured enum type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumType {
    /// Neutral type name (snake case, unqualified, e.g. `user_status`).
    pub name: String,
    /// Variant labels in source order.
    pub variants: Vec<String>,
}

/// A relation from a Field to a target Resource key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    /// The referencing Field name.
    pub via: String,
    /// The target Resource key (boot-asserted, never resolved here).
    pub target_key: String,
}

impl Resource {
    /// Whether a relation points back at this Resource.
    pub fn is_self_ref(&self, relation: &Relation) -> bool {
        relation.target_key == self.key
    }

    /// Junction candidate (Q25): exactly two relations. Advisory only.
    pub fn junction_sides(&self) -> Option<[&Relation; 2]> {
        match self.relations.as_slice() {
            [a, b] => Some([a, b]),
            _ => None,
        }
    }
}

impl Snapshot {
    /// Puts Resources into canonical order (by key) so equivalent sources
    /// emit identical output regardless of discovery order.
    pub fn canonicalize(&mut self) {
        self.resources.sort_by(|a, b| a.key.cmp(&b.key));
        self.enums.sort_by(|a, b| a.name.cmp(&b.name));
        self.enums.dedup_by(|a, b| a.name == b.name);
        for resource in &mut self.resources {
            for field in &mut resource.fields {
                field.inferred.sort();
                field.inferred.dedup();
            }
        }
    }

    /// Looks up an enum type by neutral name.
    pub fn enum_type(&self, name: &str) -> Option<&EnumType> {
        self.enums.iter().find(|e| e.name == name)
    }
}

/// Naive English singular of a Resource key (`users` → `user`,
/// `categories` → `category`). Shared by both frontends through the emitter.
pub fn singular(key: &str) -> String {
    if key.ends_with("ss") || key.ends_with("us") || key.ends_with("is") {
        key.to_string()
    } else if let Some(stem) = key.strip_suffix("ies") {
        format!("{stem}y")
    } else if key.ends_with("sses")
        || key.ends_with("xes")
        || key.ends_with("ches")
        || key.ends_with("shes")
    {
        key[..key.len() - 2].to_string()
    } else if let Some(stem) = key.strip_suffix('s') {
        stem.to_string()
    } else {
        key.to_string()
    }
}

/// `snake_case` (or any separator-delimited name) to `PascalCase`.
pub fn pascal(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// Any name (`PascalCase`, `kebab-case`, ...) to lowercase `snake_case`.
pub fn snake(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if c.is_ascii_uppercase() && prev_lower {
                out.push('_');
            }
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
            out.push(c.to_ascii_lowercase());
        } else {
            prev_lower = false;
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
        }
    }
    out.trim_end_matches('_').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn singular_and_case_helpers() {
        assert_eq!(singular("users"), "user");
        assert_eq!(singular("categories"), "category");
        assert_eq!(singular("addresses"), "address");
        assert_eq!(singular("status"), "status");
        assert_eq!(pascal("user_status"), "UserStatus");
        assert_eq!(pascal("last_seen_at"), "LastSeenAt");
        assert_eq!(snake("Ticket-Priority"), "ticket_priority");
        assert_eq!(snake("UserStatus"), "user_status");
    }
}
