//! `gpui-admin check`: offline dry-run drift report (GA-F005).
//!
//! Shares the exact drift evaluation engine in `gpui-admin-macros/src/drift.rs`
//! (`one logic, two reporters`): build-time macros emit spanned compile errors,
//! while `gpui-admin check` emits human (stderr) or `--format json` (stdout)
//! reports and exits with code 3 when drift is present.

#[path = "../../../gpui-admin-macros/src/drift.rs"]
mod drift;

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{CheckArgs, Format, exit};

const DEFAULT_SNAPSHOT: &str = "src/schema.rs";
const DEFAULT_DECL_DIR: &str = "src/admin";

/// Machine-readable drift report emitted by `gpui-admin check --format json`.
#[derive(Debug, Serialize)]
struct CheckReport {
    status: &'static str,
    snapshot: String,
    drift_count: usize,
    findings: Vec<ReportedFinding>,
}

/// One stale declaration finding with its source `file` and 1-based `line`.
#[derive(Debug, Serialize)]
struct ReportedFinding {
    file: String,
    line: usize,
    kind: &'static str,
    resource: String,
    subject: String,
    message: String,
}

pub(crate) fn run(args: &CheckArgs) -> u8 {
    // `cmd/mod.rs` is outside GA-F005's owned scope; keep its shared stub helper
    // referenced from a live path so `-D warnings` stays clean.
    let _ = super::not_yet_implemented as fn(&str) -> u8;
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    run_in_dir(
        Path::new("."),
        Path::new(DEFAULT_SNAPSHOT),
        Path::new(DEFAULT_DECL_DIR),
        args.format,
        &mut stdout,
        &mut stderr,
    )
}

fn scan_declarations(
    root: &Path,
    decl_dir_rel: &Path,
    truth: &drift::SnapshotTruth,
    reported: &mut Vec<ReportedFinding>,
    stderr: &mut dyn Write,
) -> Result<(), u8> {
    let decl_root = root.join(decl_dir_rel);
    if !decl_root.is_dir() {
        return Ok(());
    }
    let mut files = Vec::new();
    collect_rs_files(&decl_root, &mut files);
    files.sort();
    for file_path in files {
        let rel_display = file_path
            .strip_prefix(root)
            .unwrap_or(&file_path)
            .to_string_lossy()
            .into_owned();
        let src = std::fs::read_to_string(&file_path).map_err(|err| {
            let _ = writeln!(
                stderr,
                "gpui-admin check: cannot read declaration `{rel_display}`: {err}"
            );
            exit::USAGE
        })?;
        let ast = syn::parse_file(&src).map_err(|err| {
            let _ = writeln!(
                stderr,
                "gpui-admin check: cannot parse declaration `{rel_display}`: {err}"
            );
            exit::USAGE
        })?;
        let findings = drift::check_file_against_snapshot(truth, &ast);
        append_reported(&rel_display, &src, &findings, reported);
    }
    Ok(())
}

fn emit_report(
    snapshot_rel: &Path,
    format: Format,
    reported: Vec<ReportedFinding>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let has_drift = !reported.is_empty();
    match format {
        Format::Json => {
            let report = CheckReport {
                status: if has_drift { "drift" } else { "ok" },
                snapshot: snapshot_rel.to_string_lossy().into_owned(),
                drift_count: reported.len(),
                findings: reported,
            };
            match serde_json::to_string_pretty(&report) {
                Ok(json) => {
                    let _ = writeln!(stdout, "{json}");
                }
                Err(err) => {
                    let _ = writeln!(stderr, "gpui-admin check: json serialization error: {err}");
                    return exit::USAGE;
                }
            }
        }
        Format::Human => {
            if has_drift {
                for finding in &reported {
                    let _ = writeln!(
                        stderr,
                        "{}:{}: {}",
                        finding.file, finding.line, finding.message
                    );
                }
                let _ = writeln!(
                    stderr,
                    "gpui-admin check: {} drift finding(s) detected",
                    reported.len()
                );
            } else {
                let _ = writeln!(stderr, "gpui-admin check: ok (no drift)");
            }
        }
    }
    if has_drift { exit::DRIFT } else { exit::OK }
}

fn run_in_dir(
    root: &Path,
    snapshot_rel: &Path,
    decl_dir_rel: &Path,
    format: Format,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let snapshot_path = root.join(snapshot_rel);
    let snapshot_src = match std::fs::read_to_string(&snapshot_path) {
        Ok(src) => src,
        Err(err) => {
            let _ = writeln!(
                stderr,
                "gpui-admin check: cannot read snapshot `{}`: {err}",
                snapshot_rel.display()
            );
            return exit::USAGE;
        }
    };

    let snapshot_ast = match syn::parse_file(&snapshot_src) {
        Ok(ast) => ast,
        Err(err) => {
            let _ = writeln!(
                stderr,
                "gpui-admin check: cannot parse snapshot `{}`: {err}",
                snapshot_rel.display()
            );
            return exit::USAGE;
        }
    };

    let truth = drift::extract_snapshot_truth_from_file(&snapshot_ast);
    let mut reported = Vec::new();

    let mut snap_findings = Vec::new();
    drift::check_snapshot_format(&truth, &snapshot_ast.items, &mut snap_findings);
    drift::check_items_against_snapshot(&truth, &snapshot_ast.items, &mut snap_findings);
    append_reported(
        &snapshot_rel.to_string_lossy(),
        &snapshot_src,
        &snap_findings,
        &mut reported,
    );

    if let Err(code) = scan_declarations(root, decl_dir_rel, &truth, &mut reported, stderr) {
        return code;
    }

    emit_report(snapshot_rel, format, reported, stdout, stderr)
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn append_reported(
    file_display: &str,
    source: &str,
    findings: &[drift::DriftFinding],
    out: &mut Vec<ReportedFinding>,
) {
    let mut last_line_by_needle: Vec<(String, usize)> = Vec::new();
    for finding in findings {
        let search_after = last_line_by_needle
            .iter()
            .find(|(n, _)| n == &finding.needle)
            .map_or(0, |(_, line)| *line);
        let line = find_line_for_needle(source, &finding.needle, search_after);
        if let Some(entry) = last_line_by_needle
            .iter_mut()
            .find(|(n, _)| n == &finding.needle)
        {
            entry.1 = line;
        } else {
            last_line_by_needle.push((finding.needle.clone(), line));
        }
        out.push(ReportedFinding {
            file: file_display.to_owned(),
            line,
            kind: finding.kind.as_str(),
            resource: finding.resource.clone(),
            subject: finding.subject.clone(),
            message: finding.message.clone(),
        });
    }
}

fn find_line_for_needle(source: &str, needle: &str, after_line: usize) -> usize {
    if needle.is_empty() {
        return 1;
    }
    // Prefer the first occurrence after `after_line` so multiple stale sites
    // in the same file report distinct line numbers.
    for (idx, line_str) in source.lines().enumerate() {
        let one_based = idx + 1;
        if one_based > after_line && line_str.contains(needle) {
            return one_based;
        }
    }
    // Fallback to the first occurrence anywhere in the file.
    for (idx, line_str) in source.lines().enumerate() {
        if line_str.contains(needle) {
            return idx + 1;
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_project(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gpui-admin-check-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/admin"))
            .unwrap_or_else(|e| panic!("create scratch dir: {e}"));
        dir
    }

    const VALID_SNAPSHOT: &str = r#"
pub const SNAPSHOT_FORMAT: u32 = 2;

pub mod user {
    pub struct FieldMeta {
        pub name: &'static str,
        pub field: UserField,
        pub nullable: bool,
        pub server_owned: bool,
    }

    pub struct User {
        pub id: i64,
        pub email: String,
        pub bio: Option<String>,
    }

    pub enum UserField {
        Id = 0,
        Email = 1,
        Bio = 2,
    }

    pub const FIELDS: &[FieldMeta] = &[
        FieldMeta { name: "id", field: UserField::Id, nullable: false, server_owned: true },
        FieldMeta { name: "email", field: UserField::Email, nullable: false, server_owned: false },
        FieldMeta { name: "bio", field: UserField::Bio, nullable: true, server_owned: false },
    ];
}
"#;

    #[test]
    fn clean_project_exits_zero_and_reports_ok_json() {
        let dir = scratch_project("clean");
        std::fs::write(dir.join("src/schema.rs"), VALID_SNAPSHOT).expect("write snapshot");
        std::fs::write(
            dir.join("src/admin/user.rs"),
            r#"
pub fn users_resource() {
    let _ = Builder::new()
        .field(UserField::Email, |f| f.required(true))
        .field(UserField::Bio, |f| f.required(false))
        .projection(&[UserField::Id, UserField::Email])
        .relation("self", "users");
}
"#,
        )
        .expect("write decl");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Json,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::OK);
        assert!(stderr.is_empty(), "json mode must not write to stderr");
        let parsed: serde_json::Value = serde_json::from_slice(&stdout).expect("valid json stdout");
        assert_eq!(parsed["status"], "ok");
        assert_eq!(parsed["drift_count"], 0);
        assert_eq!(parsed["findings"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn stale_declaration_exits_three_with_file_and_line_in_json() {
        let dir = scratch_project("stale-json");
        std::fs::write(dir.join("src/schema.rs"), VALID_SNAPSHOT).expect("write snapshot");
        std::fs::write(
            dir.join("src/admin/user.rs"),
            "pub fn users_resource() {\n    let _ = Builder::new()\n        .field(UserField::Bio, |f| f.required(true));\n}\n",
        )
        .expect("write decl");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Json,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::DRIFT);
        assert_eq!(stderr, [] as [u8; 0]);
        let parsed: serde_json::Value = serde_json::from_slice(&stdout).expect("valid json stdout");
        assert_eq!(parsed["status"], "drift");
        assert_eq!(parsed["drift_count"], 1);
        let finding = &parsed["findings"][0];
        assert_eq!(finding["file"], "src/admin/user.rs");
        assert_eq!(finding["line"], 3);
        assert_eq!(finding["kind"], "nullability_contradiction");
        assert_eq!(finding["resource"], "users");
        assert_eq!(finding["subject"], "bio");
        assert!(
            finding["message"]
                .as_str()
                .is_some_and(|m| m.contains("required(true)") && m.contains("nullable: true"))
        );
    }

    #[test]
    fn all_drift_classes_reported_in_human_mode_with_exit_three() {
        let dir = scratch_project("all-classes");
        std::fs::write(dir.join("src/schema.rs"), VALID_SNAPSHOT).expect("write snapshot");
        std::fs::write(
            dir.join("src/admin/user.rs"),
            r#"pub fn users_resource() {
    let _ = Builder::new()
        .column(UserField::MiddleName)
        .projection(&[UserField::Id, UserField::Ghost])
        .relation("org", "orgs");
}
"#,
        )
        .expect("write decl");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Human,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::DRIFT);
        assert!(stdout.is_empty(), "human mode must write only to stderr");
        let err_text = String::from_utf8_lossy(&stderr);
        assert!(err_text.contains("src/admin/user.rs:3:"), "{err_text}");
        assert!(err_text.contains("src/admin/user.rs:4:"), "{err_text}");
        assert!(err_text.contains("src/admin/user.rs:5:"), "{err_text}");
        assert!(err_text.contains("UserField::MiddleName"), "{err_text}");
        assert!(err_text.contains("UserField::Ghost"), "{err_text}");
        assert!(err_text.contains("orgs"), "{err_text}");
    }

    #[test]
    fn incompatible_snapshot_format_exits_three() {
        let dir = scratch_project("bad-format");
        std::fs::write(
            dir.join("src/schema.rs"),
            "pub const SNAPSHOT_FORMAT: u32 = 1;\n",
        )
        .expect("write snapshot");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Json,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::DRIFT);
        let parsed: serde_json::Value = serde_json::from_slice(&stdout).expect("valid json stdout");
        assert_eq!(
            parsed["findings"][0]["kind"],
            "incompatible_snapshot_format"
        );
        assert_eq!(parsed["findings"][0]["line"], 1);
    }

    #[test]
    fn missing_snapshot_exits_usage() {
        let dir = scratch_project("missing");
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Human,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::USAGE);
    }

    #[test]
    fn turbofish_belongs_to_missing_target_exits_drift() {
        let dir = scratch_project("turbofish-belongs-to");
        std::fs::write(dir.join("src/schema.rs"), VALID_SNAPSHOT).expect("write snapshot");
        std::fs::write(
            dir.join("src/admin/user.rs"),
            "pub fn users_resource() {\n    let _ = Builder::new()\n        .belongs_to::<Organization>(UserField::Id);\n}\n",
        )
        .expect("write decl");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Json,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::DRIFT);
        let parsed: serde_json::Value = serde_json::from_slice(&stdout).expect("valid json stdout");
        assert_eq!(parsed["drift_count"], 1);
        assert_eq!(parsed["findings"][0]["kind"], "missing_relation_target");
        assert_eq!(parsed["findings"][0]["subject"], "Organization");
        assert_eq!(parsed["findings"][0]["line"], 3);
    }

    #[test]
    fn nested_inline_incompatible_snapshot_format_exits_drift() {
        let dir = scratch_project("nested-format");
        std::fs::write(
            dir.join("src/schema.rs"),
            "pub mod schema {\n    pub const SNAPSHOT_FORMAT: u32 = 1;\n}\n",
        )
        .expect("write snapshot");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Json,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::DRIFT);
        let parsed: serde_json::Value = serde_json::from_slice(&stdout).expect("valid json stdout");
        assert_eq!(
            parsed["findings"][0]["kind"],
            "incompatible_snapshot_format"
        );
        assert_eq!(parsed["findings"][0]["line"], 2);
    }

    #[test]
    fn missing_snapshot_format_marker_exits_drift() {
        let dir = scratch_project("missing-format");
        std::fs::write(
            dir.join("src/schema.rs"),
            "pub mod user {\n    pub struct User { pub id: i64 }\n}\n",
        )
        .expect("write snapshot");

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_in_dir(
            &dir,
            Path::new("src/schema.rs"),
            Path::new("src/admin"),
            Format::Json,
            &mut stdout,
            &mut stderr,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(code, exit::DRIFT);
        let parsed: serde_json::Value = serde_json::from_slice(&stdout).expect("valid json stdout");
        assert_eq!(
            parsed["findings"][0]["kind"],
            "incompatible_snapshot_format"
        );
        assert!(
            parsed["findings"][0]["message"]
                .as_str()
                .is_some_and(|m| m.contains("SNAPSHOT_FORMAT"))
        );
    }
}
