//! Contract test: the command tree, flags, defaults, and exit codes match
//! `tech-spec/contracts/cli.md`.

use clap::CommandFactory;

use crate::cmd::{Cli, exit, run};

fn sub<'a>(command: &'a clap::Command, path: &[&str]) -> &'a clap::Command {
    path.iter().fold(command, |c, name| {
        c.find_subcommand(name)
            .unwrap_or_else(|| panic!("missing subcommand {name}"))
    })
}

fn names(command: &clap::Command) -> Vec<&str> {
    command
        .get_subcommands()
        .map(clap::Command::get_name)
        .collect()
}

/// `(long flag, default)` for every non-builtin argument.
fn flags(command: &clap::Command) -> Vec<(String, Option<String>)> {
    command
        .get_arguments()
        .filter(|a| !matches!(a.get_id().as_str(), "help" | "version"))
        .map(|a| {
            let name = a
                .get_long()
                .map_or_else(|| format!("<{}>", a.get_id()), |l| format!("--{l}"));
            let default = a
                .get_default_values()
                .first()
                .map(|v| v.to_string_lossy().into_owned());
            (name, default)
        })
        .collect()
}

fn flag(name: &str, default: Option<&str>) -> (String, Option<String>) {
    (name.to_string(), default.map(str::to_string))
}

#[test]
fn command_tree_matches_contract() {
    let cli = Cli::command();
    cli.clone().debug_assert();
    assert_eq!(cli.get_name(), "gpui-admin");
    assert_eq!(names(&cli), ["introspect", "scaffold", "check", "showcase"]);
    assert_eq!(names(sub(&cli, &["introspect"])), ["postgres", "openapi"]);
    assert_eq!(names(sub(&cli, &["showcase"])), ["up", "down", "seed"]);
}

#[test]
fn flags_and_defaults_match_contract() {
    let cli = Cli::command();
    let selection = [
        flag("--include", None),
        flag("--exclude", None),
        flag("--out", Some("src/schema.rs")),
    ];
    let mut postgres = vec![flag("--url", None), flag("--schema", Some("public"))];
    postgres.extend(selection.clone());
    assert_eq!(flags(sub(&cli, &["introspect", "postgres"])), postgres);
    let mut openapi = vec![flag("--spec", None)];
    openapi.extend(selection);
    assert_eq!(flags(sub(&cli, &["introspect", "openapi"])), openapi);
    assert_eq!(
        flags(sub(&cli, &["scaffold"])),
        [
            flag("<resources>", None),
            flag("--all", None),
            flag("--snapshot", Some("src/schema.rs")),
            flag("--out-dir", Some("src/admin/")),
            flag("--force", None),
        ]
    );
    assert_eq!(
        flags(sub(&cli, &["check"])),
        [flag("--format", Some("human"))]
    );
    let formats: Vec<String> = sub(&cli, &["check"])
        .get_arguments()
        .filter(|a| a.get_id() == "format")
        .flat_map(clap::Arg::get_possible_values)
        .map(|v| v.get_name().to_string())
        .collect();
    assert_eq!(formats, ["human", "json"]);
    for verb in ["up", "down", "seed"] {
        assert_eq!(flags(sub(&cli, &["showcase", verb])), []);
    }
}

#[test]
fn help_at_every_level_exits_zero_and_lists_the_contract() {
    let levels: [(&[&str], &[&str]); 10] = [
        (&[], &["introspect", "scaffold", "check", "showcase"]),
        (&["introspect"], &["postgres", "openapi"]),
        (
            &["introspect", "postgres"],
            &[
                "--url <CONNECTION_URL>",
                "--schema <NAME>",
                "[default: public]",
                "--include <GLOB>",
                "--exclude <GLOB>",
                "--out <PATH>",
                "[default: src/schema.rs]",
            ],
        ),
        (
            &["introspect", "openapi"],
            &[
                "--spec <PATH|URL>",
                "--include <GLOB>",
                "--exclude <GLOB>",
                "--out <PATH>",
            ],
        ),
        (
            &["scaffold"],
            &[
                "[RESOURCE]...",
                "--all",
                "--snapshot <PATH>",
                "--out-dir <PATH>",
                "[default: src/admin/]",
                "--force",
            ],
        ),
        (
            &["check"],
            &["--format <FORMAT>", "[default: human]", "human", "json"],
        ),
        (&["showcase"], &["up", "down", "seed"]),
        (&["showcase", "up"], &[]),
        (&["showcase", "down"], &[]),
        (&["showcase", "seed"], &[]),
    ];
    for (path, expected) in levels {
        let mut args = vec!["gpui-admin"];
        args.extend(path);
        args.push("--help");
        assert_eq!(run(&args), exit::OK, "{args:?}");
        let help = sub(&Cli::command(), path)
            .clone()
            .render_long_help()
            .to_string();
        for needle in expected {
            assert!(
                help.contains(needle),
                "{path:?} help lacks {needle:?}:\n{help}"
            );
        }
    }
}

#[test]
fn usage_errors_exit_one() {
    assert_eq!(run(["gpui-admin"]), exit::USAGE);
    assert_eq!(run(["gpui-admin", "bogus"]), exit::USAGE);
    assert_eq!(run(["gpui-admin", "check", "--format", "xml"]), exit::USAGE);
    assert_eq!(run(["gpui-admin", "introspect", "openapi"]), exit::USAGE);
    assert_eq!(run(["gpui-admin", "scaffold"]), exit::USAGE);
}

#[test]
fn unfinished_verbs_exit_one() {
    assert_eq!(run(["gpui-admin", "check"]), exit::USAGE);
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("gpui-admin-cli-tree-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("scratch dir: {e}"));
    dir
}

#[test]
fn scaffold_refuses_owned_file_without_force() {
    let dir = scratch("refuse");
    let owned = dir.join("user.rs");
    std::fs::write(&owned, "// Adopter-owned\n").unwrap_or_else(|e| panic!("{e}"));
    let out_dir = dir.to_string_lossy().into_owned();
    assert_eq!(
        run(["gpui-admin", "scaffold", "User", "--out-dir", &out_dir]),
        exit::REFUSED
    );
    assert_eq!(
        std::fs::read_to_string(&owned).ok().as_deref(),
        Some("// Adopter-owned\n")
    );
    let entries = std::fs::read_dir(&dir).map_or(0, Iterator::count);
    assert_eq!(entries, 1, "scaffold touched the out dir");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scaffold_with_missing_snapshot_exits_usage_without_writing() {
    let dir = scratch("missing-snap");
    let out_dir = dir.to_string_lossy().into_owned();
    let missing = dir.join("nonexistent-schema.rs");
    let snapshot = missing.to_string_lossy().into_owned();
    assert_eq!(
        run([
            "gpui-admin",
            "scaffold",
            "Ticket",
            "--snapshot",
            &snapshot,
            "--out-dir",
            &out_dir,
        ]),
        exit::USAGE
    );
    assert_eq!(std::fs::read_dir(&dir).map_or(0, Iterator::count), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
