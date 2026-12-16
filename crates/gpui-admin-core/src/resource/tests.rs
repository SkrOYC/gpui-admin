//! Unit tests for the typed builder authoring surface (GA-R001).

use std::time::Duration;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::present::DisplayZone;
use crate::provider::{FieldIdent, FieldSet, FilterValue, Resource, SortDir};

use super::{
    CustomWidgetFactory, DEFAULT_PROVIDER_BINDING, FieldRule, FieldValue, FormItem,
    NonScalarFilterValue, Projection, RegistrationError, RegistrationSet, RelationDecl,
    RelationKind, RelationVerification, ResourceDecl, ResourceLabel, UNVERIFIED_MARKER,
    UndoWindowPolicy, ViewKind, Widget, resource,
};

// ---------------------------------------------------------------------------
// Tracer Snapshot exemplar resources (matching schema-snapshot.md)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum UserStatus {
    Active,
    Suspended,
    Invited,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UserRecord {
    id: Uuid,
    org_id: Uuid,
    name: String,
    email: String,
    status: UserStatus,
    last_seen_at: Option<time::OffsetDateTime>,
    balance: Option<Decimal>,
    created_at: time::OffsetDateTime,
}

#[derive(Clone, Debug, Serialize)]
struct UserCreatePayload {
    org_id: Uuid,
    name: String,
    email: String,
    status: UserStatus,
    last_seen_at: Option<time::OffsetDateTime>,
    balance: Option<Decimal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum UserField {
    Id,
    OrgId,
    Name,
    Email,
    Status,
    LastSeenAt,
    Balance,
    CreatedAt,
}

impl FieldIdent for UserField {
    const COUNT: usize = 8;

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
            Self::Balance => "balance",
            Self::CreatedAt => "created_at",
        }
    }
}

struct User;

impl Resource for User {
    const KEY: &'static str = "users";
    type Record = UserRecord;
    type Id = Uuid;
    type Field = UserField;
    type CreatePayload = UserCreatePayload;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OrganizationRecord {
    id: Uuid,
    name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum OrganizationField {
    Id,
    Name,
}

impl FieldIdent for OrganizationField {
    const COUNT: usize = 2;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Name => "name",
        }
    }
}

struct Organization;

impl Resource for Organization {
    const KEY: &'static str = "organizations";
    type Record = OrganizationRecord;
    type Id = Uuid;
    type Field = OrganizationField;
    type CreatePayload = OrganizationRecord;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RoleRecord {
    id: Uuid,
    slug: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RoleField {
    Id,
    Slug,
}

impl FieldIdent for RoleField {
    const COUNT: usize = 2;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Slug => "slug",
        }
    }
}

struct Role;

impl Resource for Role {
    const KEY: &'static str = "roles";
    type Record = RoleRecord;
    type Id = Uuid;
    type Field = RoleField;
    type CreatePayload = RoleRecord;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UserRoleRecord {
    user_id: Uuid,
    role_id: Uuid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum UserRoleField {
    UserId,
    RoleId,
}

impl FieldIdent for UserRoleField {
    const COUNT: usize = 2;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::UserId => "user_id",
            Self::RoleId => "role_id",
        }
    }
}

struct UserRole;

impl Resource for UserRole {
    const KEY: &'static str = "user_roles";
    type Record = UserRoleRecord;
    type Id = (Uuid, Uuid);
    type Field = UserRoleField;
    type CreatePayload = UserRoleRecord;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BillingAccountRecord {
    id: Uuid,
    owner_user_id: Uuid,
    plan: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BillingAccountField {
    Id,
    OwnerUserId,
    Plan,
}

impl FieldIdent for BillingAccountField {
    const COUNT: usize = 3;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::OwnerUserId => "owner_user_id",
            Self::Plan => "plan",
        }
    }
}

struct BillingAccount;

impl Resource for BillingAccount {
    const KEY: &'static str = "billing_accounts";
    type Record = BillingAccountRecord;
    type Id = Uuid;
    type Field = BillingAccountField;
    type CreatePayload = BillingAccountRecord;
}

fn validate_email(value: &FieldValue) -> Result<(), String> {
    match value {
        FieldValue::Text(s) if s.contains('@') => Ok(()),
        _ => Err("must be a valid email address".to_owned()),
    }
}

fn tracer_user_decl() -> ResourceDecl<User> {
    resource::<User>()
        .label("User", "Users")
        .undo_window(Duration::from_secs(5))
        .field(UserField::Name, |f| {
            f.label("Full Name")
                .widget(Widget::Text)
                .required(true)
                .filterable()
                .sortable()
                .rule(FieldRule::MaxLength(120))
                .quick_edit()
        })
        .field(UserField::Email, |f| {
            f.label("Email")
                .widget(Widget::Email)
                .required(true)
                .filterable()
                .sortable()
                .rule(FieldRule::Pattern(r"^[^@\s]+@[^@\s]+\.[^@\s]+$"))
                .validate(validate_email)
        })
        .field(UserField::Status, |f| {
            f.widget(Widget::EnumSelect)
                .required(true)
                .filterable()
                .sortable()
                .quick_edit()
        })
        .field(UserField::Balance, |f| {
            f.widget(Widget::DecimalNumber)
                .required(false)
                .rule(FieldRule::Min(FieldValue::Decimal(Decimal::ZERO)))
                .rule(FieldRule::Max(FieldValue::Decimal(Decimal::new(
                    100_000, 0,
                ))))
                .quick_edit()
        })
        .field(UserField::LastSeenAt, |f| {
            f.widget(Widget::DateTime).required(false).sortable()
        })
        .belongs_to::<Organization>(UserField::OrgId)
        .many_to_many::<UserRole, Role>(UserRoleField::UserId, UserRoleField::RoleId)
        .list(|l| {
            l.projection([
                UserField::Name,
                UserField::Email,
                UserField::Status,
                UserField::Balance,
            ])
            .default_sort(UserField::Name, SortDir::Asc)
            .page_hint(50)
        })
        .show([
            UserField::Id,
            UserField::OrgId,
            UserField::Name,
            UserField::Email,
            UserField::Status,
            UserField::Balance,
            UserField::LastSeenAt,
            UserField::CreatedAt,
        ])
        .create(|f| {
            f.section("Identity", |s| {
                s.columns(2, |c| c.projection([UserField::Name, UserField::Email]))
                    .projection([UserField::OrgId])
            })
            .section("Account", |s| {
                s.projection([UserField::Status, UserField::Balance])
            })
        })
        .edit(|f| {
            f.section("Identity", |s| {
                s.columns(2, |c| c.projection([UserField::Name, UserField::Email]))
            })
            .section("Account", |s| {
                s.projection([UserField::Status, UserField::Balance, UserField::LastSeenAt])
            })
        })
        .build()
}

fn tracer_org_decl() -> ResourceDecl<Organization> {
    resource::<Organization>()
        .label("Organization", "Organizations")
        .field(OrganizationField::Name, |f| {
            f.widget(Widget::Text)
                .required(true)
                .sortable()
                .quick_edit()
        })
        .has_many::<User>(UserField::OrgId)
        .list(|l| l.projection([OrganizationField::Name]))
        .show([OrganizationField::Id, OrganizationField::Name])
        .build()
}

fn tracer_role_decl() -> ResourceDecl<Role> {
    resource::<Role>()
        .label("Role", "Roles")
        .field(RoleField::Slug, |f| {
            f.widget(Widget::Text).required(true).filterable()
        })
        .show([RoleField::Id, RoleField::Slug])
        .build()
}

fn tracer_user_role_decl() -> ResourceDecl<UserRole> {
    resource::<UserRole>()
        .belongs_to::<User>(UserRoleField::UserId)
        .belongs_to::<Role>(UserRoleField::RoleId)
        .build()
}

// ---------------------------------------------------------------------------
// Acceptance Scenario 1: Tracer resource declared through the builder
// ---------------------------------------------------------------------------

#[test]
fn tracer_declaration_matches_expected_field_config_and_rules() {
    let decl = tracer_user_decl();
    assert!(decl.validate().is_ok());

    assert_eq!(decl.key(), "users");
    assert_eq!(
        decl.label(),
        Some(ResourceLabel {
            singular: "User",
            plural: "Users",
        })
    );
    assert_eq!(decl.provider(), None);
    assert_eq!(decl.provider_or_default(), DEFAULT_PROVIDER_BINDING);
    assert_eq!(decl.undo_window(), Some(Duration::from_secs(5)));

    assert_eq!(decl.fields().len(), 5);
    let name = decl.field(UserField::Name).expect("Name configured");
    assert_eq!(name.label(), Some("Full Name"));
    assert_eq!(name.widget(), Some(Widget::Text));
    assert_eq!(name.required(), Some(true));
    assert!(name.is_filterable());
    assert!(name.is_sortable());
    assert!(name.is_quick_edit());
    assert_eq!(name.rules(), &[FieldRule::MaxLength(120)]);

    let email = decl.field(UserField::Email).expect("Email configured");
    assert_eq!(email.widget(), Some(Widget::Email));
    assert!(!email.is_quick_edit());
    assert_eq!(
        email.rules(),
        &[FieldRule::Pattern(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")]
    );
    assert_eq!(email.validators().len(), 1);
    assert!(
        email
            .run_validators(&FieldValue::from("ada@example.com"))
            .is_ok()
    );
    assert_eq!(
        email.run_validators(&FieldValue::from("not-an-email")),
        Err(vec!["must be a valid email address".to_owned()])
    );

    let balance = decl.field(UserField::Balance).expect("Balance configured");
    assert_eq!(balance.widget(), Some(Widget::DecimalNumber));
    assert_eq!(balance.required(), Some(false));
    assert!(balance.is_quick_edit());
    assert_eq!(
        balance.rules(),
        &[
            FieldRule::Min(FieldValue::Decimal(Decimal::ZERO)),
            FieldRule::Max(FieldValue::Decimal(Decimal::new(100_000, 0))),
        ]
    );

    let expected_filterable: FieldSet<UserField> =
        [UserField::Name, UserField::Email, UserField::Status]
            .into_iter()
            .collect();
    assert_eq!(decl.filterable_fields(), expected_filterable);

    let expected_sortable: FieldSet<UserField> = [
        UserField::Name,
        UserField::Email,
        UserField::Status,
        UserField::LastSeenAt,
    ]
    .into_iter()
    .collect();
    assert_eq!(decl.sortable_fields(), expected_sortable);
}

#[test]
fn tracer_declaration_matches_expected_views_layout_and_relations() {
    let decl = tracer_user_decl();

    let list = decl.list().expect("list declared");
    assert_eq!(
        list.projection().expect("list projection").fields(),
        &[
            UserField::Name,
            UserField::Email,
            UserField::Status,
            UserField::Balance,
        ]
    );
    assert_eq!(list.default_sort(), Some((UserField::Name, SortDir::Asc)));
    assert_eq!(list.page_hint(), Some(50));
    assert_eq!(decl.show().expect("show projection").len(), 8);

    let create = decl.create().expect("create form");
    assert_eq!(
        create.items(),
        &[
            FormItem::Section {
                title: "Identity",
                items: vec![
                    FormItem::Columns {
                        count: 2,
                        items: vec![FormItem::Projection(Projection::from([
                            UserField::Name,
                            UserField::Email,
                        ]))],
                    },
                    FormItem::Projection(Projection::from([UserField::OrgId])),
                ],
            },
            FormItem::Section {
                title: "Account",
                items: vec![FormItem::Projection(Projection::from([
                    UserField::Status,
                    UserField::Balance,
                ]))],
            },
        ]
    );
    assert_eq!(
        create.flattened_fields(),
        vec![
            UserField::Name,
            UserField::Email,
            UserField::OrgId,
            UserField::Status,
            UserField::Balance,
        ]
    );

    let edit = decl.edit().expect("edit form");
    assert_eq!(
        edit.flattened_fields(),
        vec![
            UserField::Name,
            UserField::Email,
            UserField::Status,
            UserField::Balance,
            UserField::LastSeenAt,
        ]
    );

    assert_eq!(decl.relations().len(), 2);
    match &decl.relations()[0] {
        RelationDecl::BelongsTo {
            via, target_key, ..
        } => {
            assert_eq!(*via, UserField::OrgId);
            assert_eq!(*target_key, "organizations");
        }
        other => panic!("expected BelongsTo, got {other:?}"),
    }
    match &decl.relations()[1] {
        RelationDecl::ManyToMany {
            junction_key,
            target_key,
            via_self,
            via_target,
            ..
        } => {
            assert_eq!(*junction_key, "user_roles");
            assert_eq!(*target_key, "roles");
            assert!(via_self.matches(UserRoleField::UserId));
            assert!(via_target.matches(UserRoleField::RoleId));
        }
        other => panic!("expected ManyToMany, got {other:?}"),
    }

    let report = RegistrationSet::new()
        .register(&decl)
        .register(&tracer_org_decl())
        .register(&tracer_role_decl())
        .register(&tracer_user_role_decl())
        .assert_valid();

    assert_eq!(report.resources().len(), 4);
    assert_eq!(report.relations().len(), 5);
    assert_eq!(report.unverified_relations().count(), 0);
}

#[test]
fn undo_window_policy_distinguishes_unset_inherited_and_explicit_durations() {
    let unset = resource::<User>().build();
    assert_eq!(unset.undo_window(), None);
    assert_eq!(unset.undo_window_policy(), UndoWindowPolicy::Unset);
    assert!(!unset.inherits_undo_window());

    let inherited = resource::<User>().inherit_undo_window().build();
    assert_eq!(inherited.undo_window(), None);
    assert_eq!(inherited.undo_window_policy(), UndoWindowPolicy::Inherit);
    assert!(inherited.inherits_undo_window());
    assert!(
        inherited
            .undo_window_policy()
            .inherits_application_default()
    );

    let duration = Duration::from_secs(7);
    let explicit = resource::<User>().undo_window(duration).build();
    assert_eq!(explicit.undo_window(), Some(duration));
    assert_eq!(
        explicit.undo_window_policy(),
        UndoWindowPolicy::Explicit(duration)
    );
    assert_eq!(
        explicit.undo_window_policy().explicit_duration(),
        Some(duration)
    );
    assert!(!explicit.inherits_undo_window());
}

#[test]
fn undo_window_and_inherit_undo_window_override_each_other_by_call_order() {
    let explicit_duration = Duration::from_secs(9);

    let inherit_then_explicit = resource::<User>()
        .inherit_undo_window()
        .undo_window(explicit_duration)
        .build();
    assert_eq!(inherit_then_explicit.undo_window(), Some(explicit_duration));
    assert_eq!(
        inherit_then_explicit.undo_window_policy(),
        UndoWindowPolicy::Explicit(explicit_duration)
    );
    assert!(!inherit_then_explicit.inherits_undo_window());

    let explicit_then_inherit = resource::<User>()
        .undo_window(explicit_duration)
        .inherit_undo_window()
        .build();
    assert_eq!(explicit_then_inherit.undo_window(), None);
    assert_eq!(
        explicit_then_inherit.undo_window_policy(),
        UndoWindowPolicy::Inherit
    );
    assert!(explicit_then_inherit.inherits_undo_window());
}

#[test]
fn no_draft_marks_only_excluded_fields_and_erasure_preserves_them() {
    let decl = resource::<User>()
        .field(UserField::Name, |f| f.widget(Widget::Text))
        .field(UserField::Email, |f| f.widget(Widget::Email).no_draft())
        .field(UserField::Balance, |f| f.widget(Widget::Password))
        .build();

    let name = decl.field(UserField::Name).expect("Name configured");
    assert!(!name.is_no_draft());
    assert!(!name.is_excluded_from_drafts());
    assert!(name.is_draftable());

    let email = decl.field(UserField::Email).expect("Email configured");
    assert!(email.is_no_draft());
    assert!(email.is_excluded_from_drafts());
    assert!(!email.is_draftable());

    let balance = decl.field(UserField::Balance).expect("Balance configured");
    assert!(!balance.is_no_draft());
    assert!(balance.is_excluded_from_drafts());
    assert!(!balance.is_draftable());

    let expected_excluded: FieldSet<UserField> =
        [UserField::Email, UserField::Balance].into_iter().collect();
    assert_eq!(decl.draft_excluded_fields(), expected_excluded);

    let erased = decl.erase();
    assert!(erased.excludes_field_from_drafts(UserField::Email));
    assert!(erased.excludes_field_from_drafts(UserField::Balance));
    assert!(!erased.excludes_field_from_drafts(UserField::Name));
    assert_eq!(erased.draft_excluded_fields().len(), 2);
    assert!(
        erased
            .draft_excluded_fields()
            .iter()
            .any(|field| field.matches(UserField::Email))
    );
    assert!(
        erased
            .draft_excluded_fields()
            .iter()
            .any(|field| field.matches(UserField::Balance))
    );
}

#[test]
fn projection_zone_defaults_to_machine_and_does_not_change_fetch_identity() {
    let base = Projection::<User>::from([UserField::Name, UserField::LastSeenAt]);
    assert_eq!(base.zone(), DisplayZone::Machine);

    let zoned = base.clone().in_zone(DisplayZone::Named("Europe/Berlin"));
    assert_eq!(zoned.zone(), DisplayZone::Named("Europe/Berlin"));
    assert_eq!(zoned.fields(), base.fields());
    assert_eq!(zoned.field_set(), base.field_set());
    assert_ne!(zoned, base);
    assert_eq!(zoned.clone(), zoned);
}

#[test]
fn erased_declaration_collects_distinct_projection_zones_from_every_view() {
    let decl = resource::<User>()
        .list(|l| {
            l.projection(
                Projection::from([UserField::Name, UserField::LastSeenAt])
                    .in_zone(DisplayZone::Named("Europe/Berlin")),
            )
        })
        .show(
            Projection::from([UserField::Name, UserField::CreatedAt])
                .in_zone(DisplayZone::Named("America/New_York")),
        )
        .create(|f| {
            f.section("Identity", |s| {
                s.projection(
                    Projection::from([UserField::Name])
                        .in_zone(DisplayZone::Named("Europe/Berlin")),
                )
            })
        })
        .edit(|f| {
            f.columns(2, |c| {
                c.projection(
                    Projection::from([UserField::CreatedAt])
                        .in_zone(DisplayZone::Named("Pacific/Chatham")),
                )
            })
        })
        .build();

    let erased = decl.erase();
    assert_eq!(
        erased.display_zones(),
        &[
            DisplayZone::Named("America/New_York"),
            DisplayZone::Named("Europe/Berlin"),
            DisplayZone::Named("Pacific/Chatham"),
        ]
    );
}

#[test]
fn plain_array_projections_keep_machine_zone_in_list_show_and_forms() {
    let decl = resource::<User>()
        .list(|l| l.projection([UserField::Name]))
        .show([UserField::Name])
        .create(|f| f.projection([UserField::Name]))
        .edit(|f| f.projection([UserField::Name]))
        .build();

    assert_eq!(
        decl.list()
            .and_then(|list| list.projection())
            .map(Projection::zone),
        Some(DisplayZone::Machine)
    );
    assert_eq!(
        decl.show().map(Projection::zone),
        Some(DisplayZone::Machine)
    );
    assert_eq!(decl.erase().display_zones(), &[DisplayZone::Machine]);
}

// ---------------------------------------------------------------------------
// Acceptance Scenario 2: Cross-provider relation accepted with UNVERIFIED
// ---------------------------------------------------------------------------

#[test]
fn cross_provider_relation_is_accepted_structurally_and_marked_unverified() {
    let users = resource::<User>()
        .provider("primary_pg")
        .has_many::<BillingAccount>(BillingAccountField::OwnerUserId)
        .build();

    let billing = resource::<BillingAccount>()
        .provider("billing_api")
        .belongs_to::<User>(BillingAccountField::OwnerUserId)
        .show([
            BillingAccountField::Id,
            BillingAccountField::OwnerUserId,
            BillingAccountField::Plan,
        ])
        .build();

    let report = RegistrationSet::new()
        .register(&users)
        .register(&billing)
        .assert_valid();

    assert_eq!(report.resources().len(), 2);
    assert_eq!(report.relations().len(), 2);

    let unverified: Vec<_> = report.unverified_relations().collect();
    assert_eq!(unverified.len(), 2);

    for rel in &unverified {
        assert!(rel.is_unverified());
        assert_eq!(rel.marker(), Some(UNVERIFIED_MARKER));
        assert!(matches!(
            rel.verification,
            RelationVerification::Unverified { .. }
        ));
        let rendered = rel.to_string();
        assert!(
            rendered.contains(UNVERIFIED_MARKER),
            "expected UNVERIFIED marker in `{rendered}`"
        );
    }

    let report_text = report.to_string();
    assert!(report_text.contains(UNVERIFIED_MARKER));
}

#[test]
fn cross_provider_many_to_many_is_accepted_and_marked_unverified() {
    let users = resource::<User>()
        .provider("primary_pg")
        .many_to_many::<UserRole, Role>(UserRoleField::UserId, UserRoleField::RoleId)
        .build();
    let roles = resource::<Role>().provider("auth_service").build();
    let user_roles = resource::<UserRole>()
        .provider("primary_pg")
        .belongs_to::<User>(UserRoleField::UserId)
        .belongs_to::<Role>(UserRoleField::RoleId)
        .build();

    let report = RegistrationSet::new()
        .register(&users)
        .register(&roles)
        .register(&user_roles)
        .assert_valid();

    let m2m = report
        .relations()
        .iter()
        .find(|r| r.kind == RelationKind::ManyToMany)
        .expect("many_to_many relation recorded");
    assert!(m2m.is_unverified());
    assert_eq!(m2m.marker(), Some(UNVERIFIED_MARKER));
    assert_eq!(m2m.junction_key, Some("user_roles"));
}

// ---------------------------------------------------------------------------
// Acceptance Scenario 3: Startup assertions reject duplicates & rich quick_edit
// ---------------------------------------------------------------------------

#[test]
fn duplicate_projection_in_list_show_create_and_edit_is_rejected_naming_offense() {
    let dup_list = resource::<User>()
        .list(|l| l.projection([UserField::Name, UserField::Email, UserField::Name]))
        .build();
    let errs = RegistrationSet::new()
        .register(&dup_list)
        .validate()
        .expect_err("duplicate list projection must fail");
    assert_eq!(
        errs,
        vec![RegistrationError::DuplicateProjectionEntry {
            resource: "users",
            view: ViewKind::List,
            field: "name",
        }]
    );
    let msg = errs[0].to_string();
    assert!(msg.contains("users") && msg.contains("list") && msg.contains("name"));

    let dup_show = resource::<User>()
        .show([UserField::Email, UserField::Email])
        .build();
    let errs = dup_show.validate().expect_err("duplicate show must fail");
    assert_eq!(
        errs,
        vec![RegistrationError::DuplicateProjectionEntry {
            resource: "users",
            view: ViewKind::Show,
            field: "email",
        }]
    );

    // Duplicate across nested sections/columns in create & edit forms
    let dup_form = resource::<User>()
        .create(|f| {
            f.section("A", |s| s.projection([UserField::Status]))
                .section("B", |s| {
                    s.columns(2, |c| c.projection([UserField::Name, UserField::Status]))
                })
        })
        .edit(|f| f.projection([UserField::Balance, UserField::Balance]))
        .build();
    let errs = dup_form
        .validate()
        .expect_err("duplicate form fields must fail");
    assert_eq!(
        errs,
        vec![
            RegistrationError::DuplicateProjectionEntry {
                resource: "users",
                view: ViewKind::Create,
                field: "status",
            },
            RegistrationError::DuplicateProjectionEntry {
                resource: "users",
                view: ViewKind::Edit,
                field: "balance",
            },
        ]
    );
}

#[test]
#[should_panic(
    expected = "duplicate projection entry in resource `users` list view: field `email`"
)]
fn startup_assertion_panics_naming_duplicate_projection() {
    let decl = resource::<User>()
        .list(|l| l.projection([UserField::Email, UserField::Email]))
        .build();
    let _ = RegistrationSet::new().register(&decl).assert_valid();
}

#[test]
fn quick_edit_allowed_on_five_simple_widgets_and_rejected_on_all_others() {
    let allowed = [
        Widget::Switch,
        Widget::EnumSelect,
        Widget::Number,
        Widget::DecimalNumber,
        Widget::Text,
    ];
    for widget in allowed {
        assert!(widget.supports_quick_edit());
        let decl = resource::<User>()
            .field(UserField::Name, |f| f.widget(widget).quick_edit())
            .build();
        assert!(decl.validate().is_ok(), "{widget} should allow quick_edit");
    }

    let disallowed = [
        Widget::TextArea,
        Widget::Date,
        Widget::DateTime,
        Widget::Time,
        Widget::Password,
        Widget::Email,
        Widget::Url,
        Widget::RelationSelect,
        Widget::RichText,
        Widget::Markdown,
        Widget::FileUpload,
        Widget::ImageUpload,
    ];
    for widget in disallowed {
        assert!(!widget.supports_quick_edit());
        let decl = resource::<User>()
            .field(UserField::Name, |f| f.widget(widget).quick_edit())
            .build();
        let errs = RegistrationSet::new()
            .register(&decl)
            .validate()
            .expect_err("rich widget quick_edit must fail");
        assert_eq!(
            errs,
            vec![RegistrationError::QuickEditOnRichWidget {
                resource: "users",
                field: "name",
                widget,
            }]
        );
        let msg = errs[0].to_string();
        assert!(msg.contains("users") && msg.contains("name") && msg.contains(&widget.to_string()));
    }
}

#[test]
#[should_panic(expected = "invalid quick_edit on resource `users` field `name`: widget `RichText`")]
fn startup_assertion_panics_naming_quick_edit_on_rich_widget() {
    let decl = resource::<User>()
        .field(UserField::Name, |f| f.widget(Widget::RichText).quick_edit())
        .build();
    let _ = RegistrationSet::new().register(&decl).assert_valid();
}

#[test]
fn quick_edit_on_custom_widget_is_rejected() {
    let decl = resource::<User>()
        .field(UserField::Name, |f| {
            f.custom_widget(CustomWidgetFactory::new("color_picker"))
                .quick_edit()
        })
        .build();
    let errs = decl
        .validate()
        .expect_err("custom widget quick_edit must fail");
    assert_eq!(
        errs,
        vec![RegistrationError::QuickEditOnCustomWidget {
            resource: "users",
            field: "name",
            custom_widget_id: "color_picker",
        }]
    );
}

// ---------------------------------------------------------------------------
// Additional registration & type invariants
// ---------------------------------------------------------------------------

#[test]
fn registration_rejects_missing_relation_targets_and_swapped_junction_fields() {
    let missing_target = resource::<User>()
        .belongs_to::<Organization>(UserField::OrgId)
        .build();
    let errs = RegistrationSet::new()
        .register(&missing_target)
        .validate()
        .expect_err("missing target must fail");
    assert_eq!(
        errs,
        vec![RegistrationError::MissingRelationTarget {
            resource: "users",
            relation: RelationKind::BelongsTo,
            target: "organizations",
        }]
    );

    // Swapped via_self / via_target on many_to_many
    let swapped = resource::<User>()
        .many_to_many::<UserRole, Role>(UserRoleField::RoleId, UserRoleField::UserId)
        .build();
    let errs = RegistrationSet::new()
        .register(&swapped)
        .register(&tracer_role_decl())
        .register(&tracer_user_role_decl())
        .validate()
        .expect_err("swapped junction fields must fail");
    assert_eq!(
        errs,
        vec![
            RegistrationError::WrongJunctionTarget {
                resource: "users",
                junction: "user_roles",
                target: "roles",
                role: "via_self",
                field: "role_id",
                expected_target: "users",
                actual_target: "roles",
            },
            RegistrationError::WrongJunctionTarget {
                resource: "users",
                junction: "user_roles",
                target: "roles",
                role: "via_target",
                field: "user_id",
                expected_target: "roles",
                actual_target: "users",
            },
        ]
    );

    // Duplicate junction field (same field passed for both via_self and via_target)
    let dup_junction = resource::<User>()
        .many_to_many::<UserRole, Role>(UserRoleField::UserId, UserRoleField::UserId)
        .build();
    let errs = dup_junction
        .validate()
        .expect_err("identical via_self/via_target must fail");
    assert_eq!(
        errs,
        vec![RegistrationError::DuplicateJunctionFields {
            resource: "users",
            junction: "user_roles",
            target: "roles",
            field: "user_id",
        }]
    );
}

#[test]
fn zero_columns_and_duplicate_resource_keys_are_rejected() {
    let zero_cols = resource::<User>()
        .create(|f| f.columns(0, |c| c.projection([UserField::Name])))
        .build();
    assert_eq!(
        zero_cols.validate(),
        Err(vec![RegistrationError::ZeroColumns {
            resource: "users",
            view: ViewKind::Create,
        }])
    );

    let first = resource::<User>().build();
    let second = resource::<User>().build();
    let errs = RegistrationSet::new()
        .register(&first)
        .register(&second)
        .validate()
        .expect_err("duplicate resource key must fail");
    assert_eq!(
        errs,
        vec![RegistrationError::DuplicateResource { resource: "users" }]
    );
}

#[test]
fn declarations_are_plain_send_sync_cloneable_values() {
    fn assert_send_sync_clone<T: Send + Sync + Clone>() {}

    assert_send_sync_clone::<ResourceDecl<User>>();
    assert_send_sync_clone::<Projection<User>>();
    assert_send_sync_clone::<RelationDecl<User>>();
    assert_send_sync_clone::<CustomWidgetFactory<User>>();

    let decl = tracer_user_decl();
    let cloned = decl.clone();
    assert_eq!(decl.key(), cloned.key());
    assert_eq!(decl.fields().len(), cloned.fields().len());
    assert_eq!(decl.relations(), cloned.relations());
    assert_eq!(decl.list(), cloned.list());
    assert_eq!(decl.show(), cloned.show());
    assert_eq!(decl.create(), cloned.create());
    assert_eq!(decl.edit(), cloned.edit());
}

#[test]
fn field_value_round_trips_scalar_filter_values_and_rejects_list() {
    let scalars = [
        FieldValue::Null,
        FieldValue::from(true),
        FieldValue::from(42_i32),
        FieldValue::from(99_i64),
        FieldValue::from(1.5_f64),
        FieldValue::from(Decimal::new(1999, 2)),
        FieldValue::from("hello"),
        FieldValue::from(Uuid::nil()),
        FieldValue::from(time::OffsetDateTime::UNIX_EPOCH),
    ];

    for scalar in scalars {
        let filter: FilterValue = scalar.clone().into();
        let back = FieldValue::try_from(filter).expect("scalar round-trip");
        assert_eq!(back, scalar);
    }

    assert_eq!(
        FieldValue::try_from(FilterValue::List(vec![FilterValue::I32(1)])),
        Err(NonScalarFilterValue)
    );
}
