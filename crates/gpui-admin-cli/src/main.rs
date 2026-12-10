//! The `gpui-admin` command-line tool: schema introspection, snapshotting, and
//! scaffolding (B1 + B3, ADR-007). Command tree: `tech-spec/contracts/cli.md`.

mod cmd;
mod introspect;
mod scaffold;
// Fed by the introspect frontends (GA-E004, GA-E005).
#[allow(dead_code)]
mod snapshot;

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(cmd::run(std::env::args_os()))
}
