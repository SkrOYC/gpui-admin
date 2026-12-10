# GA-C002 live_probe evidence (`tracer-window`)

Ran two sequential launches of `cargo run -q -p showcase --features tracer --locked` at `1c65227` (combined Wave 1 head with EPIC-Q, EPIC-C, and EPIC-D merged) against a fresh `GPUI_ADMIN_LAYOUT_PATH=/tmp/tracer-probe-workspaces.json`:

1. **Launch 1 (`GPUI_ADMIN_PROBE_SCROLL=50000`):** `dock_mounted restored_from_disk=false`, persisted the split dock layout (`list:users` beside `edit:users`), scrolled to unloaded row `50000` (`before_settle=placeholder`), and settled (`after_settle=value(User 050000) tickets=1`).
2. **Launch 2 (`GPUI_ADMIN_PROBE_SCROLL=75000`):** `dock_mounted restored_from_disk=true` (restored the persisted layout from disk), scrolled to unloaded row `75000` (`before_settle=placeholder`), and settled (`after_settle=value(User 075000) tickets=1`).

Note: Workspace `Cargo.toml` pins `gpui-pre-platform 0.3.16` without Linux `x11`/`wayland` features, so on this CPU-only Linux VM the showcase executes in `gpui_linux` headless mode and emits structured probe telemetry (`tracer-probe.log`).
