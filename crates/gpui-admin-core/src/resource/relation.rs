//! Typed relation declarations (`belongs_to`, `has_many`, `many_to_many`).

use std::any::TypeId;
use std::fmt;

use crate::provider::{FieldIdent, Resource};

/// Type-erased descriptor of a typed [`FieldIdent`] captured at builder call
/// time.
///
/// Can only be constructed from a real `FieldIdent` value inside this module —
/// never from a raw string.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ErasedField {
    owner_key: &'static str,
    owner_type_id: TypeId,
    field_type_id: TypeId,
    index: usize,
    name: &'static str,
}

impl ErasedField {
    pub(crate) fn from_typed<Owner: Resource>(field: Owner::Field) -> Self {
        Self {
            owner_key: Owner::KEY,
            owner_type_id: TypeId::of::<Owner>(),
            field_type_id: TypeId::of::<Owner::Field>(),
            index: field.index(),
            name: field.name(),
        }
    }

    /// Resource key of the Resource owning this Field.
    #[must_use]
    pub const fn owner_key(&self) -> &'static str {
        self.owner_key
    }

    /// `TypeId` of the Resource owning this Field.
    #[must_use]
    pub const fn owner_type_id(&self) -> TypeId {
        self.owner_type_id
    }

    /// Dense index of the Field (`FieldIdent::index`).
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Snapshot-canonical name of the Field (`FieldIdent::name`).
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Returns `true` if `self` represents the exact typed `field`.
    #[must_use]
    pub fn matches<F: FieldIdent>(&self, field: F) -> bool {
        self.field_type_id == TypeId::of::<F>() && self.index == field.index()
    }
}

impl fmt::Debug for ErasedField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ErasedField")
            .field("owner_key", &self.owner_key)
            .field("index", &self.index)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for ErasedField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.owner_key, self.name)
    }
}

/// Discriminant for relation cardinality / shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelationKind {
    /// Many-to-one foreign key on the declaring Resource.
    BelongsTo,
    /// One-to-many inverse foreign key on the target Resource.
    HasMany,
    /// Many-to-many mediated by a Junction Resource.
    ManyToMany,
}

impl fmt::Display for RelationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BelongsTo => f.write_str("belongs_to"),
            Self::HasMany => f.write_str("has_many"),
            Self::ManyToMany => f.write_str("many_to_many"),
        }
    }
}

/// A typed relation declared on `ResourceDecl<R>`.
pub enum RelationDecl<R: Resource> {
    /// Foreign key `via` on `R` referencing `Target`.
    BelongsTo {
        /// Foreign-key Field on `R`.
        via: R::Field,
        /// Target Resource key (`Target::KEY`).
        target_key: &'static str,
        /// Target Resource `TypeId`.
        target_type_id: TypeId,
    },
    /// Foreign key `target_fk` on `Target` referencing `R`.
    HasMany {
        /// Target Resource key (`Target::KEY`).
        target_key: &'static str,
        /// Target Resource `TypeId`.
        target_type_id: TypeId,
        /// Foreign-key Field on `Target`.
        target_fk: ErasedField,
    },
    /// Many-to-many through a Junction Resource `J` to `Target`.
    ManyToMany {
        /// Junction Resource key (`J::KEY`).
        junction_key: &'static str,
        /// Junction Resource `TypeId`.
        junction_type_id: TypeId,
        /// Target Resource key (`Target::KEY`).
        target_key: &'static str,
        /// Target Resource `TypeId`.
        target_type_id: TypeId,
        /// Foreign-key Field on `J` referencing `R`.
        via_self: ErasedField,
        /// Foreign-key Field on `J` referencing `Target`.
        via_target: ErasedField,
    },
}

impl<R: Resource> RelationDecl<R> {
    /// Cardinality kind of this relation.
    #[must_use]
    pub const fn kind(&self) -> RelationKind {
        match self {
            Self::BelongsTo { .. } => RelationKind::BelongsTo,
            Self::HasMany { .. } => RelationKind::HasMany,
            Self::ManyToMany { .. } => RelationKind::ManyToMany,
        }
    }

    /// Key of the target Resource (`Target::KEY`).
    #[must_use]
    pub const fn target_key(&self) -> &'static str {
        match self {
            Self::BelongsTo { target_key, .. }
            | Self::HasMany { target_key, .. }
            | Self::ManyToMany { target_key, .. } => target_key,
        }
    }

    /// `TypeId` of the target Resource.
    #[must_use]
    pub const fn target_type_id(&self) -> TypeId {
        match self {
            Self::BelongsTo { target_type_id, .. }
            | Self::HasMany { target_type_id, .. }
            | Self::ManyToMany { target_type_id, .. } => *target_type_id,
        }
    }

    /// Junction Resource key when this is a [`RelationDecl::ManyToMany`].
    #[must_use]
    pub const fn junction_key(&self) -> Option<&'static str> {
        match self {
            Self::ManyToMany { junction_key, .. } => Some(junction_key),
            Self::BelongsTo { .. } | Self::HasMany { .. } => None,
        }
    }
}

impl<R: Resource> Clone for RelationDecl<R> {
    fn clone(&self) -> Self {
        match self {
            Self::BelongsTo {
                via,
                target_key,
                target_type_id,
            } => Self::BelongsTo {
                via: *via,
                target_key,
                target_type_id: *target_type_id,
            },
            Self::HasMany {
                target_key,
                target_type_id,
                target_fk,
            } => Self::HasMany {
                target_key,
                target_type_id: *target_type_id,
                target_fk: *target_fk,
            },
            Self::ManyToMany {
                junction_key,
                junction_type_id,
                target_key,
                target_type_id,
                via_self,
                via_target,
            } => Self::ManyToMany {
                junction_key,
                junction_type_id: *junction_type_id,
                target_key,
                target_type_id: *target_type_id,
                via_self: *via_self,
                via_target: *via_target,
            },
        }
    }
}

impl<R: Resource> PartialEq for RelationDecl<R> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::BelongsTo {
                    via: v1,
                    target_key: k1,
                    target_type_id: t1,
                },
                Self::BelongsTo {
                    via: v2,
                    target_key: k2,
                    target_type_id: t2,
                },
            ) => v1 == v2 && k1 == k2 && t1 == t2,
            (
                Self::HasMany {
                    target_key: k1,
                    target_type_id: t1,
                    target_fk: f1,
                },
                Self::HasMany {
                    target_key: k2,
                    target_type_id: t2,
                    target_fk: f2,
                },
            ) => k1 == k2 && t1 == t2 && f1 == f2,
            (
                Self::ManyToMany {
                    junction_key: jk1,
                    junction_type_id: jt1,
                    target_key: tk1,
                    target_type_id: tt1,
                    via_self: vs1,
                    via_target: vt1,
                },
                Self::ManyToMany {
                    junction_key: jk2,
                    junction_type_id: jt2,
                    target_key: tk2,
                    target_type_id: tt2,
                    via_self: vs2,
                    via_target: vt2,
                },
            ) => jk1 == jk2 && jt1 == jt2 && tk1 == tk2 && tt1 == tt2 && vs1 == vs2 && vt1 == vt2,
            _ => false,
        }
    }
}

impl<R: Resource> Eq for RelationDecl<R> {}

impl<R: Resource> fmt::Debug for RelationDecl<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BelongsTo {
                via, target_key, ..
            } => f
                .debug_struct("BelongsTo")
                .field("via", via)
                .field("target_key", target_key)
                .finish(),
            Self::HasMany {
                target_key,
                target_fk,
                ..
            } => f
                .debug_struct("HasMany")
                .field("target_key", target_key)
                .field("target_fk", target_fk)
                .finish(),
            Self::ManyToMany {
                junction_key,
                target_key,
                via_self,
                via_target,
                ..
            } => f
                .debug_struct("ManyToMany")
                .field("junction_key", junction_key)
                .field("target_key", target_key)
                .field("via_self", via_self)
                .field("via_target", via_target)
                .finish(),
        }
    }
}
