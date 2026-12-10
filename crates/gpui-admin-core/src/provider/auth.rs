//! Authentication surface (R7; none-mode is P0 — CAP-701) and the advisory
//! permission vocabulary (CAP-703).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;

use super::error::DataError;
use super::types::{FieldIdent, FieldSet};

/// Session and sign-in surface of a Backend.
pub trait AuthProvider: Send + Sync + 'static {
    /// Resolves the current session's Identity.
    fn check_session(&self) -> impl Future<Output = Result<Identity, DataError>> + Send;
    /// Signs in with Provider-defined credentials.
    fn login(
        &self,
        credentials: Credentials,
    ) -> impl Future<Output = Result<Identity, DataError>> + Send;
    /// Ends the session.
    fn logout(&self) -> impl Future<Output = Result<(), DataError>> + Send;
    /// Advisory permission hints (CAP-703). NEVER authorization.
    fn permission_hints(&self) -> impl Future<Output = Result<PermissionHints, DataError>> + Send;
}

/// Ships in core: every method succeeds with an anonymous Identity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoAuth;

impl AuthProvider for NoAuth {
    fn check_session(&self) -> impl Future<Output = Result<Identity, DataError>> + Send {
        std::future::ready(Ok(Identity::anonymous()))
    }

    fn login(
        &self,
        _credentials: Credentials,
    ) -> impl Future<Output = Result<Identity, DataError>> + Send {
        std::future::ready(Ok(Identity::anonymous()))
    }

    fn logout(&self) -> impl Future<Output = Result<(), DataError>> + Send {
        std::future::ready(Ok(()))
    }

    fn permission_hints(&self) -> impl Future<Output = Result<PermissionHints, DataError>> + Send {
        std::future::ready(Ok(PermissionHints::default()))
    }
}

/// Who the session belongs to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    /// Human-readable name, when the Backend provides one.
    pub display_name: Option<String>,
    claims: Option<serde_json::Value>,
}

impl Identity {
    /// The anonymous Identity of none-mode.
    #[must_use]
    pub fn anonymous() -> Self {
        Self::default()
    }

    /// An authenticated Identity with opaque Provider-defined claims.
    #[must_use]
    pub fn authenticated(display_name: Option<String>, claims: serde_json::Value) -> Self {
        Self {
            display_name,
            claims: Some(claims),
        }
    }

    /// Whether this is the anonymous Identity.
    #[must_use]
    pub fn is_anonymous(&self) -> bool {
        self.claims.is_none()
    }

    /// Opaque claims, for the Provider that issued them.
    #[must_use]
    pub fn claims(&self) -> Option<&serde_json::Value> {
        self.claims.as_ref()
    }
}

/// Provider-defined sign-in material; opaque to core. Its `Debug` output is
/// redacted.
#[derive(Clone, Default)]
pub struct Credentials {
    value: serde_json::Value,
}

impl Credentials {
    /// Wraps Provider-defined credential material.
    #[must_use]
    pub fn new(value: serde_json::Value) -> Self {
        Self { value }
    }

    /// The wrapped material, for the Provider.
    #[must_use]
    pub fn value(&self) -> &serde_json::Value {
        &self.value
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credentials(<redacted>)")
    }
}

/// Structurally advisory: consumable only by affordance APIs, not by mutation paths.
/// Carries the minimal declarative vocabulary (CAP-703): per-Resource CRUD
/// booleans plus per-Field read/write masks. Providers with richer schemes map
/// onto this vocabulary; anything unmapped simply yields no hint (affordance
/// defaults to enabled-and-corrected-by-backend-denial).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionHints {
    resources: HashMap<String, ResourcePermissions>,
}

impl PermissionHints {
    /// No hints.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the hint for `resource_key`, replacing any earlier one.
    pub fn insert(&mut self, resource_key: impl Into<String>, permissions: ResourcePermissions) {
        self.resources.insert(resource_key.into(), permissions);
    }

    /// Builder form of [`PermissionHints::insert`].
    #[must_use]
    pub fn with(
        mut self,
        resource_key: impl Into<String>,
        permissions: ResourcePermissions,
    ) -> Self {
        self.insert(resource_key, permissions);
        self
    }

    /// The hint for `resource_key`; `None` means no hint.
    #[must_use]
    pub fn get(&self, resource_key: &str) -> Option<&ResourcePermissions> {
        self.resources.get(resource_key)
    }

    /// Every hinted resource key and its permissions.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ResourcePermissions)> {
        self.resources.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Whether no resource is hinted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.resources.is_empty()
    }
}

/// Advisory per-Resource CRUD hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)]
pub struct ResourcePermissions {
    /// Records may be created.
    pub create: bool,
    /// Records may be read.
    pub read: bool,
    /// Records may be updated.
    pub update: bool,
    /// Records may be deleted.
    pub delete: bool,
    /// Per-Field read/write mask over the Resource's field enum.
    pub fields: FieldPermissionMask,
}

impl ResourcePermissions {
    /// Everything allowed.
    #[must_use]
    pub const fn allow_all() -> Self {
        Self {
            create: true,
            read: true,
            update: true,
            delete: true,
            fields: FieldPermissionMask::allow_all(),
        }
    }
}

impl Default for ResourcePermissions {
    fn default() -> Self {
        Self::allow_all()
    }
}

/// Bitset keyed by the generated field enum (same machinery as FieldSet):
/// read-allowed and write-allowed masks per Field. Advisory only.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldPermissionMask {
    read: u128,
    write: u128,
}

impl FieldPermissionMask {
    /// Every Field readable and writable.
    #[must_use]
    pub const fn allow_all() -> Self {
        Self {
            read: u128::MAX,
            write: u128::MAX,
        }
    }

    /// Exactly the Fields in `read` are readable and those in `write` writable.
    #[must_use]
    pub fn from_sets<F: FieldIdent>(read: FieldSet<F>, write: FieldSet<F>) -> Self {
        Self {
            read: read.bits(),
            write: write.bits(),
        }
    }

    /// Whether `field` is hinted readable.
    #[must_use]
    pub fn can_read<F: FieldIdent>(self, field: F) -> bool {
        Self::has(self.read, field)
    }

    /// Whether `field` is hinted writable.
    #[must_use]
    pub fn can_write<F: FieldIdent>(self, field: F) -> bool {
        Self::has(self.write, field)
    }

    /// The readable Fields of `F`.
    #[must_use]
    pub fn readable<F: FieldIdent>(self) -> FieldSet<F> {
        FieldSet::from_bits(self.read)
    }

    /// The writable Fields of `F`.
    #[must_use]
    pub fn writable<F: FieldIdent>(self) -> FieldSet<F> {
        FieldSet::from_bits(self.write)
    }

    /// Hints `field` readable or not.
    pub fn set_read<F: FieldIdent>(&mut self, field: F, allowed: bool) {
        Self::assign(&mut self.read, field, allowed);
    }

    /// Hints `field` writable or not.
    pub fn set_write<F: FieldIdent>(&mut self, field: F, allowed: bool) {
        Self::assign(&mut self.write, field, allowed);
    }

    fn bit<F: FieldIdent>(field: F) -> u128 {
        let _: FieldSet<F> = FieldSet::empty();
        1u128 << field.index()
    }

    fn has<F: FieldIdent>(mask: u128, field: F) -> bool {
        mask & Self::bit(field) != 0
    }

    fn assign<F: FieldIdent>(mask: &mut u128, field: F, allowed: bool) {
        if allowed {
            *mask |= Self::bit(field);
        } else {
            *mask &= !Self::bit(field);
        }
    }
}

impl Default for FieldPermissionMask {
    fn default() -> Self {
        Self::allow_all()
    }
}

impl fmt::Debug for FieldPermissionMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldPermissionMask")
            .field("read", &format_args!("{:#b}", self.read))
            .field("write", &format_args!("{:#b}", self.write))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Resource;
    use crate::provider::test_support::poll_once;
    use crate::provider::types::tests::{ContactField, Contacts};

    #[test]
    fn no_auth_check_session_resolves_anonymous_without_io() {
        let identity = poll_once(NoAuth.check_session())
            .expect("NoAuth must resolve on the first poll")
            .expect("NoAuth never fails");
        assert!(identity.is_anonymous());
        assert_eq!(identity.display_name, None);
    }

    #[test]
    fn no_auth_every_method_succeeds() {
        let login = poll_once(NoAuth.login(Credentials::default())).expect("ready");
        assert!(login.expect("ok").is_anonymous());
        assert!(poll_once(NoAuth.logout()).expect("ready").is_ok());
        let hints = poll_once(NoAuth.permission_hints())
            .expect("ready")
            .expect("ok");
        assert!(hints.is_empty());
    }

    #[test]
    fn credentials_debug_is_redacted() {
        let creds = Credentials::new(serde_json::json!({ "password": "hunter2" }));
        assert!(!format!("{creds:?}").contains("hunter2"));
    }

    #[test]
    fn field_permission_mask_reads_and_writes_per_field() {
        let mut mask = FieldPermissionMask::allow_all();
        mask.set_write(ContactField::Balance, false);
        assert!(mask.can_read(ContactField::Balance));
        assert!(!mask.can_write(ContactField::Balance));
        assert!(mask.can_write(ContactField::Name));
        let writable = mask.writable::<ContactField>();
        assert_eq!(writable.len(), ContactField::COUNT - 1);

        let hints = PermissionHints::new().with(
            Contacts::KEY,
            ResourcePermissions {
                delete: false,
                fields: mask,
                ..ResourcePermissions::allow_all()
            },
        );
        let contacts = hints.get(Contacts::KEY).expect("hinted");
        assert!(!contacts.delete && contacts.update);
        assert!(hints.get("unmapped").is_none());
    }
}
