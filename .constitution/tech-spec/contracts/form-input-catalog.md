# Form input catalog — pinned pattern

Companion to `form-input-catalog.meta.yaml`. Logical source: `flow-mutation-lifecycle`, chapter "Form rendering, input catalog, and validation" (CAP-018, CAP-022, CAP-027). The built pattern is `crates/gpui-admin-ui/src/form/field.rs` and `form/mod.rs` (EPIC-M).

## `FieldMachine<T>` (built)

- State: `baseline: T`, `raw: String`, `parsed: Option<T>`, `error: Option<FieldError>`, one parser `Fn(&str) -> Result<T, String>`, and an ordered list of rules `Fn(&T) -> Result<(), String>`.
- `set_raw` runs parse, then rules. A parse failure keeps `raw`, clears `parsed`, and sets `FieldError::Parse`. A rule failure keeps both `raw` and `parsed` and sets `FieldError::Rule`.
- `apply_backend_error` sets `FieldError::Backend`, overriding any client verdict while keeping `raw` and `parsed` (CAP-022); `clear_backend_error` re-runs the rules.
- `is_dirty` compares the parsed value with the baseline (no parsed value counts as dirty); `is_valid` needs a parsed value and no error; `reset_baseline` follows a confirmed save or reload.
- Typed wrappers (`TextField`, `EnumSelectField<E>`) add the declarative rules and bind `gpui-component` input state: `InputState` through `InputEvent::Change`, `SelectState` through `SelectEvent::Confirm`.
- Submission assembly produces `SaveSubmission { patch, previous }` (ADR-009) or `FormSubmitError::{InvalidFields, CrossField, NotDirty}`. `FormSubmitError<R>` implements `Clone`, `Debug`, `PartialEq`, and `Eq` by hand so a `Resource` needs no `Debug` bound.

## Catalog

Every builder `Widget` maps to one `FieldMachine` parser over the Field's Snapshot kind and one substrate input. Parsers and canonical text come from `gpui-admin-core::present` (ADR-013), so forms, Drafts, and Deep Links agree.

| Widget | Kind | Input | Parse |
| :--- | :--- | :--- | :--- |
| Text, TextArea, Email, Url, Password | Text | `InputState` (multi-line for TextArea, masked for Password) | identity; Email and Url add a format rule |
| Number | I32, I64, F64 | `InputState` | integer or shortest round-trip float |
| DecimalNumber | Decimal | `InputState` | `Decimal::from_str_exact`, scale-checked (format 3) |
| Switch | Bool | switch | boolean |
| Date, Time | Date, Time | date picker or text | canonical ISO text |
| DateTime | TimestampNaive, TimestampAware | date picker plus text | naive verbatim; aware in the Projection's zone with gap rejection and explicit fold choice |
| EnumSelect | Enum | `SelectState` | membership by construction |
| RelationSelect | the referencing Field's kind | `SelectState` over the target Replica | target id; multi-select over a Junction (CAP-033) |
| RichText, Markdown | Text | multi-line input | identity |
| FileUpload, ImageUpload | Json (serialized `ObjectRef`) | file chooser with progress | an `ObjectRef` after upload at dispatch; reference-as-text when no Object Store is configured (CAP-049) |

## Form panel seams (decided 2026-12-10, not built)

The Edit and Create panels publish these seams so that Drafts (ADR-015) and the write-lifecycle work integrate without editing the form module. The code is the authority for exact signatures; these are the observable obligations consumers may rely on.

- **Raw input changed.** An event per Field edit carrying the panel's Draft key target (Record id, or the create slot), the snapshot-canonical Field name, and the raw text verbatim.
- **Submitted.** An event when the panel stages its change with the Mutation Coordinator, for an Edit (a `SaveSubmission`) and for a Create (its payload) alike, carrying the same target and the submission identity the coordinator returned for that change (its mutation id), which the settlement of that change also carries, so confirmation, revocation, and rejection can be matched to the submission that caused them.
- **Discarded.** An event when the Operator explicitly discards the panel's unsaved input, with its target, whether or not the panel stays open. Discard is distinct from close.
- **Closed.** An event when the panel closes without discarding, with its target and whether unsaved input remained.
- **Apply raw input.** An operation that sets a Field's raw text through `set_raw` exactly as typing would, used to restore a Draft or recovered input after the originating form closed.
- **Notice area.** A non-blocking area on the panel where consumers post notices (a restored Draft, a mid-edit drift warning naming Fields) without blocking editing.

## Invariants

1. Raw input is never discarded by validation; a Draft stores `raw` verbatim (ADR-015).
2. A Field the Operator never touches keeps its exact baseline and contributes nothing to the sparse patch.
3. Requiredness comes from `required()`, not a `FieldRule`; enum membership is structural; `FieldRule` stays `Min`, `Max`, `MaxLength`, `Pattern`.
4. A Backend validation error lands on the exact Field and has final precedence (CAP-022).
5. Password Fields and Fields declared `no_draft()` never reach a Draft.
