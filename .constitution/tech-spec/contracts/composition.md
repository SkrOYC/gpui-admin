# Adopter composition API — pinned entities

Companion to `composition.meta.yaml`. Decision: ADR-016. The module is `crates/gpui-admin-ui/src/app/`; the facade `gpui-admin` re-exports it and its prelude names the types below. The code will be the authority for exact signatures. Concurrent work may rely on the entities and invariants here; anything else is the owning work's choice.

## Entities

- **`AdminApp`.** A built, validated application. `AdminApp::builder(AppIdentity) -> AppBuilder`; `run(self) -> Result<(), RunError>` on the main thread, blocking until quit.
- **`AppIdentity`.** Application id (reverse-DNS, used as the window `app_id` and the local-state directory name) and display title (the window title).
- **`AppBuilder`.** Owned, non-generic, chained. Methods: `bind(Binding)` once per Provider Binding; `object_store(impl ObjectStore)` (absent means reference-as-text, CAP-049); `deep_link_scheme(&'static str)` (absent means links disabled); `sidebar(...)` with named sections of typed entries; `undo_window(Duration)` as the application default; `local_state(LocalState)`; `build(self) -> Result<AdminApp, BootError>`.
- **`Binding<N, P>`.** One Provider instance `P: DataProvider` and one Snapshot namespace marker `N`. `Binding::new(namespace, provider).resource(decl)` accepts only `ResourceDecl<R>` whose derived namespace is `N`; a Resource from another namespace fails to compile.
- **Snapshot namespace marker.** A type the derivation macros emit per Snapshot (the default binding's marker for `binding: default`), carrying the binding key. `DerivedResource` gains the associated namespace type.
- **`LocalState`.** Locations for layouts and Drafts: platform directories (layouts under the config directory, Drafts under the local data directory, ADR-015), an explicit directory, or memory for tests.
- **`BootError`.** `issues: Vec<BootIssue>`, deterministic order; `BootIssue` is `#[non_exhaustive]` and wraps the existing `BootAssertionError` and declaration validation errors plus the composition issues of ADR-016. `Display` prints a numbered list.
- **`Secret<T>`** (in `gpui-admin-core`, re-exported). `Debug` and `Display` print `[REDACTED]`; the value is zeroized on drop and read through an explicit accessor; no `Serialize`.

## Invariants

1. `build()` performs no I/O, never panics, and reports every issue together. It does not call `assert_boot_registrations`.
2. Effective Undo Window: the Resource's own override, else the application default, else core's `DEFAULT_UNDO_WINDOW` (5 s). A Resource declared with `inherit_undo_window()` (`resource_builder.md`) takes the application default.
3. `run()` sets the application id and window title, restores the Workspace before any Panel demands data, creates Replicas and mutation coordinators lazily on first mount, and on quit saves the layout and flushes Drafts.
4. Panel kinds are derived: `list:<key>`, `show:<key>`, `edit:<key>`, `create:<key>` with `<key>` the `Resource::KEY`. They are part of the persisted layout contract and enter the boot uniqueness check.
5. Each binding's Provider owns its own runtime; the composer starts no runtime for it and reads no environment variable of its own.
6. The sidebar is lenient: a registered Resource not placed in a declared section appears in a default section.
7. Configuration structs and enums are `#[non_exhaustive]`; P1 additions (session, permissions, custom actions) are additive.
