# S3-compatible Object Store implementation — public surface

Companion to `object-store-s3.meta.yaml`. Decision: ADR-014. The crate is `crates/gpui-admin-object-store-s3`, opt-in, depending on `gpui-admin-core` only; nothing in core, the CLI, the UI, or the PostgreSQL Provider depends on it. The port it implements is `object_store.md`, unchanged.

## Entities

- **`S3Config`.** Endpoint URL, region, bucket, key prefix, addressing style (`Path` for compose MinIO, `VirtualHosted` for hosted services), optional public base URL, extra root certificates, multipart threshold (default 16 MiB), part size (default 8 MiB, grown to fit 10,000 parts), and bounded retry settings. HTTPS is required except for an explicitly configured loopback HTTP endpoint; endpoint userinfo, query, and fragment are rejected.
- **`S3Credentials`.** Access key id, secret access key, and optional session token, the secret parts as core `Secret<String>` values. Supplied as values only (S1); a value-only `set_credentials` allows rotation.
- **`S3ObjectStore`.** Implements `ObjectStore`. Construction starts its own `DedicatedRuntime` and a pooled `reqwest` client with redirects and implicit retries disabled.

## Invariants

1. Every upload writes a fresh key: `{prefix}` plus addressing segments plus a random 128-bit suffix from `ring::rand::SystemRandom`. `ObjectRef.key` is relative to the bucket; `ObjectRef.url` comes only from the public base URL; a pre-signed URL is never stored.
2. Single PUT up to the threshold, multipart above it; any multipart failure or cancellation aborts the upload; the CompleteMultipartUpload body is parsed even on HTTP 200.
3. Progress (`UploadHandle::observe`) is acknowledged payload bytes and never decreases.
4. `delete` refuses, without a network call, a key this process did not upload; a delete that finds no object is `Ok`.
5. Failure mapping: 401 and 403 are `Forbidden`; exhausted transient failures are `Transport { retryable: true }`; TLS and endpoint faults are `Transport { retryable: false }`; other service failures are `Storage` with sanitized causes. `Unconfigured` is never produced here; it belongs to the framework's path for an absent store.
6. Credentials travel only in the `Authorization` and `x-amz-security-token` headers; no credential, signature, string-to-sign, or canonical request appears in `Debug`, errors, or traces.
7. Initiation, completion, and Record mutations are never replayed automatically.

## Verification hooks

The port suite lives in `gpui-admin-conformance` as a generic check over any `ObjectStore`, run against `MemoryStore` and against this implementation. Its test reads the MinIO endpoint and the compose credentials from environment values set by the test runner (`GPUI_ADMIN_TEST_S3_ENDPOINT` and companions); an unreachable store prints `SKIPPED`, which the Linux lane's existing SKIPPED gate fails. Decided, not built: with `GPUI_ADMIN_REQUIRE_S3=1` the test itself fails instead of skipping; nothing defines the variable yet, and the S3 work adds it to the test and to the Linux job in `ci.yml`. The live recipe is `s3-port-suite` in `guidelines.md`.
