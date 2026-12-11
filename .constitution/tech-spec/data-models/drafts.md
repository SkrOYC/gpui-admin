# Drafts store — companion notes (BND-15, CAP-025)

**Artifact:** `crates/gpui-admin-ui/drafts.schema.json`, JSON Schema 2020-12 generated through `schemars` from the persisted types in `crates/gpui-admin-ui/src/drafts/` (ADR-015). Not in the tree yet.

## Location and naming

- Root: `dirs::data_local_dir()/<app-id>/drafts/v1/` by default; the composition API can choose another directory or memory (`contracts/composition.md`, `LocalState`).
- One file per Draft, named by the lowercase SHA-256 hex digest (`sha2`) of a versioned, length-prefixed encoding of the Draft key, with suffix `.json`.

## Entities (format version 1)

- **Key.** Provider Binding key, `Resource::KEY`, and a target: a Record id serialized through serde (`Resource::Id: Serialize + DeserializeOwned`, X1), or a create slot that the create panel's persisted state carries. The full key is stored in the file and compared on load; a different stored key is treated as a collision, never applied.
- **Envelope.** `format_version`, key, created and updated timestamps, phase (`active`, or `submitted` with its time and the identity of the submission that wrote it), declaration fingerprint, dirty Fields, baseline digests, and recovered entries.
- **Dirty Field.** Snapshot-canonical Field name, widget identifier, and the raw input verbatim (`FieldMachine::raw()`), including whitespace and input that fails parsing or a rule.
- **Baseline digests.** One SHA-256 digest per Draft-eligible Field of the baseline Record, over a canonical typed encoding that distinguishes null from absent, plus the baseline values of the dirty Fields only. No whole Record is stored.
- **Declaration fingerprint.** A digest of the ordered Field names, kinds, and widgets of the form. When it differs on restore, compatible Fields restore normally, a Field with a changed widget restores its raw text and is flagged, and a removed or incompatible Field becomes a recovered entry.
- **Recovered entry.** A dirty Field the current declaration cannot accept. It is shown read-only and copyable, never submitted, and carried forward on later writes until the Operator resolves it.

## Invariants

1. **No credentials, by construction.** Password-widget Fields and Fields declared `no_draft()` never reach a Draft; the persisted types cannot hold a credential, a signed URL, or file bytes (a File or Image Field stores only the chosen local path).
2. **Permissions (S2).** On Unix the directories are created `0700` and files `0600` from creation, and an existing `drafts/` directory is tightened. Plaintext; encryption is a later Adopter opt-in.
3. **Atomic replace.** Write a same-directory temporary file, fsync it, rename it over the target, fsync the directory. A reader always sees one complete generation.
4. **One writer.** A single process-wide writer thread keeps only the newest pending write per key and applies writes and deletes for one key in order; debounce 500 ms after the last edit with a 2 s maximum; a clean quit flushes.
5. **Clearing (T3).** Discard deletes at once. Save marks the Draft `submitted` and writes it immediately, recording which submission it belongs to; Backend confirmation of that submission deletes it; revocation in the Undo Window returns it to `active`; a rejection keeps it. Confirmation, revocation, and rejection act only on the Draft generation their submission wrote: when the Operator has typed newer input for the same key since that save (the Draft is `active` again or belongs to a later submission), a settlement of the earlier submission leaves the file in place. On relaunch a `submitted` Draft restores with a notice, or is deleted silently when every dirty raw value already equals Backend truth. No time-based expiry.
6. **Restore.** The form baseline is the fresh Record; the Draft's raw input is applied on top, keeping ADR-009's `previous` correct. Any baseline digest that differs from the fresh Record raises the non-blocking mid-edit drift warning naming those Fields (CAP-023). Offline, the Draft restores first and the comparison runs when the Record arrives. A Draft for a deleted Record is dropped at restore with a notice that still shows the raw values.
7. **Robustness.** A failed write logs the key only and never blocks typing. A newer `format_version` is left untouched and listed; an older one is migrated in the loader and rewritten; an unparseable file is renamed aside with a `.corrupt-<ms>` suffix and listed, never deleted.

## Migration notes

`format_version` bump plus an in-loader migration per step, as for the layout store. Files never pass through `workspaces.json`, and the layout store never reads Draft values.
