//! Executable conformance suite for the Provider contract (C1). Every contract
//! obligation is expressed here as a check, before or alongside the code that
//! implements it. Depends only on `gpui-admin-core`'s public contracts.
//!
//! [`run`] drives any `DataProvider` through the obligation checklist against
//! the [`fixture::Widgets`] Resource and returns a [`Report`] naming each
//! violated obligation with observed versus required behavior. [`mock`] is
//! the in-memory test double that passes it in both pagination modes.
#![deny(missing_docs)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod fixture;
pub mod mock;
mod suite;

pub use suite::{
    DriftedRowScript, ObligationResult, Outcome, Report, obligations, run, run_auth, run_with_feed,
    run_with_feed_and_scripted_drifted_row, run_with_scripted_drifted_row,
};

#[cfg(test)]
mod tests;
