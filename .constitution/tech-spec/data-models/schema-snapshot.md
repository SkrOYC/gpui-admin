# Schema Snapshot — companion notes (B2)

**Artifact:** `crates/gpui-admin-cli/src/snapshot/emit.rs` emits this shape (GA-E001); `gpui-admin-macros` derives from it and rejects an incompatible format marker (EPIC-F, `crates/gpui-admin-macros/tests/ui/incompatible_snapshot_format.rs`). The exemplar below is normative; per-project content varies. **Current format marker: 2** (2026-08-21 realign: added `kind` scalar taxonomy incl. Decimal and distinct temporal kinds, `self_ref` relation flags, Junction candidates, per-binding namespace banner). **Decided next marker: 3** (2026-12-10, section "Format 3" below); the exemplar stays at format 2 until format 3 is emitted.

## Purpose

The committed, machine-owned capture of external Schema Source truth. The single input (besides Adopter declarations) to the derivation engine (B4), and the seed for the Scaffolder (B3).

## Invariants

1. **Overwrite-always, never hand-edited.** The generation banner is the marker; `gpui-admin check` and the derivation macros treat manual edits as drift.
2. **Frontend-neutral:** both introspection frontends emit identical structure for equivalent sources; the format vocabulary (types, nullability, `server_owned`, `unique`, relations) contains no source-dialect concepts (CAP-102 discipline, RSK-04).
3. **`server_owned` classification** drives `CreatePayload` generation — server-defaulted/generated Fields never appear in create forms (mutation-lifecycle flow).
4. **Relations reference target keys** resolved against registered Resources at boot (CAP-402); the Snapshot itself never fails on unknown targets (capture must succeed on partial selections).
5. **Weak-truth conservatism:** where the source understates (OpenAPI without nullability), the frontend captures the *safer* reading, records a Weak-Truth Marker for that Field (`Nullable`, `Unique`, `Relation`, or `Kind`, emitted in the `INFERRED` table), and the Scaffolder marks the inferred default visibly for Adopter review. An unannotated `*_id` Field gets a `Relation` marker, not a relation. Frontend equivalence (`tests/equivalence.rs`) is byte-identity of the two Snapshots except the `// source:` banner line and the lines of marker-carrying Fields.
6. **Type-faithful kinds (format 2):** temporal kinds are captured distinctly (`TimestampNaive` vs `TimestampAware`, `Date`, `Time`) so rendering never fabricates zone conversions; exact numerics are captured as `Decimal`, never routed through binary floats. The Rust types in the exemplar are `uuid::Uuid`, `time::OffsetDateTime` (TimestampAware), and `rust_decimal::Decimal`. Pins and features are the `stack.yaml` scalar baseline.
7. **Structural patterns are advisory:** Junction candidates and self-referencing relation flags inform Scaffolder inference and rendering cues but bind nothing until an Adopter declaration uses them.

## Migration notes

Format marker (`snapshot format: N`) checked at derivation. Bump rules: additive metadata = same major format (older library ignores unknown const tables); shape changes to Record/Field emission = format bump, derivation rejects with a "re-run introspect" diagnostic (Compatibility Policy §4). The Snapshot is regenerable at any time from the source of truth — no data migration ever applies to it. One Snapshot exists per bound Provider/Source pair (CAP-607); the binding is recorded in the generation banner and namespaces derived artifacts.

## Format 3 (decided 2026-12-10, X2 and X4)

Ruling T2 in `reports/2026-12-10-interview-techspec.md`. Not emitted yet. The bump rides the same equivalence re-baseline as the showcase schema growth (R9), and the derivation macros then reject format 2 with the re-run capture diagnostic (Compatibility Policy section 4).

- **Ordered primary key.** Each Resource module gains a `PRIMARY_KEY` table listing its key Fields in key order. Derivation takes `Resource::Id` from it (a scalar for one Field, a tuple in key order for several) instead of the current heuristic (`id`, else the first server-owned unique Field), which is wrong for composite keys such as the Junctions CAP-033 needs. A Resource with no captured key fails derivation with a diagnostic naming it.
- **Numeric precision and scale.** `FieldMeta` gains the declared precision and scale for `Decimal` kinds (absent when the column is unconstrained). PostgreSQL silently rounds digits beyond a column's scale, so forms reject excess scale at entry (`contracts/presentation.md`).
- **Facade paths.** Emitted Snapshots name scalar and serde types through the facade re-exports (`gpui_admin::uuid`, `gpui_admin::time`, `gpui_admin::rust_decimal`, `gpui_admin::serde`), so an Adopter adds no dependency beyond `gpui-admin` (X4).
- **Namespace marker.** The derivation macros emit a Snapshot namespace marker type per Snapshot from the binding banner (ADR-016); the Snapshot text itself does not change for it.
- **Frontend equivalence.** Where a frontend cannot state the key or the scale (an OpenAPI description without them), it records a Weak-Truth Marker for that aspect, and the equivalence convention of invariant 5 applies unchanged. The catalog frontend reads both from `pg_constraint` and `information_schema.columns`.

## Exemplar shape

```rust
//! NORMATIVE FORMAT — Schema Snapshot (`schema.rs`), storage boundary B2.
//!
//! This file shows the exact shape the CLI emits (ADR-001). It is MACHINE-OWNED
//! in consumer repos: overwrite-always, never hand-edited, always committed.
//! Both introspection frontends (postgres | openapi) emit this identical shape.
//!
//! Format evolution: the marker below is checked by the derivation macros;
//! an incompatible marker fails the build with "re-run `gpui-admin introspect`"
//! (Compatibility Policy §4).

// ============================================================
// GENERATED BY gpui-admin — DO NOT EDIT
// gpui-admin snapshot format: 2
// source: postgres (schema "public")   [or: openapi <title> <version>]
// binding: <provider-key | "default">
// ============================================================

/// One module per captured Resource.
pub mod user {
    /// The Record shape. Field order = Snapshot canonical order.
    #[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
    pub struct User {
        pub id: uuid::Uuid,                       // primary key
        pub org_id: uuid::Uuid,                   // FK → organization (relation table below)
        pub name: String,                         // NOT NULL
        pub email: String,                        // NOT NULL, UNIQUE
        pub status: UserStatus,                   // enum type, NOT NULL
        pub last_seen_at: Option<time::OffsetDateTime>, // nullable; kind: TimestampAware
        pub balance: Option<rust_decimal::Decimal>, // nullable; kind: Decimal (exact)
        pub created_at: time::OffsetDateTime,     // server-owned; kind: TimestampAware
    }

    /// Enum types captured from the source (DB enum / OpenAPI string enum).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum UserStatus { Active, Suspended, Invited }

    /// Typed field identity — the universal key (filters, sort, projections,
    /// dirty bitsets, invalidation, validation routing).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum UserField { Id, OrgId, Name, Email, Status, LastSeenAt, Balance, CreatedAt }

    /// Per-Field metadata table consumed by derivation and the Scaffolder.
    /// (Representative entries; one row per Field.) `kind` drives type-faithful
    /// rendering (CAP-211) and exact-decimal handling (CAP-312); naive temporal
    /// kinds render verbatim, aware instants convert only at display.
    pub const FIELDS: &[FieldMeta] = &[
        FieldMeta { field: UserField::Id,        name: "id",          nullable: false, server_owned: true,  unique: true,  kind: FieldKind::Uuid },
        FieldMeta { field: UserField::OrgId,     name: "org_id",      nullable: false, server_owned: false, unique: false, kind: FieldKind::Uuid },
        FieldMeta { field: UserField::Email,     name: "email",       nullable: false, server_owned: false, unique: true,  kind: FieldKind::Text },
        FieldMeta { field: UserField::LastSeenAt,name: "last_seen_at",nullable: true,  server_owned: false, unique: false, kind: FieldKind::TimestampAware },
        FieldMeta { field: UserField::Balance,   name: "balance",     nullable: true,  server_owned: false, unique: false, kind: FieldKind::Decimal },
        FieldMeta { field: UserField::CreatedAt, name: "created_at",  nullable: false, server_owned: true,  unique: false, kind: FieldKind::TimestampAware },
        // ...
    ];

    /// FK relations captured from constraints (postgres) or reference
    /// annotations (openapi). Targets are TYPE references — boot-asserted.
    /// `self_ref` marks self-referencing relations (hierarchy cues, CAP-212).
    pub const RELATIONS: &[RelationMeta] = &[
        RelationMeta { via: UserField::OrgId, target_key: "organizations", self_ref: false },
    ];

    /// Junction candidates: tables whose Snapshot shows exactly two FK relations
    /// (Q25 ruling). Detection is advisory — the Adopter decides at declaration
    /// time whether a candidate is a pure junction or an ordinary Resource.
    pub const JUNCTIONS: &[JunctionMeta] = &[
        // JunctionMeta { key: "user_roles", side_a: ("users", "user_id"), side_b: ("roles", "role_id") },
    ];

    pub struct FieldMeta {
        pub field: UserField,
        pub name: &'static str,
        pub nullable: bool,
        /// Server-owned Fields are excluded from CreatePayload generation.
        pub server_owned: bool,
        pub unique: bool,
        /// Type-faithful scalar kind (format 2): Bool, I32, I64, F64, Decimal,
        /// Text, Date, Time, TimestampNaive, TimestampAware, Uuid, Enum, Json.
        pub kind: FieldKind,
    }
    pub struct RelationMeta { pub via: UserField, pub target_key: &'static str, pub self_ref: bool }
    pub struct JunctionMeta { pub key: &'static str, pub side_a: (&'static str, &'static str), pub side_b: (&'static str, &'static str) }
}

// pub mod organization { ... same shape ... }
// pub mod ticket { ... same shape ... }
```
