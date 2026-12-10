# Object Store port

Companion to `object_store.meta.yaml`. GA-B003 built the port at `crates/gpui-admin-core/src/provider/object_store.rs`, with an in-memory store and tests that drive put, get, delete, and drop-to-cancel through it. The code is the authority for exact signatures; this file keeps the entities and the invariants the code comments cannot carry alone. The first-party S3-compatible implementation is `object-store-s3.md` (ADR-014).

## Entities

- **`ObjectRef`.** `key` (the canonical storage address, always set) and `url` (set when the implementation exposes one). Serializable; its serialized form is what reference-as-text degradation shows when no Object Store is configured.
- **`ObjectKeyHint`.** Caller-supplied addressing hint: `resource_key`, `record_id`, `field_name`. Implementations derive their own layout; the framework never assumes a bucket or path shape.
- **`ObjectError`.** `Unconfigured`, `Forbidden`, `Transport { retryable, source }`, `Storage(source)`. The only error currency crossing the R10 boundary.
- **`ObjectStore`.** `put(hint, bytes: Arc<[u8]>, content_type) -> UploadHandle` starts the upload at once; `get(reference)` fetches bytes for previews; `delete(reference)` is best-effort cleanup of uncommitted uploads only, never a data-mutation path.
- **`UploadHandle`.** Eager handle built from a boxed transfer future and an `UploadProgress`; `finish()` awaits the reference and `UploadStats { bytes, duration }`; `observe()` returns the shared progress. Dropping it without awaiting `finish` cancels the transfer, and the implementation performs its best-effort abort there.
- **`UploadProgress`.** Shared atomic counter of bytes sent plus an optional total; the implementation reports, views observe.

## Invariants

1. Independent of the data Provider: binary objects are infrastructure beside the Backend, never inside it.
2. Object-first ordering (with R3): an upload begins only at dispatch, after the Undo Window, and the Record mutation is sent only after every attachment of that change succeeded. Revocation therefore never leaves an uploaded object.
3. On a definite Record rejection, or an upload failure before the Record is sent, the coordinator deletes the new objects best-effort; cleanup failures go to the orphan report (BND-07 to BND-14) and never replace the mutation failure.
4. **Lost Record acknowledgement (2026-12-10, ADR-014).** When the Record write was sent but its outcome is unknown (a lost acknowledgement or a transport failure after dispatch), the Backend may already have committed. The coordinator never deletes the uploaded objects until authoritative reconciliation proves the write did not commit and cannot still commit; otherwise it keeps them and reports each as a possible orphan by key. A dangling reference in a committed Record is worse than an orphaned object.
5. Preview fetches are size-bounded by the caller; NFC-05 calibration accounts for object-cache residency.
6. A crash-time sweep of orphans is a BND-14 obligation outside the P0 horizon.
