//! Integration test (GA-Q001): scaffolding the showcase Snapshot emits one
//! declaration file per Resource that compiles against `gpui_admin_core::resource`,
//! materializes every inferred default as explicit code (CAP-103), passes
//! `RegistrationSet` validation, and refuses overwrites without `--force` (exit 4).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-admin-scaffold-compiles-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("scratch dir: {e}"));
    dir
}

fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gpui-admin"))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("running gpui-admin {args:?}: {e}"))
}

#[test]
fn scaffolded_showcase_declarations_compile_and_register() {
    let dir = scratch("showcase");
    let src_dir = dir.join("src");
    let admin_dir = src_dir.join("admin");
    fs::create_dir_all(&src_dir).expect("create src dir");

    let spec = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/equivalence/showcase/openapi.json");
    let schema_path = src_dir.join("schema.rs");

    // 1. Capture the showcase Snapshot via the public CLI.
    let introspect = run_cli(&[
        "introspect",
        "openapi",
        "--spec",
        &spec.to_string_lossy(),
        "--out",
        &schema_path.to_string_lossy(),
    ]);
    assert!(
        introspect.status.success(),
        "introspect failed: {}",
        String::from_utf8_lossy(&introspect.stderr)
    );

    // 2. Scaffold all three showcase Resources.
    let scaffold = run_cli(&[
        "scaffold",
        "--all",
        "--snapshot",
        &schema_path.to_string_lossy(),
        "--out-dir",
        &admin_dir.to_string_lossy(),
    ]);
    assert!(
        scaffold.status.success(),
        "scaffold --all failed: {}",
        String::from_utf8_lossy(&scaffold.stderr)
    );
    assert!(
        scaffold.stdout.is_empty(),
        "scaffold writes human output to stderr, not stdout"
    );

    for file in ["organization.rs", "ticket.rs", "user.rs"] {
        let path = admin_dir.join(file);
        assert!(path.exists(), "expected scaffolded file {}", path.display());
    }

    // 3. Verify overwrite refusal without --force (exit 4, nothing modified).
    let user_path = admin_dir.join("user.rs");
    let original_user = fs::read_to_string(&user_path).expect("read user.rs");
    let refused = run_cli(&[
        "scaffold",
        "--all",
        "--snapshot",
        &schema_path.to_string_lossy(),
        "--out-dir",
        &admin_dir.to_string_lossy(),
    ]);
    assert_eq!(
        refused.status.code(),
        Some(4),
        "expected exit 4 on overwrite refusal; stderr: {}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(
        fs::read_to_string(&user_path).expect("re-read user.rs"),
        original_user
    );

    // 4. Build a minimal harness crate that includes the emitted files and
    //    compiles + runs them against `gpui_admin_core::resource`.
    let root = workspace_root();
    let core_path = root.join("crates/gpui-admin-core");
    let cargo_toml = format!(
        r#"[package]
name = "scaffold-compile-check"
version = "0.0.1"
edition = "2024"

[dependencies]
gpui-admin-core = {{ path = "{}" }}
serde = {{ version = "1.0.228", features = ["derive"] }}
uuid = {{ version = "1.23.4", features = ["serde"] }}
time = {{ version = "0.3.55", features = ["serde"] }}
"#,
        core_path.display()
    );
    fs::write(dir.join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");
    fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock")).expect("copy Cargo.lock");

    fs::write(
        admin_dir.join("mod.rs"),
        "pub mod organization;\npub mod ticket;\npub mod user;\n",
    )
    .expect("write admin/mod.rs");

    fs::write(src_dir.join("lib.rs"), HARNESS_LIB).expect("write src/lib.rs");

    let target_dir = root.join("target");
    let output = Command::new(env!("CARGO"))
        .args(["test", "--offline", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir)
        .output()
        .unwrap_or_else(|e| panic!("running cargo test on scaffolded harness: {e}"));

    assert!(
        output.status.success(),
        "scaffolded showcase files failed to compile or pass registration tests:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}

const HARNESS_LIB: &str = r#"
#![allow(dead_code)]

pub mod admin;
pub mod schema;

use gpui_admin_core::provider::{FieldIdent, Resource};
use uuid::Uuid;

use crate::schema::organization::{Organization, OrganizationField};
use crate::schema::ticket::{Ticket, TicketField};
use crate::schema::user::{User, UserField};

impl FieldIdent for OrganizationField {
    const COUNT: usize = 4;
    fn index(self) -> usize {
        self as usize
    }
    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Name => "name",
            Self::Plan => "plan",
            Self::CreatedAt => "created_at",
        }
    }
}

impl Resource for Organization {
    const KEY: &'static str = "organizations";
    type Record = Self;
    type Id = Uuid;
    type Field = OrganizationField;
    type CreatePayload = Self;
}

impl FieldIdent for TicketField {
    const COUNT: usize = 9;
    fn index(self) -> usize {
        self as usize
    }
    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::OrgId => "org_id",
            Self::AssigneeId => "assignee_id",
            Self::Title => "title",
            Self::Body => "body",
            Self::Priority => "priority",
            Self::Open => "open",
            Self::CreatedAt => "created_at",
            Self::UpdatedAt => "updated_at",
        }
    }
}

impl Resource for Ticket {
    const KEY: &'static str = "tickets";
    type Record = Self;
    type Id = Uuid;
    type Field = TicketField;
    type CreatePayload = Self;
}

impl FieldIdent for UserField {
    const COUNT: usize = 7;
    fn index(self) -> usize {
        self as usize
    }
    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::OrgId => "org_id",
            Self::Name => "name",
            Self::Email => "email",
            Self::Status => "status",
            Self::LastSeenAt => "last_seen_at",
            Self::CreatedAt => "created_at",
        }
    }
}

impl Resource for User {
    const KEY: &'static str = "users";
    type Record = Self;
    type Id = Uuid;
    type Field = UserField;
    type CreatePayload = Self;
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_admin_core::resource::{RegistrationSet, ResourceLabel, Widget};

    use crate::admin;
    use crate::schema::ticket::TicketField;
    use crate::schema::user::UserField;

    #[test]
    fn showcase_declarations_materialize_defaults_and_pass_registration() {
        let orgs = admin::organization::organizations();
        let tickets = admin::ticket::tickets();
        let users = admin::user::users();

        assert_eq!(
            users.label(),
            Some(ResourceLabel {
                singular: "User",
                plural: "Users",
            })
        );
        assert_eq!(users.provider(), Some("default"));
        assert_eq!(users.undo_window(), Some(Duration::from_secs(5)));
        assert_eq!(
            users.field(UserField::Email).and_then(|f| f.widget()),
            Some(Widget::Email)
        );
        assert_eq!(
            users.field(UserField::Status).and_then(|f| f.widget()),
            Some(Widget::EnumSelect)
        );
        assert_eq!(
            users.field(UserField::OrgId).and_then(|f| f.widget()),
            Some(Widget::RelationSelect)
        );
        assert_eq!(
            users.field(UserField::LastSeenAt).and_then(|f| f.required()),
            Some(false)
        );
        assert_eq!(
            tickets.field(TicketField::Open).and_then(|f| f.widget()),
            Some(Widget::Switch)
        );
        assert_eq!(
            tickets.field(TicketField::Body).and_then(|f| f.widget()),
            Some(Widget::TextArea)
        );

        let report = RegistrationSet::new()
            .register(&orgs)
            .register(&tickets)
            .register(&users)
            .assert_valid();

        assert_eq!(report.resources().len(), 3);
        assert_eq!(report.relations().len(), 3);
        assert_eq!(report.unverified_relations().count(), 0);
    }
}
"#;
