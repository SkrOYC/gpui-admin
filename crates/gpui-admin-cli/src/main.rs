//! The `gpui-admin` command-line tool: schema introspection, snapshotting, and
//! scaffolding (B1 + B3, ADR-007). Command tree: `tech-spec/contracts/cli.md`.

mod cmd;
mod introspect;
mod scaffold;
mod snapshot;

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(cmd::run(std::env::args_os()))
}
