//! Frontend equivalence (RSK-04): each paired fixture is captured by both
//! introspection frontends through the public CLI. The two Snapshots must be
//! byte-identical apart from the banner's `source:` provenance line, or differ
//! only on Fields the API half marks as weak truth (Snapshot invariant 5).
//! Marker rows and the Record comment's `inferred:` list are excluded from the
//! value comparison; each pair's report — the marked Fields whose captured
//! value differs, with their markers — is a golden.
//!
//! The catalog half needs the showcase PostgreSQL (`gpui-admin showcase up`);
//! without it the live comparison is skipped with a message, and only the API
//! half's golden runs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const SHOWCASE_URL: &str = "postgres://postgres:postgres@localhost:5432/showcase?connect_timeout=3";

/// `(pair, database schema, catalog DDL)`. `showcase` reads the normative DDL
/// the compose fixture already applied; the API half is PostgREST's own output.
const PAIRS: &[(&str, &str, Option<&str>)] = &[
    ("showcase", "showcase", None),
    ("library", "eq_library", Some("catalog.sql")),
    ("stock", "eq_stock", Some("catalog.sql")),
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/equivalence")
}

fn database_url() -> String {
    std::env::var("GPUI_ADMIN_TEST_PG_URL").unwrap_or_else(|_| SHOWCASE_URL.into())
}

/// Runs `gpui-admin introspect <args> --out <tmp>` and returns the Snapshot.
fn capture(pair: &str, frontend: &str, args: &[&str]) -> String {
    let out = std::env::temp_dir().join(format!(
        "gpui-admin-eq-{}-{pair}-{frontend}.rs",
        std::process::id()
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_gpui-admin"))
        .args(["introspect", frontend])
        .args(args)
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap_or_else(|e| panic!("running gpui-admin: {e}"));
    assert!(
        output.status.success(),
        "{pair}/{frontend}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "introspect writes nothing to stdout"
    );
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("{e}"));
    let _ = std::fs::remove_file(&out);
    text
}

fn capture_api(pair: &str) -> String {
    let spec = fixtures().join(pair).join(if pair == "showcase" {
        "openapi.json"
    } else {
        "api.json"
    });
    capture(pair, "openapi", &["--spec", &spec.to_string_lossy()])
}

/// Loads the pair's catalog half; `None` (with a message) when the database
/// is unreachable.
fn load_catalog(pair: &str, schema: &str, ddl: Option<&str>) -> Option<()> {
    let mut client = match postgres::Client::connect(&database_url(), postgres::NoTls) {
        Ok(client) => client,
        Err(error) => {
            eprintln!(
                "SKIPPED {pair}: showcase PostgreSQL unreachable ({error}); run `gpui-admin showcase up`"
            );
            return None;
        }
    };
    if let Some(ddl) = ddl {
        let sql = std::fs::read_to_string(fixtures().join(pair).join(ddl))
            .unwrap_or_else(|e| panic!("{e}"));
        client
            .batch_execute(&format!("drop schema if exists {schema} cascade;\n{sql}"))
            .unwrap_or_else(|e| panic!("loading {pair}/{ddl}: {e}"));
    }
    Some(())
}

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// Lines keyed by the `pub mod` they sit in (`""` outside any module).
fn lines(snapshot: &str) -> Vec<(String, String)> {
    let mut module = String::new();
    let mut out = Vec::new();
    for line in snapshot.lines().filter(|l| !l.starts_with("// source: ")) {
        if let Some(name) = line
            .strip_prefix("pub mod ")
            .and_then(|l| l.strip_suffix(" {"))
        {
            module = name.to_string();
        }
        // The Record comment's marker list is the marker itself, not a value.
        let line = line.find("; inferred: ").map_or(line, |at| &line[..at]);
        out.push((module.clone(), line.to_string()));
        if line == "}" {
            module.clear();
        }
    }
    out
}

fn counts(lines: &[(String, String)]) -> BTreeMap<&(String, String), i32> {
    let mut map = BTreeMap::new();
    for line in lines {
        *map.entry(line).or_insert(0) += 1;
    }
    map
}

/// The Field a differing line describes, as its field-enum variant.
fn field_of(line: &str) -> Option<String> {
    if let Some(at) = line.find("Field::") {
        let rest = &line[at + "Field::".len()..];
        return Some(
            rest.chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect(),
        );
    }
    let declaration = line.trim_start().strip_prefix("pub ")?;
    let ident = declaration.split(':').next()?.trim_start_matches("r#");
    line.contains("//").then(|| pascal(ident))
}

/// Checks the pair and returns its report. Panics on an unexplained difference.
fn compare(pair: &str, catalog: &str, api: &str) -> String {
    let (catalog, api) = (lines(catalog), lines(api));
    let mut marked: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for (module, line) in &api {
        if let Some(rest) = line.trim().strip_prefix("InferredMeta { field: ") {
            let field = field_of(line).unwrap_or_default();
            let aspect = rest
                .split("Aspect::")
                .nth(1)
                .unwrap_or_default()
                .trim_end_matches(" },")
                .to_string();
            marked
                .entry((module.clone(), field))
                .or_default()
                .insert(aspect);
        }
    }
    let (left, right) = (counts(&catalog), counts(&api));
    let mut differing: Vec<(&(String, String), &str)> = Vec::new();
    for key in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        let (l, r) = (
            left.get(key).copied().unwrap_or(0),
            right.get(key).copied().unwrap_or(0),
        );
        if l != r {
            differing.push((key, if l > r { "catalog" } else { "api" }));
        }
    }
    let mut explained: BTreeSet<(String, String)> = BTreeSet::new();
    let mut unexplained = Vec::new();
    let mut framing = Vec::new();
    for ((module, line), side) in &differing {
        let trimmed = line.trim();
        if trimmed == "];" || (trimmed.starts_with("pub const ") && trimmed.contains("= &[")) {
            framing.push(module.clone());
            continue;
        }
        if *side == "api" && trimmed.starts_with("InferredMeta {") {
            continue;
        }
        let aspects_ok = |field: &str, need: Option<&str>| {
            marked
                .get(&(module.clone(), field.to_string()))
                .is_some_and(|aspects| need.is_none_or(|need| aspects.contains(need)))
        };
        let ok = if trimmed.starts_with("JunctionMeta {") {
            marked
                .iter()
                .any(|((m, _), aspects)| m == module && aspects.contains("Relation"))
        } else if let Some(field) = field_of(line) {
            let need = trimmed.starts_with("RelationMeta {").then_some("Relation");
            let ok = aspects_ok(&field, need);
            if ok {
                explained.insert((module.clone(), field));
            }
            ok
        } else {
            false
        };
        if !ok {
            unexplained.push(format!("{side}: [{module}] {line}"));
        }
    }
    let explained_modules: BTreeSet<&String> = explained.iter().map(|(m, _)| m).collect();
    for module in framing {
        if !explained_modules.contains(&module) && !marked.keys().any(|(m, _)| *m == module) {
            unexplained.push(format!("table framing in [{module}]"));
        }
    }
    assert!(
        unexplained.is_empty(),
        "{pair}: differences not covered by a weak-truth marker:\n{}",
        unexplained.join("\n")
    );
    if marked.is_empty() {
        assert!(
            differing.is_empty(),
            "{pair}: an unmarked pair must be byte-identical"
        );
    }
    let mut report = format!(
        "pair {pair}: {} differing value line(s), all on weak-truth-marked Fields\n",
        differing.len()
    );
    for (module, field) in &explained {
        let aspects: Vec<&str> = marked[&(module.clone(), field.clone())]
            .iter()
            .map(String::as_str)
            .collect();
        let _ = writeln!(report, "{module}::{field}: {}", aspects.join(", "));
    }
    report
}

#[test]
fn paired_fixtures_are_equivalent() {
    for &(pair, schema, ddl) in PAIRS {
        let api = capture_api(pair);
        insta::with_settings!({ snapshot_path => fixtures().join("snapshots"), prepend_module_to_snapshot => false }, {
            insta::assert_snapshot!(format!("{pair}_api"), api);
        });
        if load_catalog(pair, schema, ddl).is_none() {
            continue;
        }
        let catalog = capture(
            pair,
            "postgres",
            &["--url", &database_url(), "--schema", schema],
        );
        assert!(catalog.contains(&format!("// source: postgres (schema \"{schema}\")\n")));
        assert!(
            !catalog.contains("InferredMeta { field"),
            "{pair}: the catalog half states every aspect"
        );
        let report = compare(pair, &catalog, &api);
        eprint!("{report}");
        insta::with_settings!({ snapshot_path => fixtures().join("snapshots"), prepend_module_to_snapshot => false }, {
            insta::assert_snapshot!(format!("{pair}_report"), report);
        });
    }
}

#[test]
fn comparison_rejects_an_unmarked_divergence() {
    let catalog = "pub mod user {\n        pub email: String, // NOT NULL; UNIQUE; kind: Text\n}\n";
    let api = "pub mod user {\n        pub email: String, // NOT NULL; kind: Text\n}\n";
    let result = std::panic::catch_unwind(|| compare("synthetic", catalog, api));
    assert!(
        result.is_err(),
        "an unmarked difference must fail equivalence"
    );
    assert_eq!(
        compare("synthetic", catalog, catalog),
        "pair synthetic: 0 differing value line(s), all on weak-truth-marked Fields\n"
    );
}
