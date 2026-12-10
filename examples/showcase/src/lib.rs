//! The gpui-admin showcase. The tracer bullet lands in Epic C behind the
//! `tracer` feature.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

#[cfg(feature = "tracer")]
pub mod tracer;
