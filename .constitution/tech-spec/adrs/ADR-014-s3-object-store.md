---
id: ADR-0014
status: accepted
date: 2026-12-10
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "Ruling T2 accepts the A3 synthesis; ruling S1 governs credential intake."
---
# ADR-014: First-Party S3-Compatible Object Store with Own SigV4 Signing

**Status:** Accepted (TechSpec interview 2026-12-10, rulings T2 and S1).

## Context

CAP-049 needs File and Image Fields backed by a configurable Object Store, with a first-party implementation against the dominant de-facto object-storage API and reference-as-text degradation when none is configured. The port `crates/gpui-admin-core/src/provider/object_store.rs` exists with an in-memory store; no adapter does. The compose stack carries MinIO (ADR-008). Credentials arrive only as values (S1), and NFC-31 confines egress to the configured endpoint.

## Decision

- **Crate.** A separate, opt-in crate `crates/gpui-admin-object-store-s3` implements the existing `ObjectStore` port without changing it, mirroring the PostgreSQL Provider crate (ADR-012). Core, the CLI, the UI, and the Provider do not depend on it; the Adopter selects it at composition (ADR-016).
- **Signing and transport.** Own AWS Signature Version 4 header signing (`AWS4-HMAC-SHA256`) built on `ring` (already the workspace's rustls provider), over the workspace `reqwest` with rustls. `quick-xml` at the locked 0.41 line parses S3 responses, provided its API suffices; otherwise the owning work records the version it needs. `bytes` slices the caller's `Arc<[u8]>` with `Bytes::from_owner` for replayable parts. No AWS SDK, no `aws-lc-rs`, no environment, profile, or instance-metadata credential discovery.
- **Shared runtime.** Core's private `RuntimeThread` in `provider/http.rs` becomes a public `gpui_admin_core::provider::DedicatedRuntime`: a current-thread Tokio runtime on its own named OS thread with bounded `shutdown_timeout` and join, created and dropped only on that thread. The S3 adapter and the PostgreSQL Provider both use it; the HTTP adapter keeps using it internally. The store runs its own instance, separate from data reads.
- **Keys and references.** Every upload targets a fresh key with a random 128-bit suffix from `ring::rand::SystemRandom` under the configured prefix, so every PUT and UploadPart is retry-safe and replacing a Field never overwrites an earlier object. `ObjectRef { key, url }`: `url` is set only from a configured public base URL; a pre-signed URL is never stored.
- **Transfer.** A single PUT up to 16 MiB; multipart above it with 8 MiB parts, growing to fit the 10,000-part limit, aborted on failure or cancellation. The CompleteMultipartUpload body is parsed even on HTTP 200. Thresholds are configurable. Progress reports acknowledged bytes, monotonically.
- **Retries.** Bounded, backed-off retries for transient GET and identical numbered-part requests; initiation, completion, and any Record mutation are never replayed automatically. 401 and 403 map to `Forbidden`, exhausted transient failures to `Transport { retryable: true }`, TLS and endpoint faults to `Transport { retryable: false }`, other service failures to `Storage` with sanitized causes; a delete that finds the object absent is `Ok`.
- **Delete guard.** `delete` refuses, without a network call, any key this process did not upload, enforcing the port rule that delete only cleans up uncommitted uploads.
- **Lost Record acknowledgement.** After a lost acknowledgement of the Record write, the uploaded object is never deleted until non-commit is proven; otherwise it is reported as a possible orphan. This amends the Object Store contract commentary (`tech-spec/contracts/object_store.md`).
- **Credentials.** `S3Credentials` holds the access key id, secret, and optional session token as core `Secret<T>` values (ADR-016); they travel only in the `Authorization` and `x-amz-security-token` headers, which the existing secret-header classifier redacts; service errors drop echoed signing material.
- **Verification.** AWS's published SigV4 examples as known-answer tests; XML fixtures including a 200 response with an embedded error; a generic port suite in `gpui-admin-conformance` run against `MemoryStore` and against compose MinIO on the Linux lane with skips forbidden; a hosted run deferred with release.

The adapter surface is recorded in `tech-spec/contracts/object-store-s3.md`.

## Alternatives considered

Two independent designs were obtained (Claude Opus and OpenAI Codex `gpt-6.2-astra`; verbatim in the appendix of `reports/2026-12-10-interview-techspec.md`, sections "A3 — S3-compatible Object Store"). They converged independently on own SigV4 header signing over `reqwest`, `ring`, and rustls with `quick-xml`; random 128-bit keys; multipart with abort; parsing Complete on 200; value-only credentials; and verification by AWS vectors plus a MinIO port suite.

- **Codex design (base).** A separate opt-in crate; monotonic acknowledged-bytes progress; the lost-acknowledgement rule that never deletes until non-commit is proven; `quick-xml` at the locked 0.41 line to avoid a second version.
- **Opus design (grafts).** The delete guard refusing keys this process did not upload, and a public runtime type both adapters share. Its placement inside `gpui-admin-core` behind a default feature was not picked: a separate crate keeps the S3 surface out of every Adopter's build and isolates Resource rebuilds (NFC-10); the public `DedicatedRuntime` removes the reason Opus gave for keeping it in core. Its sent-to-socket progress that can move backwards was not picked.
- **Rejected by both:** `aws-sdk-s3` (smithy runtime, `aws-lc-rs` C build, environment and instance-metadata credential discovery, default checksums that break S3-compatible stores), `object_store` (forces `aws-lc-rs` or a large graph, instance-metadata path, no per-upload progress), `rusty-s3` and `rust-s3` (credential-bearing pre-signed URLs or bundled discovery), `aws-sigv4` (smithy runtime for about 200 lines of verifiable signing), and the injected `gpui_http_client` adapter (buffers whole bodies, 30 s total timeout).

External facts are pinned by the designs' sources (checked 2026-12-10): AWS S3 SigV4 header-based examples (https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html), multipart limits (https://docs.aws.amazon.com/AmazonS3/latest/userguide/qfacts.html), CompleteMultipartUpload 200-with-error (https://docs.aws.amazon.com/AmazonS3/latest/API/API_CompleteMultipartUpload.html), S3 REST API 2006-03-01, `ring` 0.17.14, `quick-xml` 0.41.0, `bytes` 1.12.2.

## Consequences

These consequences are assumed until the port suite passes against MinIO and the signing vectors pass.

- We own SigV4 canonicalization and multipart settlement; the vectors and the port suite settle the first, a hosted run settles virtual-hosted addressing over HTTPS. `rusty-s3` is the fallback if signing fails repeatedly.
- The port takes `Arc<[u8]>`, so a whole file sits in memory; a streaming source would be a port change needing its own ADR if NFC-05 measurement demands it.
- The compose stack needs a one-shot bucket creation step and a readiness poll for MinIO, which has no compose healthcheck (ADR-008 amendment).
- Self-hosted HTTPS with a private CA needs an extra-roots hook, as the PostgreSQL Provider has.
