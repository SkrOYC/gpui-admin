//! Declaration validation, cross-binding relation verification, and startup
//! registration assertions (ADR-002, CAP-310, CAP-402, CAP-404, CAP-405).

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use crate::present::DisplayZone;
use crate::provider::{FieldIdent, Resource};

use super::builder::ResourceDecl;
use super::relation::{ErasedField, RelationDecl, RelationKind};
use super::value::Widget;
use super::view::{FormDecl, FormItem};

/// Visible marker attached to cross-provider relations that are structurally
/// verified only and never Snapshot-verified (CAP-405).
pub const UNVERIFIED_MARKER: &str = "UNVERIFIED";

/// View kind where a projection or layout violation occurred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewKind {
    /// List table view.
    List,
    /// Show detail view.
    Show,
    /// Create form view.
    Create,
    /// Edit form view.
    Edit,
}

impl fmt::Display for ViewKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::List => f.write_str("list"),
            Self::Show => f.write_str("show"),
            Self::Create => f.write_str("create"),
            Self::Edit => f.write_str("edit"),
        }
    }
}

/// Validation offense found inside a single [`ResourceDecl<R>`] or across a
/// [`RegistrationSet`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegistrationError {
    /// Two declarations claimed the same Resource key.
    #[error("duplicate resource registration for key `{resource}`")]
    DuplicateResource {
        /// The duplicated Resource key.
        resource: &'static str,
    },

    /// A View projection lists the same Field more than once (ADR-002).
    #[error(
        "duplicate projection entry in resource `{resource}` {view} view: field `{field}` appears more than once"
    )]
    DuplicateProjectionEntry {
        /// Declaring Resource key.
        resource: &'static str,
        /// View containing the duplicate.
        view: ViewKind,
        /// Snapshot-canonical name of the duplicated Field.
        field: &'static str,
    },

    /// `quick_edit()` was declared on a non-simple/rich [`Widget`] (CAP-310).
    #[error(
        "invalid quick_edit on resource `{resource}` field `{field}`: widget `{widget}` does not support quick_edit (allowed: Switch, EnumSelect, Number, DecimalNumber, Text)"
    )]
    QuickEditOnRichWidget {
        /// Declaring Resource key.
        resource: &'static str,
        /// Snapshot-canonical name of the offending Field.
        field: &'static str,
        /// Offending widget variant.
        widget: Widget,
    },

    /// `quick_edit()` was declared alongside a custom widget factory (CAP-310).
    #[error(
        "invalid quick_edit on resource `{resource}` field `{field}`: custom widget `{custom_widget_id}` does not support quick_edit"
    )]
    QuickEditOnCustomWidget {
        /// Declaring Resource key.
        resource: &'static str,
        /// Snapshot-canonical name of the offending Field.
        field: &'static str,
        /// Identifier of the custom widget factory.
        custom_widget_id: &'static str,
    },

    /// `FormBuilder::columns(0, ...)` was declared.
    #[error(
        "invalid columns(0) in resource `{resource}` {view} form: column count must be at least 1"
    )]
    ZeroColumns {
        /// Declaring Resource key.
        resource: &'static str,
        /// Form view containing the zero-column layout.
        view: ViewKind,
    },

    /// A declared relation references a Resource that was not registered
    /// (CAP-402).
    #[error(
        "missing relation target in resource `{resource}` ({relation}): target resource `{target}` is not registered"
    )]
    MissingRelationTarget {
        /// Declaring Resource key.
        resource: &'static str,
        /// Relation kind (`belongs_to`, `has_many`, `many_to_many`).
        relation: RelationKind,
        /// Unregistered target Resource key.
        target: &'static str,
    },

    /// A `many_to_many` declaration references an unregistered Junction
    /// Resource (CAP-404).
    #[error(
        "missing junction resource in resource `{resource}` (many_to_many -> `{target}`): junction `{junction}` is not registered"
    )]
    MissingJunctionResource {
        /// Declaring Resource key.
        resource: &'static str,
        /// Target Resource key.
        target: &'static str,
        /// Unregistered Junction Resource key.
        junction: &'static str,
    },

    /// `many_to_many` passed the same Junction Field for both `via_self` and
    /// `via_target` (CAP-404).
    #[error(
        "invalid many_to_many in resource `{resource}` via junction `{junction}` to `{target}`: via_self and via_target both reference field `{field}`"
    )]
    DuplicateJunctionFields {
        /// Declaring Resource key.
        resource: &'static str,
        /// Junction Resource key.
        junction: &'static str,
        /// Target Resource key.
        target: &'static str,
        /// The duplicated Junction Field name.
        field: &'static str,
    },

    /// `many_to_many` junction Field points to the wrong Resource (e.g.
    /// `via_self` and `via_target` were swapped, CAP-404).
    #[error(
        "wrong junction target in resource `{resource}` (many_to_many via `{junction}` to `{target}`): `{role}` field `{field}` references `{actual_target}` instead of `{expected_target}`"
    )]
    WrongJunctionTarget {
        /// Declaring Resource key.
        resource: &'static str,
        /// Junction Resource key.
        junction: &'static str,
        /// Target Resource key.
        target: &'static str,
        /// Which role pointed to the wrong target (`"via_self"` or `"via_target"`).
        role: &'static str,
        /// Field name on the Junction Resource.
        field: &'static str,
        /// Expected target Resource key.
        expected_target: &'static str,
        /// Actual target Resource key declared by the Junction's `belongs_to`.
        actual_target: &'static str,
    },
}

/// Verification status of a registered relation (CAP-402, CAP-405).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelationVerification {
    /// Source and target share a Provider Binding; Snapshot-verifiable.
    Verified,
    /// Source and target bind to different Providers; structurally verified
    /// only and tagged with [`UNVERIFIED_MARKER`].
    Unverified {
        /// Human-readable reason explaining the cross-binding boundary.
        reason: String,
    },
}

impl RelationVerification {
    /// Returns `true` when this relation is cross-binding and carries the
    /// [`UNVERIFIED_MARKER`].
    #[must_use]
    pub const fn is_unverified(&self) -> bool {
        matches!(self, Self::Unverified { .. })
    }

    /// Returns `Some("UNVERIFIED")` when unverified, or `None` when verified.
    #[must_use]
    pub const fn marker(&self) -> Option<&'static str> {
        match self {
            Self::Verified => None,
            Self::Unverified { .. } => Some(UNVERIFIED_MARKER),
        }
    }
}

/// Summary of one relation verified during registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRelation {
    /// Declaring Resource key.
    pub source_key: &'static str,
    /// Provider Binding key of the declaring Resource.
    pub source_provider: &'static str,
    /// Target Resource key.
    pub target_key: &'static str,
    /// Provider Binding key of the target Resource.
    pub target_provider: &'static str,
    /// Junction Resource key when `kind == RelationKind::ManyToMany`.
    pub junction_key: Option<&'static str>,
    /// Cardinality kind.
    pub kind: RelationKind,
    /// Verification status (`Verified` or `Unverified`).
    pub verification: RelationVerification,
}

impl VerifiedRelation {
    /// Returns `true` when this relation carries the [`UNVERIFIED_MARKER`].
    #[must_use]
    pub const fn is_unverified(&self) -> bool {
        self.verification.is_unverified()
    }

    /// Returns `Some("UNVERIFIED")` for cross-provider relations.
    #[must_use]
    pub const fn marker(&self) -> Option<&'static str> {
        self.verification.marker()
    }
}

impl fmt::Display for VerifiedRelation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ({}) --{}--> {} ({})",
            self.source_key, self.source_provider, self.kind, self.target_key, self.target_provider
        )?;
        if let Some(junction) = self.junction_key {
            write!(f, " via {junction}")?;
        }
        if let RelationVerification::Unverified { reason } = &self.verification {
            write!(f, " [{UNVERIFIED_MARKER}: {reason}]")?;
        }
        Ok(())
    }
}

/// Summary of one registered Resource in a [`RegistrationReport`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredResourceSummary {
    /// Resource key.
    pub key: &'static str,
    /// Effective Provider Binding key.
    pub provider: &'static str,
}

/// Outcome of a successful [`RegistrationSet::validate`] or
/// [`RegistrationSet::assert_valid`] run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistrationReport {
    resources: Vec<RegisteredResourceSummary>,
    relations: Vec<VerifiedRelation>,
}

impl RegistrationReport {
    /// Registered Resources in registration order.
    #[must_use]
    pub fn resources(&self) -> &[RegisteredResourceSummary] {
        &self.resources
    }

    /// All verified relations across registered Resources.
    #[must_use]
    pub fn relations(&self) -> &[VerifiedRelation] {
        &self.relations
    }

    /// Iterator over cross-binding relations carrying the
    /// [`UNVERIFIED_MARKER`].
    pub fn unverified_relations(&self) -> impl Iterator<Item = &VerifiedRelation> {
        self.relations.iter().filter(|r| r.is_unverified())
    }
}

impl fmt::Display for RegistrationReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "registered {} resource(s), {} relation(s)",
            self.resources.len(),
            self.relations.len()
        )?;
        for rel in &self.relations {
            writeln!(f, "  {rel}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum ErasedRelation {
    BelongsTo {
        via: ErasedField,
        target_key: &'static str,
    },
    HasMany {
        target_key: &'static str,
    },
    ManyToMany {
        junction_key: &'static str,
        target_key: &'static str,
        via_self: ErasedField,
        via_target: ErasedField,
    },
}

/// Type-erased snapshot of a [`ResourceDecl<R>`] suitable for heterogeneous
/// registration collections and startup assertion sweeps.
#[derive(Clone, Debug)]
pub struct ErasedResourceDecl {
    key: &'static str,
    type_id: TypeId,
    provider: &'static str,
    local_errors: Vec<RegistrationError>,
    relations: Vec<ErasedRelation>,
    display_zones: Vec<DisplayZone>,
    draft_excluded_fields: Vec<ErasedField>,
}

impl ErasedResourceDecl {
    /// Resource key (`R::KEY`).
    #[must_use]
    pub const fn key(&self) -> &'static str {
        self.key
    }

    /// Rust `TypeId` of the concrete `R: Resource`.
    #[must_use]
    pub const fn type_id(&self) -> TypeId {
        self.type_id
    }

    /// Effective Provider Binding key.
    #[must_use]
    pub const fn provider(&self) -> &'static str {
        self.provider
    }

    /// Distinct display zones declared by every List, Show, and form
    /// projection in this Resource, sorted for deterministic boot validation.
    #[must_use]
    pub fn display_zones(&self) -> &[DisplayZone] {
        &self.display_zones
    }

    /// Configured Fields that must never reach a Draft, in declaration order.
    ///
    /// This includes explicit `.no_draft()` declarations and Password-widget
    /// Fields. Draft persistence uses these type-erased identities after a
    /// heterogeneous registration set has discarded the concrete Resource type.
    #[must_use]
    pub fn draft_excluded_fields(&self) -> &[ErasedField] {
        &self.draft_excluded_fields
    }

    /// Returns `true` when the typed `field` must never reach a Draft.
    #[must_use]
    pub fn excludes_field_from_drafts<F: FieldIdent>(&self, field: F) -> bool {
        self.draft_excluded_fields
            .iter()
            .any(|excluded| excluded.matches(field))
    }
}

impl<R: Resource> From<&ResourceDecl<R>> for ErasedResourceDecl {
    fn from(decl: &ResourceDecl<R>) -> Self {
        let local_errors = match decl.validate() {
            Ok(()) => Vec::new(),
            Err(errs) => errs,
        };
        let relations = decl
            .relations()
            .iter()
            .map(|rel| match rel {
                RelationDecl::BelongsTo {
                    via, target_key, ..
                } => ErasedRelation::BelongsTo {
                    via: ErasedField::from_typed::<R>(*via),
                    target_key,
                },
                RelationDecl::HasMany { target_key, .. } => ErasedRelation::HasMany { target_key },
                RelationDecl::ManyToMany {
                    junction_key,
                    target_key,
                    via_self,
                    via_target,
                    ..
                } => ErasedRelation::ManyToMany {
                    junction_key,
                    target_key,
                    via_self: *via_self,
                    via_target: *via_target,
                },
            })
            .collect();

        let mut display_zones = BTreeSet::new();
        if let Some(list) = decl.list()
            && let Some(projection) = list.projection()
        {
            display_zones.insert(projection.zone());
        }
        if let Some(show) = decl.show() {
            display_zones.insert(show.zone());
        }
        if let Some(create) = decl.create() {
            display_zones.extend(create.display_zones());
        }
        if let Some(edit) = decl.edit() {
            display_zones.extend(edit.display_zones());
        }

        let draft_excluded_fields = decl
            .fields()
            .iter()
            .filter(|field| field.is_excluded_from_drafts())
            .map(|field| ErasedField::from_typed::<R>(field.field()))
            .collect();

        Self {
            key: decl.key(),
            type_id: TypeId::of::<R>(),
            provider: decl.provider_or_default(),
            local_errors,
            relations,
            display_zones: display_zones.into_iter().collect(),
            draft_excluded_fields,
        }
    }
}

impl<R: Resource> From<ResourceDecl<R>> for ErasedResourceDecl {
    fn from(decl: ResourceDecl<R>) -> Self {
        Self::from(&decl)
    }
}

impl<R: Resource> ResourceDecl<R> {
    /// Validates single-declaration invariants (duplicate projection entries,
    /// `quick_edit` widget restrictions, non-zero form columns, distinct
    /// junction fields).
    pub fn validate(&self) -> Result<(), Vec<RegistrationError>> {
        let mut errors = Vec::new();
        let resource = R::KEY;

        // 1. Field-level invariants (quick_edit restriction).
        for field in self.fields() {
            if field.is_quick_edit() {
                if let Some(custom) = field.custom_widget() {
                    errors.push(RegistrationError::QuickEditOnCustomWidget {
                        resource,
                        field: field.field().name(),
                        custom_widget_id: custom.id(),
                    });
                } else if let Some(widget) = field.widget()
                    && !widget.supports_quick_edit()
                {
                    errors.push(RegistrationError::QuickEditOnRichWidget {
                        resource,
                        field: field.field().name(),
                        widget,
                    });
                }
            }
        }

        // 2. Projection duplicate checks across all Views.
        if let Some(list) = self.list()
            && let Some(proj) = list.projection()
        {
            check_duplicate_fields(resource, ViewKind::List, proj.fields(), &mut errors);
        }
        if let Some(show) = self.show() {
            check_duplicate_fields(resource, ViewKind::Show, show.fields(), &mut errors);
        }
        if let Some(create) = self.create() {
            validate_form(resource, ViewKind::Create, create, &mut errors);
        }
        if let Some(edit) = self.edit() {
            validate_form(resource, ViewKind::Edit, edit, &mut errors);
        }

        // 3. Local relation invariants (distinct junction FK fields).
        for rel in self.relations() {
            if let RelationDecl::ManyToMany {
                junction_key,
                target_key,
                via_self,
                via_target,
                ..
            } = rel
                && via_self.index() == via_target.index()
            {
                errors.push(RegistrationError::DuplicateJunctionFields {
                    resource,
                    junction: junction_key,
                    target: target_key,
                    field: via_self.name(),
                });
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Converts this typed declaration into a type-erased
    /// [`ErasedResourceDecl`] for registration.
    #[must_use]
    pub fn erase(&self) -> ErasedResourceDecl {
        ErasedResourceDecl::from(self)
    }
}

fn check_duplicate_fields<F: FieldIdent>(
    resource: &'static str,
    view: ViewKind,
    fields: &[F],
    errors: &mut Vec<RegistrationError>,
) {
    let mut seen = HashSet::with_capacity(fields.len());
    for field in fields {
        if !seen.insert(field.index()) {
            errors.push(RegistrationError::DuplicateProjectionEntry {
                resource,
                view,
                field: field.name(),
            });
        }
    }
}

fn check_form_columns<R: Resource>(
    resource: &'static str,
    view: ViewKind,
    items: &[FormItem<R>],
    errors: &mut Vec<RegistrationError>,
) {
    for item in items {
        match item {
            FormItem::Section { items, .. } => check_form_columns(resource, view, items, errors),
            FormItem::Columns { count, items } => {
                if *count == 0 {
                    errors.push(RegistrationError::ZeroColumns { resource, view });
                }
                check_form_columns(resource, view, items, errors);
            }
            FormItem::Projection(_) => {}
        }
    }
}

fn validate_form<R: Resource>(
    resource: &'static str,
    view: ViewKind,
    form: &FormDecl<R>,
    errors: &mut Vec<RegistrationError>,
) {
    check_form_columns(resource, view, form.items(), errors);
    let flattened = form.flattened_fields();
    check_duplicate_fields(resource, view, &flattened, errors);
}

/// Collection of [`ResourceDecl`]s validated together at startup (ADR-002,
/// CAP-402, CAP-404, CAP-405).
#[derive(Clone, Debug, Default)]
pub struct RegistrationSet {
    declarations: Vec<ErasedResourceDecl>,
}

impl RegistrationSet {
    /// Creates an empty registration set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a typed [`ResourceDecl<R>`] by value or reference.
    #[must_use]
    pub fn register<R: Resource>(mut self, decl: &ResourceDecl<R>) -> Self {
        self.declarations.push(decl.erase());
        self
    }

    /// Registers an already-erased [`ErasedResourceDecl`].
    #[must_use]
    pub fn register_erased(mut self, decl: ErasedResourceDecl) -> Self {
        self.declarations.push(decl);
        self
    }

    /// Validates every registered declaration and cross-resource relation.
    ///
    /// Returns a [`RegistrationReport`] (carrying [`UNVERIFIED_MARKER`] entries
    /// for cross-provider relations) when valid, or every collected
    /// [`RegistrationError`] otherwise.
    pub fn validate(&self) -> Result<RegistrationReport, Vec<RegistrationError>> {
        let mut errors = Vec::new();
        let mut by_key: BTreeMap<&'static str, &ErasedResourceDecl> = BTreeMap::new();
        let mut resources = Vec::with_capacity(self.declarations.len());

        for decl in &self.declarations {
            if by_key.insert(decl.key, decl).is_some() {
                errors.push(RegistrationError::DuplicateResource { resource: decl.key });
            }
            errors.extend(decl.local_errors.iter().cloned());
            resources.push(RegisteredResourceSummary {
                key: decl.key,
                provider: decl.provider,
            });
        }

        let mut verified_relations = Vec::new();

        for decl in &self.declarations {
            for rel in &decl.relations {
                match rel {
                    ErasedRelation::BelongsTo { target_key, .. } => {
                        let Some(target) = by_key.get(target_key) else {
                            errors.push(RegistrationError::MissingRelationTarget {
                                resource: decl.key,
                                relation: RelationKind::BelongsTo,
                                target: target_key,
                            });
                            continue;
                        };
                        verified_relations.push(verify_binary_relation(
                            decl,
                            target,
                            RelationKind::BelongsTo,
                        ));
                    }
                    ErasedRelation::HasMany { target_key } => {
                        let Some(target) = by_key.get(target_key) else {
                            errors.push(RegistrationError::MissingRelationTarget {
                                resource: decl.key,
                                relation: RelationKind::HasMany,
                                target: target_key,
                            });
                            continue;
                        };
                        verified_relations.push(verify_binary_relation(
                            decl,
                            target,
                            RelationKind::HasMany,
                        ));
                    }
                    ErasedRelation::ManyToMany {
                        junction_key,
                        target_key,
                        via_self,
                        via_target,
                    } => {
                        if let Some(verified) = verify_many_to_many_relation(
                            decl,
                            &by_key,
                            junction_key,
                            target_key,
                            *via_self,
                            *via_target,
                            &mut errors,
                        ) {
                            verified_relations.push(verified);
                        }
                    }
                }
            }
        }

        if errors.is_empty() {
            Ok(RegistrationReport {
                resources,
                relations: verified_relations,
            })
        } else {
            Err(errors)
        }
    }

    /// Startup assertion sweep: panics with a clear message naming every
    /// offense if validation fails, or returns the [`RegistrationReport`].
    #[must_use]
    pub fn assert_valid(&self) -> RegistrationReport {
        match self.validate() {
            Ok(report) => report,
            Err(errors) => {
                let details: Vec<String> = errors.iter().map(ToString::to_string).collect();
                panic!(
                    "gpui-admin resource registration failed with {} offense(s):\n  - {}",
                    details.len(),
                    details.join("\n  - ")
                );
            }
        }
    }
}

fn verify_binary_relation(
    source: &ErasedResourceDecl,
    target: &ErasedResourceDecl,
    kind: RelationKind,
) -> VerifiedRelation {
    let verification = if source.provider == target.provider {
        RelationVerification::Verified
    } else {
        RelationVerification::Unverified {
            reason: format!(
                "cross-provider binding (`{}` on `{}` -> `{}` on `{}`); structurally verified only",
                source.key, source.provider, target.key, target.provider
            ),
        }
    };

    VerifiedRelation {
        source_key: source.key,
        source_provider: source.provider,
        target_key: target.key,
        target_provider: target.provider,
        junction_key: None,
        kind,
        verification,
    }
}

fn verify_many_to_many_relation(
    decl: &ErasedResourceDecl,
    by_key: &BTreeMap<&'static str, &ErasedResourceDecl>,
    junction_key: &'static str,
    target_key: &'static str,
    via_self: ErasedField,
    via_target: ErasedField,
    errors: &mut Vec<RegistrationError>,
) -> Option<VerifiedRelation> {
    let junction = by_key.get(junction_key);
    if junction.is_none() {
        errors.push(RegistrationError::MissingJunctionResource {
            resource: decl.key,
            target: target_key,
            junction: junction_key,
        });
    }
    let target = by_key.get(target_key);
    if target.is_none() {
        errors.push(RegistrationError::MissingRelationTarget {
            resource: decl.key,
            relation: RelationKind::ManyToMany,
            target: target_key,
        });
    }
    let (Some(junction), Some(target)) = (junction, target) else {
        return None;
    };

    check_junction_fk(
        decl.key, junction, target_key, "via_self", via_self, decl.key, errors,
    );
    check_junction_fk(
        decl.key,
        junction,
        target_key,
        "via_target",
        via_target,
        target_key,
        errors,
    );

    let verification = if decl.provider == target.provider && decl.provider == junction.provider {
        RelationVerification::Verified
    } else {
        RelationVerification::Unverified {
            reason: format!(
                "cross-provider binding (`{}` on `{}` -> `{}` on `{}` via `{}` on `{}`); structurally verified only",
                decl.key,
                decl.provider,
                target.key,
                target.provider,
                junction.key,
                junction.provider
            ),
        }
    };

    Some(VerifiedRelation {
        source_key: decl.key,
        source_provider: decl.provider,
        target_key: target.key,
        target_provider: target.provider,
        junction_key: Some(junction.key),
        kind: RelationKind::ManyToMany,
        verification,
    })
}

fn check_junction_fk(
    source_key: &'static str,
    junction: &ErasedResourceDecl,
    target_key: &'static str,
    role: &'static str,
    fk: ErasedField,
    expected_target: &'static str,
    errors: &mut Vec<RegistrationError>,
) {
    for rel in &junction.relations {
        if let ErasedRelation::BelongsTo {
            via,
            target_key: actual_target,
        } = rel
            && via.index() == fk.index()
            && *actual_target != expected_target
        {
            errors.push(RegistrationError::WrongJunctionTarget {
                resource: source_key,
                junction: junction.key,
                target: target_key,
                role,
                field: fk.name(),
                expected_target,
                actual_target,
            });
        }
    }
}
