//! Core typed builder types: [`ResourceBuilder`], [`FieldBuilder`], and
//! [`ResourceDecl`].

use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;
use std::time::Duration;

use crate::provider::{FieldSet, Resource};

use super::relation::{ErasedField, RelationDecl};
use super::value::{CustomWidgetFactory, FieldRule, FieldValue, Widget};
use super::view::{FormBuilder, FormDecl, ListBuilder, ListDecl, Projection};

/// Default Provider Binding key used when [`ResourceBuilder::provider`] is
/// omitted (CAP-607).
pub const DEFAULT_PROVIDER_BINDING: &str = "default";

/// Resource-level Undo Window selection.
///
/// The composition API resolves the effective duration as the Resource's own
/// [`Self::Explicit`] override, otherwise the application default, otherwise
/// core's framework default. [`Self::Inherit`] is the explicit declaration
/// that the Resource takes the application default; [`Self::Unset`] means the
/// declaration says nothing about the Undo Window at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UndoWindowPolicy {
    /// No Undo Window declaration was made on the Resource.
    #[default]
    Unset,
    /// The Resource explicitly inherits the application default Undo Window.
    Inherit,
    /// The Resource overrides the Undo Window with an explicit duration.
    Explicit(Duration),
}

impl UndoWindowPolicy {
    /// Returns the explicit Resource-level duration, when one was declared.
    #[must_use]
    pub const fn explicit_duration(self) -> Option<Duration> {
        match self {
            Self::Explicit(duration) => Some(duration),
            Self::Unset | Self::Inherit => None,
        }
    }

    /// Returns `true` when the Resource explicitly inherits the application
    /// default Undo Window.
    #[must_use]
    pub const fn inherits_application_default(self) -> bool {
        matches!(self, Self::Inherit)
    }
}

/// Layer-2 domain validator over a parsed [`FieldValue`].
pub type FieldValidator = fn(&FieldValue) -> Result<(), String>;

/// Human-readable singular and plural labels for a Resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResourceLabel {
    /// Singular label (e.g. `"User"`).
    pub singular: &'static str,
    /// Plural label (e.g. `"Users"`).
    pub plural: &'static str,
}

/// Entry point. `R` is the Snapshot-generated Resource type.
#[must_use]
pub fn resource<R: Resource>() -> ResourceBuilder<R> {
    ResourceBuilder::new()
}

/// Fluent builder producing a [`ResourceDecl<R>`] (ADR-002).
pub struct ResourceBuilder<R: Resource> {
    label: Option<ResourceLabel>,
    provider: Option<&'static str>,
    undo_window: UndoWindowPolicy,
    fields: Vec<FieldDecl<R>>,
    relations: Vec<RelationDecl<R>>,
    list: Option<ListDecl<R>>,
    show: Option<Projection<R>>,
    create: Option<FormDecl<R>>,
    edit: Option<FormDecl<R>>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> ResourceBuilder<R> {
    fn new() -> Self {
        Self {
            label: None,
            provider: None,
            undo_window: UndoWindowPolicy::Unset,
            fields: Vec::new(),
            relations: Vec::new(),
            list: None,
            show: None,
            create: None,
            edit: None,
            _marker: PhantomData,
        }
    }

    /// Human labels (Resource-level). Field labels live in [`Self::field`].
    #[must_use]
    pub fn label(mut self, singular: &'static str, plural: &'static str) -> Self {
        self.label = Some(ResourceLabel { singular, plural });
        self
    }

    /// Provider Binding (CAP-607). Omitted = the application's default binding.
    /// Declared keys are verified at build against registered Providers.
    #[must_use]
    pub fn provider(mut self, key: &'static str) -> Self {
        self.provider = Some(key);
        self
    }

    /// Undo Window duration override for this Resource's mutations (CAP-303).
    ///
    /// Calling this after [`Self::inherit_undo_window`] replaces the explicit
    /// inheritance declaration with this Resource-level duration.
    #[must_use]
    pub fn undo_window(mut self, duration: Duration) -> Self {
        self.undo_window = UndoWindowPolicy::Explicit(duration);
        self
    }

    /// Explicitly declares that this Resource inherits the application default
    /// Undo Window instead of carrying a Resource-level duration (X4, ADR-016).
    ///
    /// Calling this after [`Self::undo_window`] replaces the explicit duration.
    /// The Scaffolder materializes this inheritance so the application-level
    /// default remains visible and owned in generated declarations.
    #[must_use]
    pub fn inherit_undo_window(mut self) -> Self {
        self.undo_window = UndoWindowPolicy::Inherit;
        self
    }

    /// Per-Field configuration. One call per diverging Field.
    ///
    /// If called more than once for the same Field, the later configuration
    /// replaces the earlier one while preserving declaration order.
    #[must_use]
    pub fn field(
        mut self,
        field: R::Field,
        cfg: impl FnOnce(FieldBuilder<R>) -> FieldBuilder<R>,
    ) -> Self {
        let decl = cfg(FieldBuilder::new(field)).build();
        if let Some(existing) = self.fields.iter_mut().find(|f| f.field == field) {
            *existing = decl;
        } else {
            self.fields.push(decl);
        }
        self
    }

    /// Typed `belongs_to` relation declaration. Target registration is
    /// boot-asserted (CAP-402).
    ///
    /// When `Target` binds to a different Provider, the relation is accepted
    /// but structurally verified only — target registered + field types
    /// compatible — never Snapshot-verified, and carries a visible `UNVERIFIED`
    /// marker in registration output (CAP-405).
    #[must_use]
    pub fn belongs_to<Target: Resource>(mut self, via: R::Field) -> Self {
        self.relations.push(RelationDecl::BelongsTo {
            via,
            target_key: Target::KEY,
            target_type_id: TypeId::of::<Target>(),
        });
        self
    }

    /// Typed `has_many` relation declaration. Target registration is
    /// boot-asserted (CAP-402).
    #[must_use]
    pub fn has_many<Target: Resource>(mut self, target_fk: Target::Field) -> Self {
        self.relations.push(RelationDecl::HasMany {
            target_key: Target::KEY,
            target_type_id: TypeId::of::<Target>(),
            target_fk: ErasedField::from_typed::<Target>(target_fk),
        });
        self
    }

    /// Many-to-many over a detected Junction resource (CAP-404).
    ///
    /// Type-level on both the Junction `J` and the `Target` — no instances
    /// passed. The two FK fields live on the Junction: `via_self` must
    /// reference `R`, `via_target` must reference `Target`; registration
    /// type-checks both and rejects swaps.
    #[must_use]
    pub fn many_to_many<J: Resource, Target: Resource>(
        mut self,
        via_self: J::Field,
        via_target: J::Field,
    ) -> Self {
        self.relations.push(RelationDecl::ManyToMany {
            junction_key: J::KEY,
            junction_type_id: TypeId::of::<J>(),
            target_key: Target::KEY,
            target_type_id: TypeId::of::<Target>(),
            via_self: ErasedField::from_typed::<J>(via_self),
            via_target: ErasedField::from_typed::<J>(via_target),
        });
        self
    }

    /// Per-View override for the List view.
    #[must_use]
    pub fn list(mut self, cfg: impl FnOnce(ListBuilder<R>) -> ListBuilder<R>) -> Self {
        self.list = Some(cfg(ListBuilder::new()).build());
        self
    }

    /// Per-View override for the Show view: a plain ordered projection.
    #[must_use]
    pub fn show(mut self, projection: impl Into<Projection<R>>) -> Self {
        self.show = Some(projection.into());
        self
    }

    /// Per-View override for the Create form (sections, columns, projections).
    #[must_use]
    pub fn create(mut self, cfg: impl FnOnce(FormBuilder<R>) -> FormBuilder<R>) -> Self {
        self.create = Some(cfg(FormBuilder::new()).build());
        self
    }

    /// Per-View override for the Edit form (sections, columns, projections).
    #[must_use]
    pub fn edit(mut self, cfg: impl FnOnce(FormBuilder<R>) -> FormBuilder<R>) -> Self {
        self.edit = Some(cfg(FormBuilder::new()).build());
        self
    }

    /// Finalize into the registrable declaration consumed by the Registry (R4).
    #[must_use]
    pub fn build(self) -> ResourceDecl<R> {
        ResourceDecl {
            label: self.label,
            provider: self.provider,
            undo_window: self.undo_window,
            fields: self.fields,
            relations: self.relations,
            list: self.list,
            show: self.show,
            create: self.create,
            edit: self.edit,
            _marker: PhantomData,
        }
    }
}

/// Per-Field configuration builder passed to [`ResourceBuilder::field`].
// The boolean fields are orthogonal declaration flags rather than states of
// one machine; keeping them separate preserves the plain-value builder surface.
#[allow(clippy::struct_excessive_bools)]
pub struct FieldBuilder<R: Resource> {
    field: R::Field,
    label: Option<&'static str>,
    widget: Option<Widget>,
    required: Option<bool>,
    filterable: bool,
    sortable: bool,
    no_draft: bool,
    rules: Vec<FieldRule>,
    validators: Vec<FieldValidator>,
    quick_edit: bool,
    custom_widget: Option<CustomWidgetFactory<R>>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> FieldBuilder<R> {
    fn new(field: R::Field) -> Self {
        Self {
            field,
            label: None,
            widget: None,
            required: None,
            filterable: false,
            sortable: false,
            no_draft: false,
            rules: Vec::new(),
            validators: Vec::new(),
            quick_edit: false,
            custom_widget: None,
            _marker: PhantomData,
        }
    }

    /// Human-readable Field label.
    #[must_use]
    pub fn label(mut self, text: &'static str) -> Self {
        self.label = Some(text);
        self
    }

    /// Input widget override; default inferred from Snapshot type by the
    /// Scaffolder.
    #[must_use]
    pub fn widget(mut self, widget: Widget) -> Self {
        self.widget = Some(widget);
        self
    }

    /// Explicit requiredness override (emitted directly from nullability by
    /// the Scaffolder).
    #[must_use]
    pub fn required(mut self, required: bool) -> Self {
        self.required = Some(required);
        self
    }

    /// Marks this Field as filterable in List queries.
    #[must_use]
    pub fn filterable(mut self) -> Self {
        self.filterable = true;
        self
    }

    /// Marks this Field as sortable in List queries.
    #[must_use]
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }

    /// Excludes this Field from Drafts (ADR-015).
    ///
    /// Use this for credential-like or otherwise non-persistable input even
    /// when its widget is not [`Widget::Password`]. Password-widget Fields are
    /// excluded automatically without requiring this declaration.
    #[must_use]
    pub fn no_draft(mut self) -> Self {
        self.no_draft = true;
        self
    }

    /// Adds a declarative core rule (Q12 ruling).
    ///
    /// Backend validation always overrides any client verdict (CAP-305).
    #[must_use]
    pub fn rule(mut self, rule: FieldRule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Adds a domain validator over the parsed typed [`FieldValue`] (layer 2
    /// of the form state machine; layer 1 parse is type-derived).
    #[must_use]
    pub fn validate(mut self, rule: fn(&FieldValue) -> Result<(), String>) -> Self {
        self.validators.push(rule);
        self
    }

    /// Quick Edit (CAP-310): allow this simple-widget Field to be edited inline
    /// in List rows through the standard mutation lifecycle.
    ///
    /// Valid only for `Switch`, `EnumSelect`, `Number`, `DecimalNumber`, and
    /// `Text` widgets — rejected at registration otherwise.
    #[must_use]
    pub fn quick_edit(mut self) -> Self {
        self.quick_edit = true;
        self
    }

    /// Escape hatch: custom input widget (CAP-903, P1 — signature reserved at
    /// v0.1).
    #[must_use]
    pub fn custom_widget(mut self, factory: CustomWidgetFactory<R>) -> Self {
        self.custom_widget = Some(factory);
        self
    }

    fn build(self) -> FieldDecl<R> {
        FieldDecl {
            field: self.field,
            label: self.label,
            widget: self.widget,
            required: self.required,
            filterable: self.filterable,
            sortable: self.sortable,
            no_draft: self.no_draft,
            rules: self.rules,
            validators: self.validators,
            quick_edit: self.quick_edit,
            custom_widget: self.custom_widget,
        }
    }
}

/// Built per-Field declaration inside a [`ResourceDecl<R>`].
// These booleans are orthogonal declaration flags rather than states of one
// machine; keeping them separate preserves the plain-value builder surface.
#[allow(clippy::struct_excessive_bools)]
pub struct FieldDecl<R: Resource> {
    field: R::Field,
    label: Option<&'static str>,
    widget: Option<Widget>,
    required: Option<bool>,
    filterable: bool,
    sortable: bool,
    no_draft: bool,
    rules: Vec<FieldRule>,
    validators: Vec<FieldValidator>,
    quick_edit: bool,
    custom_widget: Option<CustomWidgetFactory<R>>,
}

impl<R: Resource> FieldDecl<R> {
    /// Typed Field identity.
    #[must_use]
    pub fn field(&self) -> R::Field {
        self.field
    }

    /// Human-readable label override, if declared.
    #[must_use]
    pub fn label(&self) -> Option<&'static str> {
        self.label
    }

    /// Widget override, if declared.
    #[must_use]
    pub fn widget(&self) -> Option<Widget> {
        self.widget
    }

    /// Explicit requiredness override, if declared.
    #[must_use]
    pub fn required(&self) -> Option<bool> {
        self.required
    }

    /// Whether the Field is filterable in List views.
    #[must_use]
    pub fn is_filterable(&self) -> bool {
        self.filterable
    }

    /// Whether the Field is sortable in List views.
    #[must_use]
    pub fn is_sortable(&self) -> bool {
        self.sortable
    }

    /// Whether the Field was explicitly declared [`FieldBuilder::no_draft`].
    ///
    /// This reports only the explicit opt-out. Use
    /// [`Self::is_excluded_from_drafts`] for the complete Draft exclusion
    /// decision, which also includes Password-widget Fields.
    #[must_use]
    pub fn is_no_draft(&self) -> bool {
        self.no_draft
    }

    /// Whether the Field must never reach a Draft.
    ///
    /// This is true for Fields declared [`FieldBuilder::no_draft`] and for
    /// Fields using [`Widget::Password`] (ADR-015).
    #[must_use]
    pub fn is_excluded_from_drafts(&self) -> bool {
        self.no_draft || matches!(self.widget, Some(Widget::Password))
    }

    /// Whether the Field is eligible for Draft persistence.
    #[must_use]
    pub fn is_draftable(&self) -> bool {
        !self.is_excluded_from_drafts()
    }

    /// Declarative validation rules in declaration order.
    #[must_use]
    pub fn rules(&self) -> &[FieldRule] {
        &self.rules
    }

    /// Layer-2 domain validator callbacks in declaration order.
    #[must_use]
    pub fn validators(&self) -> &[FieldValidator] {
        &self.validators
    }

    /// Whether inline List-row quick edit was requested.
    #[must_use]
    pub fn is_quick_edit(&self) -> bool {
        self.quick_edit
    }

    /// Custom widget factory override, if declared.
    #[must_use]
    pub fn custom_widget(&self) -> Option<CustomWidgetFactory<R>> {
        self.custom_widget
    }

    /// Runs every registered layer-2 domain validator against `value`,
    /// returning all error messages in order.
    pub fn run_validators(&self, value: &FieldValue) -> Result<(), Vec<String>> {
        let errors: Vec<String> = self
            .validators
            .iter()
            .filter_map(|validator| validator(value).err())
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

impl<R: Resource> Clone for FieldDecl<R> {
    fn clone(&self) -> Self {
        Self {
            field: self.field,
            label: self.label,
            widget: self.widget,
            required: self.required,
            filterable: self.filterable,
            sortable: self.sortable,
            no_draft: self.no_draft,
            rules: self.rules.clone(),
            validators: self.validators.clone(),
            quick_edit: self.quick_edit,
            custom_widget: self.custom_widget,
        }
    }
}

impl<R: Resource> fmt::Debug for FieldDecl<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldDecl")
            .field("field", &self.field)
            .field("label", &self.label)
            .field("widget", &self.widget)
            .field("required", &self.required)
            .field("filterable", &self.filterable)
            .field("sortable", &self.sortable)
            .field("no_draft", &self.no_draft)
            .field("rules", &self.rules)
            .field("validator_count", &self.validators.len())
            .field("quick_edit", &self.quick_edit)
            .field("custom_widget", &self.custom_widget)
            .finish()
    }
}

/// Built declaration; registered at startup.
///
/// Declarations are plain values: constructible in tests, cloneable, iterable,
/// and registrable. Registration sets are boot-asserted complete (relation
/// targets + declaration invariants).
pub struct ResourceDecl<R: Resource> {
    label: Option<ResourceLabel>,
    provider: Option<&'static str>,
    undo_window: UndoWindowPolicy,
    fields: Vec<FieldDecl<R>>,
    relations: Vec<RelationDecl<R>>,
    list: Option<ListDecl<R>>,
    show: Option<Projection<R>>,
    create: Option<FormDecl<R>>,
    edit: Option<FormDecl<R>>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> ResourceDecl<R> {
    /// Stable Resource key (`R::KEY`).
    #[must_use]
    pub const fn key(&self) -> &'static str {
        R::KEY
    }

    /// Declared singular/plural human labels, if overridden.
    #[must_use]
    pub fn label(&self) -> Option<ResourceLabel> {
        self.label
    }

    /// Explicit Provider Binding key, if overridden.
    #[must_use]
    pub fn provider(&self) -> Option<&'static str> {
        self.provider
    }

    /// Effective Provider Binding key, falling back to
    /// [`DEFAULT_PROVIDER_BINDING`] when omitted.
    #[must_use]
    pub fn provider_or_default(&self) -> &'static str {
        self.provider.unwrap_or(DEFAULT_PROVIDER_BINDING)
    }

    /// Undo Window duration override, if explicitly declared.
    ///
    /// This returns `None` both when the declaration is silent and when it
    /// explicitly inherits the application default. Inspect
    /// [`Self::undo_window_policy`] to distinguish those two states.
    #[must_use]
    pub fn undo_window(&self) -> Option<Duration> {
        self.undo_window.explicit_duration()
    }

    /// Full Undo Window declaration state.
    #[must_use]
    pub fn undo_window_policy(&self) -> UndoWindowPolicy {
        self.undo_window
    }

    /// Whether this Resource explicitly inherits the application default Undo
    /// Window through [`ResourceBuilder::inherit_undo_window`].
    #[must_use]
    pub fn inherits_undo_window(&self) -> bool {
        self.undo_window.inherits_application_default()
    }

    /// Configured Field declarations in declaration order.
    #[must_use]
    pub fn fields(&self) -> &[FieldDecl<R>] {
        &self.fields
    }

    /// Looks up the configuration for a specific typed Field.
    #[must_use]
    pub fn field(&self, field: R::Field) -> Option<&FieldDecl<R>> {
        self.fields.iter().find(|f| f.field == field)
    }

    /// Bitset of every Field that has an explicit `.field(...)` entry.
    #[must_use]
    pub fn configured_fields(&self) -> FieldSet<R::Field> {
        self.fields.iter().map(FieldDecl::field).collect()
    }

    /// Bitset of every Field marked `.filterable()`.
    #[must_use]
    pub fn filterable_fields(&self) -> FieldSet<R::Field> {
        self.fields
            .iter()
            .filter(|f| f.is_filterable())
            .map(FieldDecl::field)
            .collect()
    }

    /// Bitset of every Field marked `.sortable()`.
    #[must_use]
    pub fn sortable_fields(&self) -> FieldSet<R::Field> {
        self.fields
            .iter()
            .filter(|f| f.is_sortable())
            .map(FieldDecl::field)
            .collect()
    }

    /// Bitset of every configured Field that must never reach a Draft.
    ///
    /// This includes explicit `.no_draft()` declarations and Password-widget
    /// Fields. Fields without a `.field(...)` configuration entry have no
    /// opt-out and remain draftable.
    #[must_use]
    pub fn draft_excluded_fields(&self) -> FieldSet<R::Field> {
        self.fields
            .iter()
            .filter(|f| f.is_excluded_from_drafts())
            .map(FieldDecl::field)
            .collect()
    }

    /// Declared relations in declaration order.
    #[must_use]
    pub fn relations(&self) -> &[RelationDecl<R>] {
        &self.relations
    }

    /// List view declaration, if overridden.
    #[must_use]
    pub fn list(&self) -> Option<&ListDecl<R>> {
        self.list.as_ref()
    }

    /// Show view projection, if overridden.
    #[must_use]
    pub fn show(&self) -> Option<&Projection<R>> {
        self.show.as_ref()
    }

    /// Create form declaration, if overridden.
    #[must_use]
    pub fn create(&self) -> Option<&FormDecl<R>> {
        self.create.as_ref()
    }

    /// Edit form declaration, if overridden.
    #[must_use]
    pub fn edit(&self) -> Option<&FormDecl<R>> {
        self.edit.as_ref()
    }
}

impl<R: Resource> Clone for ResourceDecl<R> {
    fn clone(&self) -> Self {
        Self {
            label: self.label,
            provider: self.provider,
            undo_window: self.undo_window,
            fields: self.fields.clone(),
            relations: self.relations.clone(),
            list: self.list.clone(),
            show: self.show.clone(),
            create: self.create.clone(),
            edit: self.edit.clone(),
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> fmt::Debug for ResourceDecl<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResourceDecl")
            .field("key", &R::KEY)
            .field("label", &self.label)
            .field("provider", &self.provider)
            .field("undo_window", &self.undo_window)
            .field("fields", &self.fields)
            .field("relations", &self.relations)
            .field("list", &self.list)
            .field("show", &self.show)
            .field("create", &self.create)
            .field("edit", &self.edit)
            .finish()
    }
}
