//! Derivation proc-macros for gpui-admin, consuming the committed schema
//! snapshot (B4, ADR-001). Not a dependency of `gpui-admin-core`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod drift;
mod snapshot;

use proc_macro::TokenStream;
use syn::{Item, ItemMod, parse_macro_input};

/// Checks resource declarations against a committed format-2 Snapshot at
/// compile time (GA-F003), failing compilation with a span pointing directly
/// at each stale declaration line.
#[proc_macro_attribute]
pub fn check_drift(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as drift::CheckDriftArgs);
    let parsed = parse_macro_input!(item as Item);
    match drift::validate_check_drift(&args, &parsed) {
        Ok(()) => quote::quote!(#parsed).into(),
        Err(err) => err.into_compile_error().into(),
    }
}

/// Derives `FieldIdent`, `Resource`, `Create<Record>`, `FieldSet` width
/// assertions, a Snapshot namespace marker, and `DerivedResource` registration
/// glue for every resource submodule inside a format-2 committed Schema
/// Snapshot module.
///
/// The emitted `Namespace` item lives beside those submodules, so every
/// Resource in the Snapshot shares one namespace type.
#[proc_macro_attribute]
pub fn snapshot(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as snapshot::SnapshotArgs);
    let module = parse_macro_input!(item as ItemMod);
    snapshot::expand_snapshot(args, module)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives `FieldIdent`, `Resource`, `Create<Record>`, `FieldSet` width
/// assertions, a Snapshot namespace marker, and `DerivedResource` registration
/// glue for a single inline Snapshot resource module.
///
/// For several separately expanded Resource modules belonging to the same
/// non-default Snapshot, pass the same `namespace = path/to/Namespace` item to
/// each expansion. An outer [`snapshot`] expansion already shares its emitted
/// marker automatically.
#[proc_macro_attribute]
pub fn resource_snapshot(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as snapshot::ResourceSnapshotArgs);
    let module = parse_macro_input!(item as ItemMod);
    snapshot::expand_resource_snapshot(args, module)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
