---
id: ADR-0015
status: accepted
date: 2026-12-10
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "Ruling T2 accepts the A4 synthesis; ruling S2 sets Drafts at rest; ruling T3 sets when a Draft clears."
---
# ADR-015: Drafts as One Versioned JSON File per Draft in the Local State Store

**Status:** Accepted (TechSpec interview 2026-12-10, rulings T2, S2, and T3).

## Context

CAP-025 persists unsaved form input locally as a Draft, debounced, restored verbatim after relaunch or crash alongside any mid-edit drift warning (CAP-023), cleared only on confirmed save or explicit discard, and never dispatched. BND-15 owns local state; today it persists only Workspace layouts (`crates/gpui-admin-ui/src/state_store.rs`). S2 rules Drafts plaintext under the per-user directory with user-only permissions, never containing credentials, deleted on save or discard. T3 rules the clear happens on Backend confirmation.

## Decision

- **Engine.** One versioned JSON file per Draft, in a `drafts` module of `gpui-admin-ui` (`crates/gpui-admin-ui/src/drafts/`) beside the layout store, with a persisted-types module, a filesystem engine that does not use GPUI, and GPUI glue for debounce, restore, and the quit flush. The persisted types generate `crates/gpui-admin-ui/drafts.schema.json` through `schemars`, the same pattern as the layout schema (ADR-010).
- **Location.** `dirs::data_local_dir()/<app>/drafts/v1/`, so Drafts never land in synced or roaming profiles. The composition API chooses the location in code (ADR-016).
- **Key and file name.** A Draft key is (Provider Binding, `Resource::KEY`, Record id or create slot). The file name is the SHA-256 (`sha2`) hex digest of a versioned, length-prefixed encoding of the key; the full key is stored in the file and verified on load. Record ids are encoded through serde, which needs `Resource::Id: Serialize + DeserializeOwned` (cross-cutting decision X1).
- **Content.** The raw input of every dirty Field, verbatim, including input that fails parsing or a rule; per-Field baseline digests over the whole baseline Record, so a restore names the Fields changed on the Backend (CAP-023) without caching Records; a declaration fingerprint, with removed or incompatible Fields kept as read-only recovered input that is never submitted and never silently dropped; and a phase, `active` or `submitted`.
- **Exclusions.** Password Fields and Fields declared `no_draft()` on the builder never reach a Draft, by construction. Nothing in the module can hold a credential.
- **Writes.** Atomic replace: write a temporary file in the same directory, fsync it, rename it over the target, fsync the directory. Directories are created `0700` and files `0600` on Unix, from creation. One process-wide writer thread coalesces the newest write per key; debounce is 500 ms after the last edit with a 2 s maximum during continuous typing; a clean quit flushes pending writes.
- **Clearing (T3).** Discard deletes at once. Save marks the Draft `submitted` and flushes it immediately; it is deleted only when the Backend confirms the change. Revocation inside the Undo Window returns it to `active`; a rejection keeps it. After a crash a `submitted` Draft restores, and is deleted silently when Backend truth already equals it. There is no time-based expiry.
- **Failure.** A failed write logs the key only and never blocks typing; a newer format version is left untouched and listed; an unparseable file is renamed aside and listed, never deleted.
- **Windows.** Permissions on Windows are verified before the P1 Windows lane enables Drafts.

The file format is recorded in `tech-spec/data-models/drafts.md`.

## Alternatives considered

Two independent designs were obtained (Claude Opus and OpenAI Codex `gpt-6.2-astra`; verbatim in the appendix of `reports/2026-12-10-interview-techspec.md`, sections "A4 — Drafts persistence"). They converged independently on one versioned JSON file per Draft in BND-15, atomic replace with directory fsync, `0700` and `0600` from creation, the (binding, Resource, id or slot) key, verbatim raw input, per-Field baseline digests, a declaration fingerprint with recovered input, one coalescing writer, and a generated JSON Schema.

- **Opus design (base).** `dirs::data_local_dir()` rather than the config directory; debounce 500 ms with a 2 s maximum; Password and `no_draft()` exclusion. Its in-repo FNV-1a file names and digests were not picked.
- **Codex design (grafts).** SHA-256 file names from `sha2`, already locked, over a hand-rolled hash; it avoids path traversal and filename-length dependence on Record ids. Its config-directory location and its clear at submission were not picked; T3 ruled the clear on Backend confirmation, which the Opus design proposed.
- **Rejected by both:** one file for all Drafts (every write rewrites every Draft; one fault hits all), Drafts inside `workspaces.json` (couples Draft lifetime to layout saves and puts Record data in the config directory), SQLite through `rusqlite` (bundled C build, extra WAL files to permission), and `redb` (opaque format with breaking format history).

External facts pinned by the designs (checked 2026-12-10): `File::try_lock` stable since Rust 1.89 (https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock), `dirs` 7.0.0 `data_local_dir` (https://docs.rs/dirs/7.0.0/dirs/fn.data_local_dir.html), `sha2` (locked; 0.11 line), gpui-pre 0.3.16 quit handlers get 200 ms.

## Consequences

These consequences are assumed until the drafts suites and the kill-and-relaunch probe pass on both P0 lanes.

- Restoring one Edit panel reads exactly one file, so cold start does not depend on how many Drafts exist (NFC-02); a crash loses at most the debounce window of input.
- A Create Draft left `submitted` by a crash cannot be compared with the Backend, so saving it again may create a duplicate; the restore notice is the P0 mitigation.
- The layout store's own atomic write does not fsync the directory and creates files with the default umask; adopting the shared atomic-write helper there is optional follow-up, not required by this ADR.
- Whether a directory fsync succeeds on APFS is unverified; the macOS lane settles it.
