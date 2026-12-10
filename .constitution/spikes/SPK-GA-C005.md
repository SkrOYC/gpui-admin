# Spike Report: GA-C005 Windowed Scrolling at the 10M Envelope

## Effort budget

- **Budget:** 3 points, the effort on ticket GA-C005. Research stops when the question is answered or the budget is spent, whichever comes first.
- **Spent:** 2 points. All four 10M-row benchmark scenarios and the two-launch `tracer-window` live probe completed within budget; nothing cut.

## 1. Context & Objective
- **Triggering upstream file/section:** `.constitution/architecture/risks.md` RSK-03; `.constitution/prd/constraints.md` NFC-01; `.constitution/tech-spec/adrs/ADR-006-pagination-capability-split.md`
- **Target:** Sustained frame rate of the virtualized-table ↔ query-entry binding over a synthetic 10,000,000-row collection: continuous scroll, random scrollbar jumps, fast scrubbing (window-fetch coalescing), and memoized-view rebuild cost. Go/no-go verdict on random-access windowing at envelope scale vs the sequential-frontier fallback.

## 2. Codebase Baseline
- **Current State:**
  - `crates/gpui-admin-ui/src/list/delegate.rs` implements `WindowedTableModel<R>` and `ReplicaTableDelegate<R>` over `gpui-component 0.13.0` (`TableDelegate` + `DataTable`) bound to `gpui_admin_core::replica::{Replica, QueryEntry, RecordStore, DriftError}`.
  - `rows_count()` reads `QueryEntry::total()` (returning `10_000_000` without materializing unloaded slots).
  - `on_visible_rows_changed(visible_range)` rebuilds a bounded `MemoizedWindow<R>` covering only `visible_range` (`O(V log N_loaded)`) and calls `Replica::plan_demand` over `visible_range` expanded by `overscan` (default 20 rows on each side).
  - Unloaded rows render immediately as `CellView::Placeholder` (skeleton bars) on the same frame; `invalidate_view()` increments the generation counter and refreshes the memoized slice when fetches settle.
- **Discovered Constraints:**
  1. **Unquantized per-frame fetch slivers during fast scroll:** `QueryEntry::demand_window` deduplicates already-covered and in-flight subranges accurately (81.1% row deduplication during fast scrubbing), but because each scroll tick shifts the overscanned window by a small delta (3–15 rows), `plan_demand` emits one small `FetchTicket` per scroll frame (500 tickets for 500 scrub frames, 1,993 tickets for 2,000 continuous-scroll frames). Against a real HTTP/Postgres provider, small unquantized slivers would multiply network RTTs unless demands are page-aligned (e.g., 64–128 row pages) and/or debounced during fast scrubbing.
  2. **Unbounded resident growth without eviction:** 1,000 random scrollbar jumps across 10,000,000 rows accumulated `loaded_len = 79,623` resident rows in `QueryEntry` and `RecordStore`. While lookup cost stays nearly flat up to 100,000 resident rows (see Scenario D), long-lived sessions hopping across millions of rows need an LRU window eviction cap in `GA-D002` to bound RSS.
  3. **Linear scan of `in_flight` ranges in `QueryEntry`:** Holding 500 concurrent in-flight tickets raised p95 of `on_visible_rows_changed` from `12.42 µs` (Scenario A) to `21.02 µs` (Scenario C). Quantizing to page-aligned windows + cancelling superseded scrub ranges keeps `in_flight` small (< 8 ranges).
  4. **Linux native windowing in `tracer-window` live probe:** Workspace `Cargo.toml` pins `gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16" }` with default features (`["multithreaded"]`), without `x11` or `wayland` enabled on `gpui_linux`. On this GPU-less Linux VM, `cargo run -p showcase --features tracer` executes cleanly via `gpui_linux` headless mode (mounting the full GPUI `Root` → `DockArea` → `TracerUserListPanel` + `TracerEditDockPanel` tree, persisting and restoring `workspaces.json`, and driving unloaded scroll → placeholder → settled real row), but does not map a native X11 window on `DISPLAY=:0`.

## 3. Options & Trade-offs

### Measured Distributions (10,000,000-row synthetic mock, `--release`, `rustc 1.100.0`)

Harness configuration: `TOTAL_ROWS = 10_000_000`, `VISIBLE_ROWS = 40` (4 columns = 160 cells rendered per frame), `OVERSCAN = 20` (80-row demand window). Measured in `--release` on CPU-only Linux VM.

| Scenario | Samples | p50 (µs) | p95 (µs) | p99 (µs) | max (µs) | % of 16.67 ms (60 Hz) at p99 | Notes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **A. Continuous scroll** (+3 rows/frame, settle on demand) | 2,000 frames | 10.91 | 12.42 | 16.08 | 37.26 | 0.10% | 1,993 tickets, 5,977 rows fetched (exact delta) |
| **B1. Random jumps — placeholder frame** (uniform over `[0, 9,999,960]`) | 1,000 jumps | 4.17 | 5.34 | 16.45 | 222.76 | 0.10% | 159,112 placeholder cells rendered immediately |
| **B2. Random jumps — post-settle frame** (`invalidate_view` + 160 cells) | 1,000 jumps | 10.01 | 11.09 | 22.52 | 273.81 | 0.14% | 160,000 loaded cells; `loaded_len = 79,623` |
| **C. Fast scrubbing** (+15 rows/frame while fetches stay in-flight) | 500 frames | 11.85 | 21.02 | 22.87 | 36.49 | 0.14% | 40,000 naive vs 7,565 demanded rows (**81.1% dedup**) |
| **D1. Memo rebuild** (1,000 resident rows) | 500 rebuilds | 8.35 | 8.58 | 13.49 | 18.26 | 0.08% | 40 visible rows × 4 cols |
| **D2. Memo rebuild** (10,000 resident rows) | 500 rebuilds | 8.58 | 8.91 | 14.09 | 65.81 | 0.08% | +0.23 µs vs 1K resident |
| **D3. Memo rebuild** (50,000 resident rows) | 500 rebuilds | 8.91 | 8.98 | 9.22 | 17.56 | 0.06% | +0.56 µs vs 1K resident |
| **D4. Memo rebuild** (100,000 resident rows) | 500 rebuilds | 9.11 | 9.19 | 9.45 | 14.65 | 0.06% | +0.76 µs vs 1K resident (100× scale) |

### Live Probe (`tracer-window`, `cargo run -p showcase --features tracer --locked`)

Two-launch probe against `GPUI_ADMIN_LAYOUT_PATH=/tmp/tracer-probe-workspaces.json`:
- **Launch 1 (fresh):** `dock_mounted restored_from_disk=false` → persisted valid schema v1 split (`list:users` | `edit:users`) → scrolled to unloaded row `50000` → `before_settle=placeholder` → `after_settle=value(User 050000) tickets=1`.
- **Launch 2 (relaunch):** `dock_mounted restored_from_disk=true` → restored persisted split from disk → scrolled to unloaded row `75000` → `before_settle=placeholder` → `after_settle=value(User 075000) tickets=1`.

### Option Comparison

| Dimension | Option 1: Random-access windowing (current `WindowedTableModel` + `QueryEntry`) | Option 2: Sequential-frontier fallback (RSK-03 fallback) |
| --- | --- | --- |
| **Frame time at 10M rows (p99)** | `16.08–22.87 µs` (< 0.15% of 60 Hz budget, < 0.28% of 120 Hz budget) | Similar for sequential scroll; cannot jump directly to arbitrary offset |
| **Scrollbar UX** | Direct drag/jump to any offset in `[0, 10M)` with immediate skeleton placeholders | Limited to cursor-frontier / "load more"; breaks jump-to-offset UX on offset-capable providers |
| **Provider compatibility (ADR-006)** | Native for offset/range providers; cursor-only providers still use `Window::Cursor` frontier | Forces lowest-common-denominator UX onto offset-capable providers |
| **Memory & network guardrails needed** | Needs page-aligned quantization (64–128 rows), scrub debounce/cancel, and LRU eviction cap in `GA-D002` | Simpler eviction, but loses random-access UX |

## 4. Execution Directives
- **Chosen Option:** **GO — Keep random-access windowing** (`WindowedTableModel` + `Replica::plan_demand` + `QueryEntry`) for offset-capable providers at the 10M envelope. Do **not** trigger the RSK-03 sequential-frontier fallback.
- **Why it fits:**
  - The data-binding + memoization + cell-view hot path takes **~10–23 µs at p99** across continuous scroll, random scrollbar jumps, fast scrubbing, and 100K resident rows — roughly **700× faster than the 16.67 ms (60 Hz) frame budget** and **360× faster than the 8.33 ms (120 Hz) budget**.
  - Memoized-view rebuild scales logarithmically with resident row count (`8.35 µs` at 1K → `9.11 µs` at 100K resident rows), independent of the 10,000,000 total count.
  - `QueryEntry::demand_window` already eliminates 81.1% of redundant row fetches under fast scrubbing.
  - The remaining issues (unquantized small fetch slivers and unbounded resident growth over long sessions) are straightforward policy parameters in `GA-D002`, not structural blockers.
- **Downstream Backlog Impact:**
  - **`GA-D002` (Replica windowing & eviction policy):**
    1. Quantize range demands to fixed page boundaries (recommended: `PAGE_SIZE = 128`, `OVERSCAN = 32` rows) so scrolling by 3–15 rows does not emit 1 HTTP request per frame.
    2. Debounce / cancel superseded in-flight scrub tickets (e.g., 50–80 ms settle window when scroll velocity exceeds 1 page/frame) to cap concurrent `in_flight` ranges at ≤ 4–8.
    3. Add LRU window eviction once `loaded_len` exceeds a configurable resident cap (recommended default: `25,000–50,000` rows per `QueryEntry`) to keep process RSS bounded during long multi-jump sessions.
  - **Deferred Epic H list-binding tickets:** Proceed as planned on the `WindowedTableModel` / `ReplicaTableDelegate` contract; no architectural rewrite required. Keep `Window::Cursor` frontier mode strictly for cursor-only providers per ADR-006.
  - **Linux desktop manifest follow-up (non-blocking):** When enabling native Linux desktop rendering for `showcase` (outside `EPIC-C`'s manifest freeze), enable `x11` / `wayland` features on `gpui_platform` (e.g., behind a platform/desktop feature) so `cargo run -p showcase --features tracer` maps a native X11/Wayland window in addition to headless mode.
