//! Typed builder authoring surface (ADR-002).
//!
//! What Adopters write and what the Scaffolder emits. Normative contract:
//! `tech-spec/contracts/resource_builder.md`.
//!
//! Design invariants:
//! - Every Field reference is the generated field enum — typos are
//!   unrepresentable.
//! - Declarations are plain values: loopable, shareable, unit-testable.
//! - Divergence-only: omitted config = inferred default (materialized by the
//!   Scaffolder as explicit code, so defaults are always visible in the repo).

mod builder;
mod registration;
mod relation;
mod value;
mod view;

#[cfg(test)]
mod tests;

pub use crate::present::DisplayZone;
pub use builder::{
    DEFAULT_PROVIDER_BINDING, FieldBuilder, FieldDecl, FieldValidator, ResourceBuilder,
    ResourceDecl, ResourceLabel, UndoWindowPolicy, resource,
};
pub use registration::{
    ErasedResourceDecl, RegisteredResourceSummary, RegistrationError, RegistrationReport,
    RegistrationSet, RelationVerification, UNVERIFIED_MARKER, VerifiedRelation, ViewKind,
};
pub use relation::{ErasedField, RelationDecl, RelationKind};
pub use value::{CustomWidgetFactory, FieldRule, FieldValue, NonScalarFilterValue, Widget};
pub use view::{FormBuilder, FormDecl, FormItem, ListBuilder, ListDecl, Projection};
