//! Snapshot-to-builder Scaffolder (B3, EPIC-Q).
//!
//! Parses a format-2 Schema Snapshot (`schema.rs`) and writes one formatted,
//! Adopter-owned declaration file per selected Resource in canonical
//! `gpui_admin_core::resource` builder style.

mod emit;
mod parse;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use crate::cmd::{ScaffoldArgs, exit};
use crate::snapshot::model::{singular, snake};

use parse::{ParsedResource, ParsedSnapshot};

/// Executes `gpui-admin scaffold` and returns the contract exit code.
pub(crate) fn run(args: &ScaffoldArgs) -> u8 {
    // Fast overwrite refusal for explicitly named resources so existing
    // Adopter-owned files are protected before touching the Snapshot.
    if !args.force && !args.all {
        let owned = existing_paths(
            args.resources
                .iter()
                .map(|r| args.out_dir.join(format!("{}.rs", snake(&singular(r))))),
        );
        if !owned.is_empty() {
            report_refused(&owned);
            return exit::REFUSED;
        }
    }

    let source = match fs::read_to_string(&args.snapshot) {
        Ok(text) => text,
        Err(error) => {
            eprintln!(
                "gpui-admin: scaffold: cannot read Snapshot {}: {error}",
                args.snapshot.display()
            );
            return exit::USAGE;
        }
    };

    let snapshot = match parse::parse_snapshot(&source) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            eprintln!(
                "gpui-admin: scaffold: invalid Snapshot {}: {error:#}",
                args.snapshot.display()
            );
            return exit::USAGE;
        }
    };

    let selected = match select_resources(&snapshot, args) {
        Ok(selected) => selected,
        Err(message) => {
            eprintln!("gpui-admin: scaffold: {message}");
            return exit::USAGE;
        }
    };

    let targets: Vec<(&ParsedResource, PathBuf)> = selected
        .into_iter()
        .map(|res| (res, output_path(&args.out_dir, res)))
        .collect();

    if !args.force {
        let owned = existing_paths(targets.iter().map(|(_, path)| path.clone()));
        if !owned.is_empty() {
            report_refused(&owned);
            return exit::REFUSED;
        }
    }

    // Render all files before touching disk so a failure writes nothing.
    let mut rendered = Vec::with_capacity(targets.len());
    for (resource, path) in targets {
        match emit::emit_resource(&snapshot, resource) {
            Ok(code) => rendered.push((path, code)),
            Err(error) => {
                eprintln!(
                    "gpui-admin: scaffold: failed to emit `{}`: {error:#}",
                    resource.key
                );
                return exit::USAGE;
            }
        }
    }

    if let Err(error) = fs::create_dir_all(&args.out_dir) {
        eprintln!(
            "gpui-admin: scaffold: cannot create output directory {}: {error}",
            args.out_dir.display()
        );
        return exit::USAGE;
    }

    for (path, code) in rendered {
        if let Err(error) = fs::write(&path, code) {
            eprintln!(
                "gpui-admin: scaffold: cannot write {}: {error}",
                path.display()
            );
            return exit::USAGE;
        }
        eprintln!("gpui-admin: wrote {}", path.display());
    }

    exit::OK
}

fn output_path(out_dir: &Path, resource: &ParsedResource) -> PathBuf {
    out_dir.join(format!("{}.rs", resource.module_name))
}

fn existing_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if path.exists() && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

fn report_refused(owned: &[PathBuf]) {
    for path in owned {
        eprintln!(
            "gpui-admin: refusing to overwrite Adopter-owned {} (pass --force)",
            path.display()
        );
    }
}

fn select_resources<'a>(
    snapshot: &'a ParsedSnapshot,
    args: &ScaffoldArgs,
) -> Result<Vec<&'a ParsedResource>, String> {
    if args.all {
        return Ok(snapshot.resources.iter().collect());
    }

    let mut selected: Vec<&'a ParsedResource> = Vec::new();
    for requested in &args.resources {
        let normalized = snake(&singular(requested));
        let found = snapshot.resources.iter().find(|res| {
            res.record_name.eq_ignore_ascii_case(requested)
                || res.key.eq_ignore_ascii_case(requested)
                || res.module_name.eq_ignore_ascii_case(requested)
                || res.module_name == normalized
        });
        let Some(resource) = found else {
            let available: Vec<&str> = snapshot
                .resources
                .iter()
                .map(|r| r.record_name.as_str())
                .collect();
            return Err(format!(
                "unknown Resource `{requested}` (available: {})",
                available.join(", ")
            ));
        };
        if !selected.iter().any(|r| r.key == resource.key) {
            selected.push(resource);
        }
    }
    Ok(selected)
}
