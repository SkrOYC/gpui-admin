//! Compile-fail UI fixture tests for schema-drift diagnostics (GA-F003).
//!
//! Invokes `rustc` directly against the compiled `gpui_admin_macros` proc-macro
//! dylib so every fixture is verified with real compiler spans and exact
//! diagnostic messages — zero extra crate dependencies required.

use std::path::{Path, PathBuf};
use std::process::Command;

struct UiExpectation {
    fixture: &'static str,
    should_fail: bool,
    expected_line: Option<usize>,
    expected_substrings: &'static [&'static str],
}

fn collect_dylibs(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            let sub_out = path.join("out");
            if sub_out.is_dir() {
                collect_dylibs(&sub_out, ext, out);
            }
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let matches_prefix =
            name.starts_with("libgpui_admin_macros") || name.starts_with("gpui_admin_macros");
        if matches_prefix && path.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(path);
        }
    }
}

fn find_proc_macro_dylib(test_exe: &Path) -> (PathBuf, PathBuf) {
    let ext = if cfg!(target_os = "macos") {
        "dylib"
    } else if cfg!(target_os = "windows") {
        "dll"
    } else {
        "so"
    };

    let mut search_dirs = Vec::new();
    if let Some(parent) = test_exe.parent() {
        search_dirs.push(parent.to_path_buf());
    }
    // Support Cargo's build-dir layout (`target/<profile>/build/gpui-admin-macros/<hash>/out/ui-<hash>`)
    // as well as the classic `target/<profile>/deps/ui-<hash>` layout.
    for ancestor in test_exe.ancestors() {
        if ancestor.file_name().and_then(|n| n.to_str()) == Some("gpui-admin-macros") {
            search_dirs.push(ancestor.to_path_buf());
        }
        let deps = ancestor.join("deps");
        if deps.is_dir() {
            search_dirs.push(deps);
            break;
        }
    }

    let mut candidates = Vec::new();
    for dir in &search_dirs {
        collect_dylibs(dir, ext, &mut candidates);
    }

    candidates.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    let dylib = candidates.pop().unwrap_or_else(|| {
        panic!(
            "could not locate gpui_admin_macros proc-macro dylib from {}",
            test_exe.display()
        )
    });
    let dep_dir = dylib.parent().expect("dylib parent dir").to_path_buf();
    (dylib, dep_dir)
}

fn run_fixture(exp: &UiExpectation) {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture_path = manifest_dir.join("tests").join("ui").join(exp.fixture);
    assert!(
        fixture_path.exists(),
        "missing UI fixture {}",
        fixture_path.display()
    );

    let test_exe = std::env::current_exe().expect("current_exe");
    let (macro_dylib, deps_dir) = find_proc_macro_dylib(&test_exe);

    let out_dir = std::env::temp_dir().join(format!("gpui-admin-ui-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&out_dir);
    let out_file = out_dir.join(format!("{}.rlib", exp.fixture.replace('.', "_")));

    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
    let output = Command::new(&rustc)
        .arg("--edition=2024")
        .arg("--crate-type=lib")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(&out_file)
        .arg("--extern")
        .arg(format!("gpui_admin_macros={}", macro_dylib.display()))
        .arg("-L")
        .arg(format!("dependency={}", deps_dir.display()))
        .arg(&fixture_path)
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn {rustc}: {e}"));

    let _ = std::fs::remove_file(&out_file);

    let stderr = String::from_utf8_lossy(&output.stderr);
    if exp.should_fail {
        assert!(
            !output.status.success(),
            "fixture `{}` unexpectedly compiled!\nstderr:\n{stderr}",
            exp.fixture
        );
    } else {
        assert!(
            output.status.success(),
            "fixture `{}` failed to compile!\nstderr:\n{stderr}",
            exp.fixture
        );
    }

    if let Some(line) = exp.expected_line {
        let needle = format!("{}:{line}:", exp.fixture);
        assert!(
            stderr.contains(&needle),
            "fixture `{}` diagnostic did not point at line {line} (missing `{needle}`):\n{stderr}",
            exp.fixture
        );
    }

    for expected in exp.expected_substrings {
        assert!(
            stderr.contains(expected),
            "fixture `{}` stderr missing `{expected}`:\n{stderr}",
            exp.fixture
        );
    }
}

#[test]
fn drift_removed_field_fails_with_exact_span() {
    run_fixture(&UiExpectation {
        fixture: "removed_field.rs",
        should_fail: true,
        expected_line: Some(39),
        expected_substrings: &[
            "drift (removed field)",
            "UserField::MiddleName",
            "users",
            "Id, Email",
        ],
    });
}

#[test]
fn drift_nullability_contradiction_fails_with_exact_span() {
    run_fixture(&UiExpectation {
        fixture: "nullability_contradiction.rs",
        should_fail: true,
        expected_line: Some(47),
        expected_substrings: &[
            "drift (nullability contradiction)",
            "UserField::Bio",
            "bio",
            "required(true)",
            "nullable: true",
        ],
    });
}

#[test]
fn drift_relation_target_gone_fails_with_exact_span() {
    run_fixture(&UiExpectation {
        fixture: "relation_target_gone.rs",
        should_fail: true,
        expected_line: Some(38),
        expected_substrings: &[
            "drift (relation target gone)",
            "orgs",
            "not present in the Snapshot",
        ],
    });
}

#[test]
fn drift_vanished_projection_field_fails_with_exact_span() {
    run_fixture(&UiExpectation {
        fixture: "vanished_projection_field.rs",
        should_fail: true,
        expected_line: Some(38),
        expected_substrings: &[
            "drift (vanished projection field)",
            "UserField::Ghost",
            "no longer exists in the Snapshot",
        ],
    });
}

#[test]
fn incompatible_snapshot_format_fails_with_re_run_introspect() {
    run_fixture(&UiExpectation {
        fixture: "incompatible_snapshot_format.rs",
        should_fail: true,
        expected_line: Some(3),
        expected_substrings: &[
            "incompatible snapshot format 1 (expected 2)",
            "gpui-admin introspect",
        ],
    });
}

#[test]
fn clean_declaration_compiles_without_drift() {
    run_fixture(&UiExpectation {
        fixture: "clean_declaration.rs",
        should_fail: false,
        expected_line: None,
        expected_substrings: &[],
    });
}
