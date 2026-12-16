//! Core engine for gpui-admin: the Provider Gateway (R1), the Replica record
//! store (R2), and the Mutation lifecycle (R3).
//!
//! This crate depends on `gpui` but never on `gpui-component`; the widget layer
//! lives in `gpui-admin-ui`. Implementation lands in Epics B-D.
#![deny(missing_docs)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

/// Items emitted by derivation.
pub mod derived;
/// The Mutation lifecycle (R3).
pub mod mutation;
/// Canonical scalar presentation.
pub mod present;
/// The Provider contract and Gateway (R1).
pub mod provider;
/// The resource registry.
pub mod registry;
/// The Replica record store (R2).
pub mod replica;
/// Resource definitions.
pub mod resource;
