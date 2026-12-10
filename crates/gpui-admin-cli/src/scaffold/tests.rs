//! Unit and `insta` golden tests for the Snapshot-to-builder Scaffolder.

use std::fs;
use std::path::{Path, PathBuf};

use crate::cmd::{exit, run};
use crate::snapshot::emit::emit as emit_snapshot;
use crate::snapshot::model::{
    Aspect, EnumType, Field, FieldKind, Relation, Resource, Snapshot, Source,
};

use super::emit::emit_resource;
use super::parse::parse_snapshot;

fn field(name: &str, kind: FieldKind) -> Field {
    Field {
        name: name.into(),
        kind,
        enum_type: None,
        nullable: false,
        server_owned: false,
        unique: false,
        primary_key: false,
        inferred: Vec::new(),
    }
}

fn id() -> Field {
    Field {
        server_owned: true,
        unique: true,
        primary_key: true,
        ..field("id", FieldKind::Uuid)
    }
}

fn relation(via: &str, target_key: &str) -> Relation {
    Relation {
        via: via.into(),
        target_key: target_key.into(),
    }
}

fn full_snapshot_source() -> String {
    let mut snapshot = Snapshot {
        source: Source::Postgres {
            schema: "public".into(),
        },
        binding: "default".into(),
        enums: vec![EnumType {
            name: "user_status".into(),
            variants: vec!["active".into(), "suspended".into(), "invited".into()],
        }],
        resources: vec![
            Resource {
                key: "users".into(),
                fields: vec![
                    id(),
                    field("org_id", FieldKind::Uuid),
                    field("name", FieldKind::Text),
                    Field {
                        unique: true,
                        ..field("email", FieldKind::Text)
                    },
                    Field {
                        enum_type: Some("user_status".into()),
                        ..field("status", FieldKind::Enum)
                    },
                    Field {
                        nullable: true,
                        ..field("last_seen_at", FieldKind::TimestampAware)
                    },
                    Field {
                        nullable: true,
                        ..field("balance", FieldKind::Decimal)
                    },
                    Field {
                        server_owned: true,
                        ..field("created_at", FieldKind::TimestampAware)
                    },
                ],
                relations: vec![relation("org_id", "organizations")],
            },
            Resource {
                key: "categories".into(),
                fields: vec![
                    id(),
                    field("type", FieldKind::Text),
                    Field {
                        nullable: true,
                        ..field("parent_id", FieldKind::Uuid)
                    },
                    field("position", FieldKind::I32),
                    field("views", FieldKind::I64),
                    field("score", FieldKind::F64),
                    field("published_on", FieldKind::Date),
                    field("opens_at", FieldKind::Time),
                    field("imported_at", FieldKind::TimestampNaive),
                    field("visible", FieldKind::Bool),
                    Field {
                        nullable: true,
                        ..field("attributes", FieldKind::Json)
                    },
                ],
                relations: vec![relation("parent_id", "categories")],
            },
            Resource {
                key: "user_categories".into(),
                fields: vec![
                    field("user_id", FieldKind::Uuid),
                    field("category_id", FieldKind::Uuid),
                ],
                relations: vec![
                    relation("user_id", "users"),
                    relation("category_id", "categories"),
                ],
            },
        ],
    };
    snapshot.canonicalize();
    emit_snapshot(&snapshot)
}

fn weak_truth_snapshot_source() -> String {
    let snapshot = Snapshot {
        source: Source::OpenApi {
            title: "Showcase".into(),
            version: "1.0".into(),
        },
        binding: "showcase".into(),
        enums: Vec::new(),
        resources: vec![Resource {
            key: "users".into(),
            fields: vec![
                id(),
                Field {
                    inferred: vec![Aspect::Relation, Aspect::Unique],
                    ..field("org_id", FieldKind::Uuid)
                },
                Field {
                    nullable: true,
                    inferred: vec![Aspect::Nullable, Aspect::Unique],
                    ..field("nickname", FieldKind::Text)
                },
                Field {
                    inferred: vec![Aspect::Kind, Aspect::Unique],
                    ..field("balance", FieldKind::Decimal)
                },
            ],
            relations: Vec::new(),
        }],
    };
    emit_snapshot(&snapshot)
}

fn showcase_snapshot_source() -> String {
    let snap_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/equivalence/snapshots/showcase_api.snap");
    let raw = fs::read_to_string(&snap_path).unwrap_or_else(|e| panic!("read showcase snap: {e}"));
    // Strip the insta YAML front-matter (`---\n...\n---\n`).
    let mut parts = raw.splitn(3, "---\n");
    let _ = parts.next();
    let _ = parts.next();
    parts
        .next()
        .unwrap_or_else(|| panic!("expected insta front-matter in {}", snap_path.display()))
        .to_owned()
}

fn assert_parses(source: &str) {
    if let Err(error) = syn::parse_file(source) {
        panic!("emitted declaration is not valid Rust: {error}\n---\n{source}");
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-admin-scaffold-test-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("scratch dir: {e}"));
    dir
}

#[test]
fn golden_showcase_resources() {
    let parsed = parse_snapshot(&showcase_snapshot_source()).expect("parse showcase snapshot");
    assert_eq!(parsed.binding, "default");
    assert_eq!(parsed.resources.len(), 3);

    for res in &parsed.resources {
        let out = emit_resource(&parsed, res).expect("emit showcase resource");
        assert_parses(&out);
        insta::assert_snapshot!(format!("showcase_{}", res.module_name), out);
    }
}

#[test]
fn golden_full_fixture_resources() {
    let parsed = parse_snapshot(&full_snapshot_source()).expect("parse full fixture");
    assert_eq!(parsed.resources.len(), 3);

    for res in &parsed.resources {
        let out = emit_resource(&parsed, res).expect("emit full fixture resource");
        assert_parses(&out);
        insta::assert_snapshot!(format!("full_{}", res.module_name), out);
    }
}

#[test]
fn golden_weak_truth_fixture() {
    let parsed = parse_snapshot(&weak_truth_snapshot_source()).expect("parse weak truth");
    assert_eq!(parsed.binding, "showcase");
    assert_eq!(parsed.resources.len(), 1);

    let out = emit_resource(&parsed, &parsed.resources[0]).expect("emit weak truth user");
    assert_parses(&out);
    assert!(out.contains("REVIEW (weak truth)"));
    assert!(out.contains(".provider(\"showcase\")"));
    insta::assert_snapshot!("weak_truth_user", out);
}

#[test]
fn parse_rejects_wrong_or_missing_snapshot_format() {
    let missing = "pub mod user { pub struct User {} pub const FIELDS: &[FieldMeta] = &[]; }";
    let err = parse_snapshot(missing).expect_err("missing format should fail");
    assert!(err.to_string().contains("SNAPSHOT_FORMAT"));

    let wrong = "pub const SNAPSHOT_FORMAT: u32 = 1;\npub mod user {}";
    let err = parse_snapshot(wrong).expect_err("format 1 should fail");
    assert!(err.to_string().contains("unsupported snapshot format 1"));
}

#[test]
fn scaffold_all_refuses_overwrite_without_force_and_writes_nothing() {
    let dir = scratch("refuse-all");
    let snap_path = dir.join("schema.rs");
    let out_dir = dir.join("admin");
    fs::write(&snap_path, showcase_snapshot_source()).expect("write snapshot");
    fs::create_dir_all(&out_dir).expect("create out_dir");

    let owned = out_dir.join("ticket.rs");
    fs::write(&owned, "// Adopter-owned\n").expect("write owned");

    let code = run([
        "gpui-admin",
        "scaffold",
        "--all",
        "--snapshot",
        &snap_path.to_string_lossy(),
        "--out-dir",
        &out_dir.to_string_lossy(),
    ]);
    assert_eq!(code, exit::REFUSED);
    assert_eq!(
        fs::read_to_string(&owned).expect("read owned"),
        "// Adopter-owned\n"
    );
    assert!(!out_dir.join("organization.rs").exists());
    assert!(!out_dir.join("user.rs").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scaffold_force_overwrites_existing_file() {
    let dir = scratch("force");
    let snap_path = dir.join("schema.rs");
    let out_dir = dir.join("admin");
    fs::write(&snap_path, showcase_snapshot_source()).expect("write snapshot");
    fs::create_dir_all(&out_dir).expect("create out_dir");

    let owned = out_dir.join("user.rs");
    fs::write(&owned, "// stale\n").expect("write owned");

    let code = run([
        "gpui-admin",
        "scaffold",
        "User",
        "--force",
        "--snapshot",
        &snap_path.to_string_lossy(),
        "--out-dir",
        &out_dir.to_string_lossy(),
    ]);
    assert_eq!(code, exit::OK);
    let written = fs::read_to_string(&owned).expect("read overwritten");
    assert!(written.contains("pub fn users() -> ResourceDecl<User>"));
    assert_parses(&written);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scaffold_unknown_resource_exits_usage_and_writes_nothing() {
    let dir = scratch("unknown");
    let snap_path = dir.join("schema.rs");
    let out_dir = dir.join("admin");
    fs::write(&snap_path, showcase_snapshot_source()).expect("write snapshot");

    let code = run([
        "gpui-admin",
        "scaffold",
        "NonExistent",
        "--snapshot",
        &snap_path.to_string_lossy(),
        "--out-dir",
        &out_dir.to_string_lossy(),
    ]);
    assert_eq!(code, exit::USAGE);
    assert!(!out_dir.exists());

    let _ = fs::remove_dir_all(&dir);
}
