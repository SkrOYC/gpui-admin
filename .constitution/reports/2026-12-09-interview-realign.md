# Interview Record — Realign (2026-12-09)

**Driver:** Oscar Yáñez, via chat to his lead bot, 2026-12-09. He is away and answers no further questions. He delegated every interview question: where a skill would interview, take the skill's recommendation and record it as an interim assumption. Two goals bind this pass: maximum safe parallelization of the active epics (B–F, 121 points; EPIC-A completed), and strict alignment of every stage with the current skills. He reversed the earlier serial-execution ruling. No scope may be dropped silently; a scope change has to be explicit and recorded the way the skills require.

**Calibration.** Full pass on conformance of the committed constitution to the current stage skills. Quick pass on product questions: product scope is settled by `reports/2026-08-21-interview-realign.md` and the structured PRD. Question budget for product choices: the expensive-to-reverse decisions already on the record, plus this reversal. Reconnaissance: read-only, on this worktree, by the interviewer (no subagents). Spikes this session: none. No new external sources were pinned. The 2026-08-21 record's pinned sources stay the sources for those rulings.

**Code at HEAD.** Cargo workspace, seven member crates, each a documented stub (`crates/*/src/lib.rs` or an empty `main`). No `examples/showcase`. CI is `.github/workflows/ci.yml` (fmt, clippy, build, test; ubuntu and macos). `backends/showcase/init/showcase-backend.sql` and `crates/gpui-admin-ui/workspace-layout.schema.json` are the two machine-readable artifacts moved in the upgrade. `cargo` members and the lockfile match the registry pins, not ADR-011's git revs.

**Validate at the start of this interview** (`validate` on this worktree): 0 errors, 3 warnings, 12 info. No CERT-002 decay. The warnings are TS-004 on ICU4X family, keyring, and rust_decimal (absent from `Cargo.lock`). Info that sets the agenda: INFO-CERT prd 0 settled / 85 assumed / 0 open; architecture 0 / 35 / 0; tech-spec 25 / 30 / 0; tasks 0 / 37 / 0. INFO-CAL: no completed epic has a planned estimate and actuals (EPIC-A excluded, `estimate_source: migrated`). INFO-PLAN: 5 active epics, 121 open points. INFO-EST: 6% of open tickets at the ceiling of 8. Outstanding obligations: none. OD-01 and OD-02 stay open and unanswered.

Rendered graph today: 4 waves, widest 2 (C beside E), longest chain EPIC-B → EPIC-C → EPIC-D → EPIC-F (99 points). Before the migration the plan was strictly serial B → C → D → E → F (121 points).

Each ruling below is the skill's recommendation, taken under Oscar's delegation. Downstream stages honor these without re-asking. Product rulings from 2026-08-21 stand unless this record names them.

---

## Governing rulings

> **gpui-admin is a library, not a product. All configurability belongs to the Adopter-developer through declarations and code.**

Still binding. Stated 2026-08-21. Tiebreaker for anything this pass did not reopen.

> **Epics are no longer executed serially A → F.**

Oscar Yáñez, chat, 2026-12-09: realign so the constitution is more parallelized; epics were planned with an older version of the skills. This reverses the serial preference recorded in `tasks/changelog.yaml` v0.3.1 (priorities B 1, C 2, D 3, E 4, F 5) and the 2026-08-21 / 2026-07-09 planning choice those priorities were standing in for. `depends_on` and scope disjointness decide waves. Priority no longer encodes a serial run.

> **No silent scope drop.**

Phase 1 stays 121 points across the same ticket outcomes. Deferred epics G–K stay outlined, without tickets, in the tasks changelog. Out-of-scope files stay. OD-01 and OD-02 stay open. A merge, split, or retarget keeps the old id in the changelog.

## Communication, continuation, stop

- **Channel.** Oscar Yáñez via chat to his lead bot. He is away.
- **Authorized continuation.** Run Stage 1, Stage 2, Stage 3, and Stage 4, in that order, each in Evolution mode, on the deltas in the plan at the end of this record. One pull request. Then the review loop and a squash merge. Stage 3's delta includes the upgrade Phase 3 live-verification recipes and pinned-contract candidates named below. Stage 4 renders; this interview does not.
- **Stop boundary.** This interview writes only this record and the notes file. It does not edit a stage directory, does not commit, and does not start execution. The stage passes do not write code, do not close OD-01 or OD-02, do not add register entries, do not open epics G–K, and do not drop a ticket outcome, a P0 capability, or a failure path. Stop the stage sequence if a delta would change product scope or a logical boundary; that goes back to the owning stage, which for this plan is already named.

---

## Theme A — What the code does to each layer

### A-Q1. Do the assumed records settle, contradict, or neither?

- **Upstream.** INFO-CERT counts above. Every PRD job, capability, and constraint is `assumed`. All 15 boundaries and 20 flows are `assumed`. All 37 open tickets are `assumed`. Tech-spec has 25 settled pins (lockfile or toolchain agrees) and 30 assumed contracts, ADRs, and unpinned rows. No CERT-002.
- **Options.**
  - Settle from the crate tree. Pros: Brownfield code is evidence. Cons: the crates are stubs. A comment that names a module is not the module. Settling would over-claim.
  - Treat the stubs as a defect and rewrite the PRD down to "workspace only." Pros: matches what runs. Cons: drops the product Oscar already ruled in. The stubs are EPIC-A's delivered scaffold, which the plan says is not the product.
  - Leave the assumed records assumed. The target stays the constitution. The code contradicts nothing because it does not implement the behaviors yet. Pros: matches Stage 1 and Stage 2 certainty rules (a capability settles from shipped behavior or a ruling citation the checker can see; a boundary settles when the module exists; a flow settles when behavior verification exercises it). Cons: INFO-CERT stays large until execution.
- **Recommendation.** Leave them assumed.
- **Ruling.** Leave them assumed. No mass settlement in any stage of this PR.
- **Why.** The interviewer checked `crates/gpui-admin-core/src/lib.rs` (docs only), `crates/gpui-admin-cli/src/main.rs` (empty), and `Cargo.toml` (seven stub members). ADR-011's git revs are already recorded as not in the lockfile. That gap is a planned ticket, not a new intent and not a silent spec edit.

### A-Q2. For each material difference between the code and a layer, is the code the new intent, a defect, or both?

- **Upstream.** A-Q1, plus the layer files and the tree.
- **Options.** Re-scope the constitution to the scaffold; or keep the constitution as the target and schedule the known physical gap (git re-pin, decimal pin) on the ticket that already owns it.
- **Recommendation.** No layer is stale in a way that changes product scope or a boundary. One physical gap stays on its existing ticket.
- **Ruling.** Classification, top down:
  - **PRD.** Neither. The vision and the 61 capabilities describe the product. The tree does not deliver them and does not contradict them.
  - **Architecture.** Neither. Fifteen logical boundaries are not claimed to exist as modules. The crate split (core, ui, cli, macros, conformance, provider-supabase, facade) is the physical layout Stage 3 already recorded. Do not redraw boundaries onto empty files.
  - **Tech-spec.** The lockfile-matching pins are settled and agree with the tree. ADR-011 versus registry pins is an open implementation step (today's GA-B000), already assumed on the stack rows. TS-004 rows are absent on purpose. Not a defect in the spec. Not new intent.
  - **Tasks.** The graph is a plan, not a description of code. It is misaligned with the current skills and with the reversed serial ruling. That is a Stage 4 defect in the plan, repaired by the graph in Theme E. It is not evidence that the product changed.
- **Why.** Brownfield code revises a layer only when it shows different behavior. Stubs show no behavior.

---

## Theme B — Stage 1

Product questions were a quick pass. The 2026-08-21 rulings (soft delete out, bulk in, drafts in, session kit in, object store as its own port, multi-backend in, and the rest of that record) stay. They are not reopened.

### B-Q1. Does Stage 1 change jobs, capabilities, constraints, glossary, or out-of-scope?

- **Upstream.** `prd/` at v0.2.1. Five jobs, all P0, actors Adopter or Operator. 61 capabilities (37 P0, 19 P1, 5 P2). 21 of the P0 capabilities are not on an active epic; the tasks changelog places them on deferred epics G–K. OD-01 blocks audit log and record revisions. OD-02 blocks a stronger concurrency design. The skill wants EARS, atomic capabilities, and the archetype only in `constitution.yaml`.
- **Options.**
  - Re-decompose 61 capabilities and demote P0 rows that have no Phase 1 ticket. Pros: a shorter PRD. Cons: silent scope drop. Oscar forbade that.
  - Full Stage 1 rewrite for voice and EARS. Pros: cleaner prose. Cons: churns settled product text for no behavior change. Quick pass skips it.
  - No product edit. One documentation fix: `vision.md` still has an Archetype section. The skill puts the archetype only in `constitution.yaml`, which already has it (primary Library/SDK, secondary CLI/Tooling and System/Native, confidence high, same rationale).
- **Recommendation.** No product delta. Remove the duplicated Archetype section from `vision.md`. Keep the sentence that the product is open source from the first release; move it into the executive summary. Do not touch jobs, capabilities, constraints, glossary, out-of-scope, or the archetype block.
- **Ruling.** That recommendation.
- **Why.** The archetype text is already the structured block. Leaving a second copy invites drift. Rewriting capabilities would be a scope edit with nobody here to rule it.

### B-Q2. Do OD-01 and OD-02 close or gain siblings?

- **Upstream.** `reports/open-decisions.yaml`. Both `status: open`, closure `ruling`, ruler Operator. Interim assumptions are already applied on the out-of-scope files and the mid-edit flow.
- **Options.** Close them by adopting the recommendation as Oscar's answer. Or leave them open. Or add a new entry for the epic split.
- **Recommendation.** Leave both open. Do not add an entry. The epic split is a planning choice under a delegation, not a deferred product question.
- **Ruling.** OD-01 and OD-02 stay open and unanswered. No new register entry.
- **Why.** Only the operator defers, and only the operator closes a ruling-closure entry. The delegation says to take skill recommendations for questions this interview would ask. It does not answer questions he already left open. The interim assumptions continue to apply.

---

## Theme C — Stage 2

`validate` is satisfied: every P0 job has a flow, every P0 capability appears on one. The skill asks for more than that. A flow is one story per P0 job, not a chapter per capability group. There are 20 flows: JOB-01 has 2, JOB-02 has 2, JOB-03 has 7, JOB-04 has 5, JOB-05 has 4. The conservation notes list the merge candidates and did not merge.

Boundaries, edges, strategy, resilience, and risks are in place. Kinds match a library plus CLI tools (module, process, container, or the snapshot file). The diagram title uses the product name. No vendor or engine leak that this pass has to route. Depth and deletion sentences sit on the boundary assumptions. This pass does not reopen the boundary set: the code does not settle it, and Oscar did not ask for a new topology.

### C-Q1. Do we merge the chapter flows into one flow per P0 job?

- **Upstream.** Designing-solution-architecture output contract and checklist. Conservation merge list in the architecture notes. Sidecars and tickets cite the 20 slugs. Deleting a slug before those citations move fails TS-010 and TSK-007. The validator does not error on extra flows; ARC-003 warns only when nothing references a flow.
- **Options.**
  - Leave 20 flows. Pros: validate stays green with no citation edits. Cons: fails the skill checklist. The next reader keeps treating a capability group as a flow.
  - Delete the chapters in the Stage 2 commit. Pros: one flow per job immediately. Cons: that commit does not validate, and Stage 2 cannot edit the citing files.
  - Expand five survivor flows now, retarget citations in Stage 3 and Stage 4, then delete the chapters in a Stage 2 patch at the end of the same PR.
- **Recommendation.** The third option. Survivors and what they absorb:
  - **JOB-01.** Keep `flow-adopter-onboarding`. Absorb `flow-schema-capture-and-scaffold`.
  - **JOB-02.** Keep `flow-drift-detection-at-build`. Absorb `flow-schema-migration-reconcile`.
  - **JOB-03.** Keep `flow-windowed-browsing`. Absorb `flow-degraded-connectivity`, `flow-filter-sort-search`, `flow-relations`, `flow-master-detail-follow`, `flow-workspace-persistence`, and `flow-deep-link`.
  - **JOB-04.** Keep `flow-provider-contract-and-capabilities`. Absorb `flow-conformance-validation`, `flow-multi-backend-binding`, and `flow-unauthenticated-and-session`. Cite CAP-049 here in a short section that points at the upload chapter on the JOB-05 flow.
  - **JOB-05.** Keep `flow-mutation-lifecycle`. Absorb `flow-form-rendering-and-validation`, `flow-mid-edit-drift-warning`, and the object-upload ordering (dispatch-time, object-first, best-effort cleanup). Keep `flow-draft-persistence` as its own chapter inside this flow. The source says drafts live outside the mutation lifecycle; the merge must keep that separation visible.
- **Ruling.** That merge. Every capability id, boundary, and failure path on a deleted file lands as a named section of the survivor. No behavior is cut. Slugs above are the ones citations move to. The other 15 files are deleted only in the closing Stage 2 patch, after Stage 3 and Stage 4 cite only the five survivors. Expect ARC-003 warnings on the unreferenced chapters after the Stage 4 retarget and before that deletion. The PR ends with those warnings gone.
- **Why.** One commit cannot both delete the files and keep validate green, because the citations live in later stages. Holding the deletion until the end preserves both the checklist and a green PR.

---

## Theme D — Stage 3

Decisions pass, Evolution. No new ADR. The expensive choices (snapshot module, typed builders, async-fn HTTP, git rev pin, replica overlay, pagination split, standalone CLI, compose showcase, sparse patch, layout file, substrate family) are already ruled in the 2026-07-09 and 2026-08-21 sessions. Design-it-twice does not run again for them. A new replica-entry sidecar is an entity list under ADR-005, not a new decision.

`guidelines.md` already records the development policy this skill requires: open source, contributions under MIT, local verification is the four CI commands, contribution CI is those checks, no coverage quota, no test-per-ticket rule, release-plz is a separate workflow and is not in the tree. This pass does not reopen that policy.

There is no `live_verification` block. No sidecar is `pinned: true`. Upgrade Phase 3 was left for this realign.

### D-Q1. Which shapes get `pinned: true`?

- **Upstream.** Specifying-technical-implementation: pin a shape when two epics that can run in the same wave depend on it, and write the entities and fields the consumers need. The recommended graph (Theme E) is the wave map this ruling uses. Current graph has one concurrent pair, C and E, and they do not share a sidecar.
- **Options.** Pin every sidecar. Pin none until a wave actually shares one. Pin only the shapes the new concurrent lanes share.
- **Recommendation.** Pin two. Leave the rest unpinned, on purpose.
  - **`provider`** (`tech-spec/contracts/provider.meta.yaml`). Wave 3 runs the tracer core and the HTTP adapter against this shape after Epic B has created it. Companion entities the consumers need: Resource, FieldIdent, FieldSet, UpdatePatch, the typed Query, Window and cursor, GetListParams and GetListResult, DataError, MutationError, DataProvider including the bulk methods and the singular-only conditional update, Capabilities and PaginationMode, PermissionHints, AuthProvider, and NoAuth. No new operations.
  - **Replica query entry**, a new sidecar `tech-spec/contracts/replica-entry.meta.yaml` plus companion `replica-entry.md`. Surface `library`. `artifact_path`: `crates/gpui-admin-core/src/replica/entry.rs`. `pinned: true`. Certainty `assumed`. Leave `owner` empty. The creating ticket is the tracer-core ticket that owns that file (GA-M001 after the rename; until Stage 4 lands, GA-C001's scope already covers the path). Entities: query key (filter, sort), window demand, record install, observer notification, contained per-record drift. Wave 4 runs the tracer shell and Epic D against this surface. D may extend the file. D may not break these fields. The compatibility policy already covers a contract change.
- **Not pinned, and why.**
  - `object_store`. One creator (inside B). The implementation epic is deferred J. No second active epic in the same wave.
  - `resource_builder`. The builder epic creates it. The scaffolder epic is a later wave, not the same wave. Pin it only if Stage 4 puts two builder consumers in one wave. This graph does not.
  - `cli`, `schema-snapshot`. Epic E creates them. Epic F consumes them in a later wave.
  - `workspace-layout`. Only the tracer shell.
  - `deep_link`. No active epic implements it. GA-F007's `registry/assert.rs` is not the deep-link creator and must not become one.
  - Mutation coordinator. The tracer core creates `mutation/mod.rs`. Epic D extends it in a later wave. Serial, so not pinned.
- **Ruling.** Pin `provider` and add the pinned `replica-entry` sidecar as specified. Do not pin the others. Do not copy a raw artifact into `tech-spec/`.
- **Why.** Pinning is what makes the wider waves safe. Pinning everything would freeze shapes that only one lane writes.

### D-Q2. Which live-verification recipes are declared?

- **Upstream.** The skill: declare a recipe for a shipped surface whose tests cannot drive the real interface; a CLI invocation or a library contract test needs no second recipe. `exists: false` needs an owning active ticket. The upgrade skill: do not add `live_probe` inside the Stage 3 commit; Stage 4 adds it when it plans the ticket. TS-002 rejects an owner that is not an active ticket, so the owner ids must be tickets that exist today and that Stage 4 will not rename.
- **Options.** A recipe per surface (CLI help, library, desktop, compose, deep link). Or only the two gaps tests cannot see. Or none until the binaries exist, which is what `guidelines.md` says now.
- **Recommendation.** Two recipes, both `exists: false`.
  - **`showcase-stack`.** Surface: the compose data API behind the CLI `showcase` verb. Launch: `cargo run -p gpui-admin-cli -- showcase up`. Doctor: `curl -sf localhost:3000/users?limit=1`. Drive kind: command. Evidence: the HTTP response body. Cleanup: the showcase down verb. Owner: **GA-E003** (stays in Epic E). Gap: unit tests do not start the compose stack.
  - **`tracer-window`.** Surface: the desktop tracer. Launch: `cargo run -p showcase --features tracer`. Doctor: the process is up. Drive kind: manual (scroll an unloaded region; quit and relaunch). Evidence: a screenshot or a log line that shows placeholder rows, then real rows, and a restored dock. Cleanup: exit the process. Owner: **GA-C002** (stays in Epic C). Gap: a headless test does not show the frame.
  - **No CLI-help recipe.** `cargo test -p gpui-admin-cli cli::tree` drives the binary.
  - **No library recipe.** The conformance suite is the interface check.
  - **No deep-link recipe.** There is no active ticket to own it. State that limitation in the guidelines body. Epic G remains deferred.
- **Ruling.** Those two recipes, those owners, no others. Stage 4 adds `live_probe` as a supplementary mode on GA-E003 and GA-C002 only, citing the recipe. Gherkin stays the primary mode. No other ticket gains `live_probe`.
- **Why.** The current guidelines text waits until the stack exists. The skill wants the recipe declared now, with `exists: false` and an owner, so Stage 4 can cite it. Naming GA-U001 or any other not-yet ticket would fail TS-002. That is why the shell tickets keep the C prefix (Theme E).

### D-Q3. What happens to the three TS-004 warnings?

- **Upstream.** stack.yaml rows ICU4X family, keyring, rust_decimal, version string `*(pin at planning)*`, absent from `Cargo.lock`.
- **Options.** Invent versions. Drop the rows. Leave the warnings until the ticket that needs the crate chooses the version.
- **Recommendation.** Leave all three. rust_decimal is chosen inside GA-E001 (the format-2 decimal scalar is already that ticket's scope). ICU4X waits for deferred presentation formatting. keyring waits for the deferred session kit. No new ticket, and no version invented in this PR.
- **Ruling.** That recommendation. Stage 4 writes one line on GA-E001: choosing the rust_decimal pin is part of the ticket, and the TS-004 warning for that row ends when the pin matches the lockfile. The other two warnings remain, with the reason in the Stage 3 changelog.
- **Why.** A pin the source left open is not a fact this interview can measure. The crate is not in the tree.

### D-Q4. Do verification commands need new rows before Stage 4?

- **Upstream.** TSK-005: a ticket command must be quoted from `guidelines.md`. Stage 4 will add commands only if a renamed spike path or a new probe command is not already listed. GA-C002 and GA-E003 commands are already listed. Spike files `SPK-GA-C005.md` and `SPK-GA-F006.md` stay put because those tickets are not renamed.
- **Recommendation.** Add a command row only for a string Stage 4 will quote that is not already there. Do not delete the pre-rename `SPK-C005.md` and `SPK-F006.md` rows in this PR; nothing has to quote them, and deleting them is harmless only after a grep shows no ticket quotes them. Stage 4 greps before relying on a deletion.
- **Ruling.** Stage 3 adds the two recipes and any missing command string. It does not remove a command a ticket still quotes.
- **Why.** A green Stage 4 commit depends on the command list. The old spike paths are already quoted as `exists: true` and the files are not at those paths; `test -s` is the binary, so TS-001 stays quiet. Leaving the stale rows is ugly and harmless. Removing them is optional cleanup inside Stage 3 if the grep is empty.

---

## Theme E — Stage 4, parallelism

### E-Q1. Which dependencies are real, and which edges exist only because two epics share a path?

- **Upstream.** Ticket scopes and the lifted edges in `tasks/changelog.yaml` v0.3.1. TSK-009: two active epics with no dependency path cannot share a scope path or a patchable tech-spec file. Overlap is prefix-based. A brace glob is one string, so `replica/{mod.rs,entry.rs}` does not look like a prefix of `replica/entry.rs` even when both edit `entry.rs`.
- **Findings the next planner must treat as hard.**
  - **GA-B000** edits `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, and `.github/workflows/ci.yml`. Every later crate build sits on that re-pin. This is the serial head.
  - **GA-E003** also edits `ci.yml`. That is the only reason Epic E depends on Epic B. The CLI does not need the provider trait to compile.
  - **GA-C001** creates `replica/mod.rs` and `replica/entry.rs`. **GA-D002** edits `entry.rs`. Same file.
  - **GA-C003** creates `mutation/mod.rs`. **GA-D003** edits `mutation/mod.rs` and adds `replica/overlay.rs`. Same file for `mod.rs`.
  - **GA-B006** creates `conformance/src/mock.rs`. Epic B also owns the `conformance/src` directory. **GA-D006** edits `mock.rs`. Safe only because D is downstream of B.
  - **Epic E** owns the directory `crates/gpui-admin-cli/src/cmd`. **GA-F005** owns `cmd/check.rs` under it. Safe only because F is downstream of E.
  - **GA-C002, GA-C004, GA-C005** do not edit replica or mutation files. They need the query-entry surface. They do not need Epic D's later state machine.
  - **GA-B004** (HTTP adapter) depends only on the re-pin. The mock path does not depend on it. The tracer uses the mock, not the adapter.
  - **GA-F001** (builder) writes `resource/`. It does not edit replica, mutation, or the tracer example if the "port the tracer declaration" check is a test under `resource/` that reconstructs the declaration. The obligation to delete the hand-written impls and keep every C and D test green is **GA-F002**, which stays after those tests exist.
  - **GA-F004** (scaffolder) depends on the builder and on Epic E's snapshot. It does not depend on D or on the shell.
  - **F002** still needs Epic E (snapshot tokens), the builder, the tracer core, the tracer shell tests, and Epic D. Dropping any of those would drop the exit criterion ("regenerate the tracer; C and D suites pass unchanged").
- **Recommendation.** Use those file and contract facts. Do not keep an edge whose only cause can be removed by giving one epic the file. Do not drop an edge that protects a shared file or the F002 exit criterion.
- **Ruling.** That reading is the input to E-Q2.
- **Why.** The current E→B edge is a `ci.yml` accident. The current D→C edge is a real shared file, partly hidden by brace globs. The planner has to write literal paths for `entry.rs` and `mutation/mod.rs` so TSK-009 can see them.

### E-Q2. What is the target epic graph?

- **Upstream.** E-Q1. Stage 4 rules: epics are the dependency nodes; tickets depend only inside the epic; split when the parts are scope-disjoint and the split widens a wave or shortens the longest chain; foundation holds the shared substrate and every missing pinned contract's creating ticket; product epics are vertical slices; tooling contains no product behavior; 121 points are conserved; ticket ids are `<ACRONYM>-<EPIC><NNN>`, so a ticket that changes epic is renamed, and the changelog maps old id to new id. Estimates stay 250 authored lines per point (`estimate_source: planned`). There is still no INFO-CAL ratio. Do not copy EPIC-A into an estimate.
- **Options.**
  - Keep the five epics and only drop E's dependency on B. Pros: no renames. Cons: E then shares `ci.yml` with B, which TSK-009 rejects. And the 99-point chain does not shrink, because E is already off that chain.
  - Extract the re-pin, then run E beside the rest of B, and also pull the shell, the HTTP adapter, the builder, and the scaffolder off the spine where the files allow.
  - Re-slice D into a browse epic and an edit epic that run side by side. Pros: looks like two vertical slices. Cons: D002, D003, and D007 share the replica, the mutation file, and the interleaving suite. They are not scope-disjoint. The split is not safe.
  - Pull deferred epics G–K into this wave set. Pros: more lanes. Cons: that adds scope to the active plan. Those epics have no tickets on purpose.
- **Recommendation.** The second option. Kinds: P, B, and H are foundation. E, M, R, Q, C, D, and F are product. Nothing new is tooling (EPIC-A completed that role). D stays one epic: it is the headless completion of the tracer vertical, not a new "all repositories" layer. It cannot run beside M because of `entry.rs` and `mutation/mod.rs`.

Point totals are the current ticket efforts. Nothing is re-estimated. 3+16+22+10+3+8+26+11+5+17 = 121.

| Wave | Epic | Kind | Points | Was | Depends on |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | **P** Substrate re-pin | foundation | 3 | GA-B000 | — |
| 2 | **B** Provider contract, conformance, and mock | foundation | 16 | GA-B001, B002, B003, B005, B006 | P |
| 2 | **E** Toolchain MVP | product | 22 | unchanged tickets | P |
| 3 | **M** Tracer core | product | 10 | GA-C001, GA-C003 | B |
| 3 | **H** HTTP client adapter | foundation | 3 | GA-B004 | B |
| 3 | **R** Typed builder | product | 8 | GA-F001 | B |
| 4 | **D** Replica and mutation core | product | 26 | unchanged tickets | M |
| 4 | **C** Tracer shell | product | 11 | GA-C002, GA-C004, GA-C005 | M |
| 4 | **Q** Scaffolder | product | 5 | GA-F004 | R, E |
| 5 | **F** Derivation and drift | product | 17 | GA-F002, F003, F005, F006, F007 | M, C, D, R, E |

Longest chain: P → B → M → D → F = 3+16+10+26+17 = **72 points**. Widest wave: **3**. Waves: **5**. Wave-time, if a wave waits for its slowest epic: 3 + max(16, 22) + max(10, 3, 8) + max(26, 11, 5) + 17 = **78**. Today the rendered chain is 99 and the wave-time is 22 + max(21, 22) + 26 + 30 = 100.

Id map, old to new. Every other ticket id stays.

| New id | Old id | Effort |
| :--- | :--- | :--- |
| GA-P001 | GA-B000 | 3 |
| GA-H001 | GA-B004 | 3 |
| GA-M001 | GA-C001 | 5 |
| GA-M002 | GA-C003 | 5 |
| GA-R001 | GA-F001 | 8 |
| GA-Q001 | GA-F004 | 5 |

Inside the new epics, ticket `depends_on` stays as it was when both ends remain in the epic. Cross-epic ticket edges become epic `depends_on` and the ticket's `depends_on` drops the foreign id. In particular, GA-F002 no longer depends on GA-F001; Epic F depends on R. GA-B004's dependency on GA-B000 becomes Epic H depending on B (B depends on P). GA-C004 and GA-C005 still depend on GA-C002.

`estimated_diff_lines`, at 250 per point: P 750, B 4000, E 5500, M 2500, H 750, R 2000, D 6500, C 2750, Q 1250, F 4250. Sum 30250, the same as today's five estimates.

Priorities are the wave numbers, shared inside a wave (P 1; B and E 2; M, H, and R 3; D, C, and Q 4; F 5). Priority does not create an edge. The v0.3.1 serial priority list is retired in the changelog with a pointer at this record.

Capabilities move with the work, and none are removed from the active set: B keeps CAP-044, CAP-045, CAP-046, CAP-052. M takes CAP-018, CAP-019, CAP-020. C takes CAP-006, CAP-010, CAP-036. R takes CAP-003 and CAP-034. Q takes CAP-003. F keeps CAP-004 and CAP-031. P and H have an empty capability list (schema allows it). D's capability list stays. Deferred G–K capabilities stay off the active epics, still listed in the changelog outline.

Patchable files, no shared file inside a wave: P takes `stack.yaml` and ADR-011. B takes `provider.meta.yaml`, `object_store.meta.yaml`, and ADR-003. H takes ADR-003 only after B (H depends on B, so the repeat is legal). E keeps its current list. M takes none of the layout sidecar (that moves to C with GA-C004). C keeps `workspace-layout.schema.meta.yaml`. D keeps ADR-005. R takes `resource_builder.meta.yaml` and ADR-002. Q takes `cli.meta.yaml` (E is a dependency, so E may keep it too). F keeps ADR-001, ADR-002, and `resource_builder.meta.yaml` (F depends on R). No epic lists a raw artifact.

Scope constraints the planner writes onto the epics:

- After P merges, only Epic E edits `.github/workflows/ci.yml` (the showcase job on GA-E003). B, H, M, R, C, D, Q, and F do not list that file.
- Only Epic M edits the workspace `Cargo.toml` member list, to add `examples/showcase`. No other active epic adds a dependency or a member. The HTTP adapter, the builder, and the CLI use dependencies already in `[workspace.dependencies]`.
- Epic H owns `crates/gpui-admin-core/src/provider/http.rs` and the `mod http` line in `provider/mod.rs`. Epic B does not list `http.rs` and does not declare `mod http`, so B's pull request compiles without H.
- Epic R does not edit files under `examples/showcase` or `replica/` or `mutation/`. The tracer declaration is reconstructed in a `resource/` test. GA-F002 remains the ticket that deletes the hand-written impls.
- Epic C and Epic D list `replica/entry.rs` and `mutation/mod.rs` as literals on the epic that actually edits them (M and D for those two files; C lists neither). Brace globs may stay as additional includes. They must not be the only declaration of a shared file.
- GA-F007 keeps `crates/gpui-admin-core/src/registry/assert.rs` only. It does not gain the registry directory and it does not implement deep links.
- Epic D remains the only active editor of `conformance/src/mock.rs` after B merges, and of the replica files M created.
- One workspace build is heavy. Concurrent epics are still planned concurrent: each runs in its own worktree and its own pull request. A single machine should not run two full workspace builds at once. That is an execution note, not a reason to put the edges back.

Flows on every moved or retargeted ticket change to the five survivor slugs from C-Q1, in the same Stage 4 commit that retargets the rest of the tickets.

`constitution.yaml` concurrency already says one worktree per epic, branch `type/description`, merge squash. Leave it. It matches the execution discipline. Stage 4 does not invent a different merge.

Render after the epic edits. The closing report quotes the new wave table, the widest wave, and the longest chain. Those numbers are the acceptance check for this delta. If render disagrees, the path lists overlap and the planner fixes the lists. The planner does not put an edge back just to make the picture match this table.

- **Ruling.** This graph is the Stage 4 delta. Do not write it as part of the interview. Stage 4 writes it.
- **Why.** It is the widest split that keeps shared files ordered, keeps the pinned surfaces in place before their consumers, and keeps all 121 points. Pulling E forward does not by itself shorten the old chain (E was already beside C). The chain drops because the shell (11), the HTTP adapter (3), the builder (8), and the scaffolder (5) leave the spine, and because the re-pin (3) is no longer glued to the 19 points of contract work that E does not need. 22+21+26+30 became 16+10+26+17 on the spine, plus the 3-point re-pin in front: 72.

### E-Q3. What must not be parallel, even though it would shorten the chain further?

- **Upstream.** E-Q1 file list. F002's exit criterion. The skill's rule that a pinned contract is landed and verified before concurrent consumers, not sketched in both lanes.
- **Recommendation.** Do not run M beside D. Do not split D. Do not run two editors of `ci.yml` or of `Cargo.toml` in one wave. Do not start F002 before M, C, D, R, and E. Do not move object-store implementation, deep links, drafts, or the session kit into this graph. Do not drop GA-B003's trait reservation out of B to save three points: the conformance suite's ticket depends on that trait ticket, and splitting the trait ticket in half is a scope risk for a three-point saving that does not change wave-time (wave 2 is already as long as E, at 22).
- **Ruling.** Those limits are part of the graph.
- **Why.** Safe means the second lane does not edit the first lane's file and does not depend on an unpinned shape the first lane is still changing.

### E-Q4. Foundation versus tooling, and the priority order.

- **Upstream.** The skill's foundation table for Library/SDK: public API skeleton, build and publish pipeline, one exported function with its contract test. Tooling: workspace, lint, format, CI skeleton, no product behavior. Priority, when the user gives an order: that order. The user's order is now "maximum safe parallelism," which replaces serial A→F. The skill's default (no paid service first, deterministic core before optional, primary actor's main job before secondary actors) still fits this graph.
- **Recommendation.** EPIC-A remains the completed tooling epic. P, B, and H are the foundation: re-pin, the public provider contract, the conformance suite, the mock, and the HTTP adapter. They are thicker than "one function" because the tracer's mock has to pass the suite before M starts. Thinning B further blocks M. E is product, not tooling: it is the CLI vertical for JOB-01 and JOB-02. Calling E tooling would hide product behavior in a tooling epic, which the skill forbids.
- **Ruling.** Those kinds stand. Priority follows the wave table in E-Q2. The Adopter's capture path (E, then R and Q, then F) starts in wave 2, beside the contract, which is as early as the re-pin allows. The Operator's browsing path (M, then C beside D, then F) is the long chain. That matches both goals.
- **Why.** The old priorities were a stand-in for serial edges. The edges are explicit now. Leaving the old numbers in place would tell the next reader to run them one at a time again.

### E-Q5. Plan-for-execution and size-and-split checklist.

- **Upstream.** The Stage 4 sections "Plan for execution" and "Size and split." Today's epics have per-ticket commands, stop conditions, and planned line estimates. They do not name the shared-file constraints, and the brace globs hide overlaps. Estimates sit under the 10,000 to 15,000 line guide (the largest today is F at 7500; the largest after the split is D at 6500).
- **Recommendation.** Stage 4 writes the scope constraints from E-Q2 into the epic files and the changelog. It does not add a test-per-ticket rule, a coverage quota, or a new acceptance mode except the two supplementary `live_probe`s from D-Q2. Check ownership stays the command already on the ticket. `diff_exclusions` in `constitution.yaml` stay (`**/Cargo.lock`, `**/*.snap`). The changelog states there is no INFO-CAL ratio and that 250 lines per point is the same interim assumption as v0.3.1, recomputed per epic from the tickets that moved.
- **Ruling.** That recommendation.
- **Why.** The split is the size-and-split action. The checklist items that are already true (Fibonacci effort, in-epic dependencies, no dates, no out-of-scope reintroduction) stay true. The items that are false (hidden file overlap, serial priority, shell and builder stuck on the spine) are this delta.

---

## Ordered realignment plan

Each pass is Evolution. One pull request, stage commits in this order, review loop, squash merge. `validate` is run at the end of each commit. The only commit allowed to see ARC-003 warnings is the Stage 4 commit, and only until the closing Stage 2 patch deletes the chapter flows.

1. **Stage 1 — small delta, not a product delta.** In `vision.md`, remove the Archetype section. The structured block in `constitution.yaml` is already canonical. Keep the open-source sentence by moving it into the executive summary. Changelog patch entry. Do not edit jobs, capabilities, constraints, glossary, out-of-scope, or the archetype block. Do not close OD-01 or OD-02.

2. **Stage 2 — flow merge, part one.** Expand the five survivor flows listed in C-Q1 so each holds every absorbed chapter, capability, boundary, and failure path. Leave the 15 chapter files in place. Changelog entry against the PRD version this commit reads. Boundaries, strategy, resilience, and risks are unchanged. No product scope and no boundary redesign.

3. **Stage 3 — decisions pass.** The whole upgrade Phase 3 delta plus the citation retarget:
   - Pin `provider` with the entity list in D-Q1.
   - Add pinned `replica-entry` sidecar and companion. `owner` empty. No raw file under `tech-spec/`.
   - Declare recipes `showcase-stack` (owner GA-E003) and `tracer-window` (owner GA-C002), both `exists: false`, as in D-Q2. State in the body that deep links have no local recipe because Epic G has no ticket.
   - Retarget every sidecar `flows` list onto the five survivor slugs only.
   - Add any verification-command row Stage 4 will quote that is missing. Do not invent ICU4X, keyring, or rust_decimal versions.
   - No new ADR. No design-it-twice. No `live_probe` on tickets (Stage 4 does that). No product-scope change.
   - Changelog entry with the upstream PRD and architecture versions.

4. **Stage 4 — the graph in E-Q2.** Rewrite the epic files to that wave table, with the id map, the literal shared paths, the scope constraints, the capability split, the patchable-file split, the survivor flow slugs on every ticket, and supplementary `live_probe` on GA-E003 and GA-C002 only. Recompute `estimated_diff_lines`. Retire the serial priority note in the changelog and cite this record as the ruling. Keep G–K in the changelog as deferred outlines with no tickets. Do not add a rust_decimal epic; add the one-line pin obligation on GA-E001. Run `render`. The rendered chain is the check: target 72 points, widest wave 3, five waves. If the render shows a shared path inside a wave, fix the path list. Do not re-serialize to hide it.

5. **Stage 2 — closing patch.** Delete the 15 chapter flow files. Confirm every capability id and every failure section is still present on a survivor. Changelog patch. `validate` returns to 0 errors and the ARC-003 warnings are gone. The three TS-004 warnings remain.

**No stage is empty.** Stage 1's delta is documentation only. Stages 2, 3, and 4 carry the skill alignment. Stage 4 carries the parallelism.

**After the PR.** Review loop, squash merge. Execution of P then the later waves is not this authorization. The next execution reads the rendered graph, the pinned provider and replica-entry contracts, and the two recipes.

## Open decisions

OD-01 and OD-02 remain open. See `reports/open-decisions.yaml`. This interview added none and closed none.

## Addendum

Review round 1. Two corrections. OD-01 and OD-02 stay open and unanswered. Their ids, questions, options, recommendations, and interim assumption text are unchanged. This addendum adds no register entry.

**Query key.** D-Q1 listed the replica-entry query key as (filter, sort). That list omitted Provider `Query.search` (`Option<String>`, distinct from filters). The omission was an oversight, not a decision. The pinned key is (filter, sort, search). The file is not in the tree, and no consumer has used the pin, so the correction is a patch of an unused pin (tech-spec v0.3.2). `flow-windowed-browsing`, chapter "Typed filters, sort, and search", already treats a supported search term as part of the query key.

**Register paths.** OD-02 `blocks` and `applied_by` named `architecture/flows/flow-mid-edit-drift-warning.md`. That chapter is "Chapter: Mid-edit drift warning" of `architecture/flows/flow-mutation-lifecycle.md` (Absorbed from: `flow-mid-edit-drift-warning`). Both fields now name the survivor. The survivor was not already on either list, so each field holds it once.

## Addendum 2

Review round 2, batch C1. D-Q3's ruling that rust_decimal is chosen inside GA-E001 is superseded for rust_decimal. OD-01 and OD-02 stay open and unanswered. Their ids, questions, options, recommendations, and interim assumption text are unchanged. This addendum adds no register entry. ICU4X and keyring stay *(pin at planning)*, and D-Q3 still holds for those two.

**Question.** Epic B (wave 2, concurrent with Epic E) needs `rust_decimal` for Provider `FilterValue`, and the Snapshot exemplar needs `uuid`, `time`, and `rust_decimal::Decimal`. None of the three is a direct workspace dependency. `time` and `rust_decimal` are absent from `Cargo.lock`. `uuid` is only transitive, locked at 1.23.4. A per-epic manifest edit cannot stay scope-disjoint, and after P and E no later epic owns a manifest or `Cargo.lock`.

**Ruling.** EPIC-P owns the dependency baseline. It is the only epic that edits a manifest or `Cargo.lock`, and it lands `uuid`, `time`, and `rust_decimal` at the `stack.yaml` pins. No later epic edits a manifest or `Cargo.lock`. `uuid` is pinned at 1.23.4, the version `Cargo.lock` already locks. `time` is pinned at 0.3.55 and `rust_decimal` at 1.43.0, the crates.io stable versions checked on 2026-12-10. The one-line pin obligation on GA-E001 is retired by this ruling. Stage 4's following batch records the EPIC-P ownership in the epic files. This addendum does not edit `tasks/`.

**Why.** A pin chosen inside GA-E001 cannot reach `FilterValue`, because Epic B does not own `Cargo.lock` and runs beside E. Leaving the version as *(pin at planning)* leaves the exemplar uncompilable once the showcase manifest is frozen without those crates. One baseline owner keeps the manifest edits scope-disjoint.
