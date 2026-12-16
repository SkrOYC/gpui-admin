//! gpui-admin: a native-UX-led desktop admin framework for Rust, built on GPUI.
//!
//! This facade crate is re-exports only. It names the Provider and Object
//! Store ports, the typed Resource declaration vocabulary, the headless
//! presentation vocabulary, the derivation macros, [`Secret`], and the scalar
//! and serde crates that generated Snapshots use. It deliberately does not
//! re-export `gpui` or `jiff`.
//!
//! Everything in this example is imported or reached through `gpui_admin`:
//!
//! ```
//! use gpui_admin::present::DisplayZone;
//! use gpui_admin::resource::{Projection, Widget, resource};
//! use gpui_admin::rust_decimal::Decimal;
//! use gpui_admin::serde::Serialize;
//! use gpui_admin::serde_json;
//! use gpui_admin::time::OffsetDateTime;
//! use gpui_admin::uuid::Uuid;
//! use gpui_admin::{Secret, __private};
//!
//! #[gpui_admin::resource_snapshot(
//!     format = 2,
//!     key = "users",
//!     resource = Users,
//!     binding = "billing",
//!     core = ::gpui_admin::__private::core
//! )]
//! pub mod user {
//!     use gpui_admin::{rust_decimal, time, uuid};
//!
//!     /// Logical kind of a Snapshot field.
//!     #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
//!     pub enum FieldKind {
//!         Uuid,
//!         Text,
//!         Decimal,
//!         TimestampAware,
//!     }
//!
//!     /// The Record shape. Field order = Snapshot canonical order.
//!     ///
//!     /// `#[serde(crate = "::gpui_admin::serde")]` keeps this compilable in
//!     /// an adopter crate with no direct `serde` dependency.
//!     #[derive(Clone, Debug, PartialEq, gpui_admin::serde::Serialize, gpui_admin::serde::Deserialize)]
//!     #[serde(crate = "::gpui_admin::serde")]
//!     pub struct User {
//!         pub id: uuid::Uuid,
//!         pub name: String,
//!         pub email: String,
//!         pub balance: Option<rust_decimal::Decimal>,
//!         pub created_at: time::OffsetDateTime,
//!     }
//!
//!     /// Typed field identity.
//!     #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
//!     pub enum UserField {
//!         Id,
//!         Name,
//!         Email,
//!         Balance,
//!         CreatedAt,
//!     }
//!
//!     /// One metadata row per Field.
//!     pub struct FieldMeta {
//!         pub field: UserField,
//!         pub name: &'static str,
//!         pub nullable: bool,
//!         pub server_owned: bool,
//!         pub unique: bool,
//!         pub kind: FieldKind,
//!     }
//!
//!     /// Per-Field metadata; one row per Field.
//!     pub const FIELDS: &[FieldMeta] = &[
//!         FieldMeta {
//!             field: UserField::Id,
//!             name: "id",
//!             nullable: false,
//!             server_owned: true,
//!             unique: true,
//!             kind: FieldKind::Uuid,
//!         },
//!         FieldMeta {
//!             field: UserField::Name,
//!             name: "name",
//!             nullable: false,
//!             server_owned: false,
//!             unique: false,
//!             kind: FieldKind::Text,
//!         },
//!         FieldMeta {
//!             field: UserField::Email,
//!             name: "email",
//!             nullable: false,
//!             server_owned: false,
//!             unique: true,
//!             kind: FieldKind::Text,
//!         },
//!         FieldMeta {
//!             field: UserField::Balance,
//!             name: "balance",
//!             nullable: true,
//!             server_owned: false,
//!             unique: false,
//!             kind: FieldKind::Decimal,
//!         },
//!         FieldMeta {
//!             field: UserField::CreatedAt,
//!             name: "created_at",
//!             nullable: false,
//!             server_owned: true,
//!             unique: false,
//!             kind: FieldKind::TimestampAware,
//!         },
//!     ];
//! }
//!
//! use __private::core::derived::{DerivedResource, SnapshotNamespace};
//!
//! fn require_serialize<T: Serialize>() {}
//!
//! let decl = resource::<user::Users>()
//!     .label("User", "Users")
//!     .inherit_undo_window()
//!     .field(user::UserField::Email, |field| {
//!         field.widget(Widget::Email).required(true).no_draft()
//!     })
//!     .show(
//!         Projection::<user::Users>::from([
//!             user::UserField::Name,
//!             user::UserField::Email,
//!             user::UserField::CreatedAt,
//!         ])
//!         .in_zone(DisplayZone::Named("Europe/Berlin")),
//!     )
//!     .build();
//!
//! assert!(decl.inherits_undo_window());
//! assert!(decl.undo_window().is_none());
//! assert!(
//!     decl.field(user::UserField::Email)
//!         .expect("email field configured")
//!         .is_excluded_from_drafts()
//! );
//! assert_eq!(
//!     decl.show().map(Projection::zone),
//!     Some(DisplayZone::Named("Europe/Berlin"))
//! );
//!
//! require_serialize::<user::CreateUser>();
//! assert_eq!(user::Namespace::BINDING, "billing");
//! assert_eq!(user::Users::DERIVED.binding, "billing");
//!
//! let scalar_id = Uuid::nil();
//! let scalar_time = OffsetDateTime::UNIX_EPOCH;
//! let scalar_decimal = Decimal::ZERO;
//! assert!(scalar_id.is_nil());
//! assert_eq!(scalar_time, OffsetDateTime::UNIX_EPOCH);
//! assert_eq!(scalar_decimal, Decimal::ZERO);
//!
//! let json = serde_json::Value::Null;
//! assert!(json.is_null());
//!
//! let secret = Secret::new(String::from("correct-horse-battery-staple"));
//! assert_eq!(secret.to_string(), "[REDACTED]");
//! assert_eq!(secret.expose().as_str(), "correct-horse-battery-staple");
//! ```
#![deny(missing_docs)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub use gpui_admin_core::present;
pub use gpui_admin_core::provider;
pub use gpui_admin_core::provider::Secret;
pub use gpui_admin_core::resource;
pub use gpui_admin_macros::{check_drift, resource_snapshot, snapshot};
pub use rust_decimal;
pub use serde;
pub use serde_json;
pub use time;
pub use uuid;

/// Implementation details referenced by macro-expanded code.
///
/// This module is not part of the stable facade API. Adopters should use the
/// public re-exports above; only generated code may rely on these paths.
#[doc(hidden)]
pub mod __private {
    pub use gpui_admin_core as core;
    pub use rust_decimal;
    pub use serde;
    pub use serde_json;
    pub use time;
    pub use uuid;
}
