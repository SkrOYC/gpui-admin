//! Parse-preserving typed form fields (text and enum-select) and their
//! `gpui-component` substrate input-state bindings.
//!
//! Each field separates parsing from domain-rule validation:
//! - Parse failure preserves raw operator input and clears the parsed value.
//! - Declarative/domain-rule failure preserves BOTH raw input AND the parsed
//!   typed value (`flow-mutation-lifecycle`, CAP-018).
//! - Backend validation overrides any client verdict while preserving input
//!   (CAP-022 / CAP-305).

use std::fmt;

use gpui::{AppContext as _, Context, Entity, SharedString, Subscription, Window};
use gpui_component::IndexPath;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::select::{SearchableVec, SelectEvent, SelectState};

/// Validation error attached to a single field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldError {
    /// Raw input could not be parsed into the field's target type.
    Parse(String),
    /// Parsed value failed a client-side declarative or closure rule.
    Rule(String),
    /// Backend validation rejected the field (overrides client verdict).
    Backend(String),
}

impl FieldError {
    /// Human-readable message for display at the field edge.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Parse(msg) | Self::Rule(msg) | Self::Backend(msg) => msg,
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

type ParserFn<T> = Box<dyn Fn(&str) -> Result<T, String>>;
type RuleFn<T> = Box<dyn Fn(&T) -> Result<(), String>>;

/// Parse-preserving state machine for a single typed form field.
pub struct FieldMachine<T: Clone + PartialEq> {
    baseline: T,
    raw: String,
    parsed: Option<T>,
    error: Option<FieldError>,
    parser: ParserFn<T>,
    rules: Vec<RuleFn<T>>,
}

impl<T: Clone + PartialEq> FieldMachine<T> {
    /// Creates a clean field initialized to `baseline` and its `raw` display text.
    #[must_use]
    pub fn new(
        baseline: T,
        raw: impl Into<String>,
        parser: impl Fn(&str) -> Result<T, String> + 'static,
    ) -> Self {
        Self {
            parsed: Some(baseline.clone()),
            baseline,
            raw: raw.into(),
            error: None,
            parser: Box::new(parser),
            rules: Vec::new(),
        }
    }

    /// Attaches a declarative or adopter-closure validation rule.
    #[must_use]
    pub fn with_rule(mut self, rule: impl Fn(&T) -> Result<(), String> + 'static) -> Self {
        self.rules.push(Box::new(rule));
        self.revalidate_parsed();
        self
    }

    /// Processes new raw operator input through `parse -> rules`, preserving
    /// raw input on parse failure and preserving the parsed value through rule
    /// failures.
    pub fn set_raw(&mut self, raw: impl Into<String>) {
        self.raw = raw.into();
        match (self.parser)(&self.raw) {
            Ok(value) => {
                self.parsed = Some(value);
                self.revalidate_parsed();
            }
            Err(msg) => {
                self.parsed = None;
                self.error = Some(FieldError::Parse(msg));
            }
        }
    }

    /// Applies a backend validation error on this field, overriding any client
    /// verdict while preserving raw input and parsed value (CAP-022).
    pub fn apply_backend_error(&mut self, message: impl Into<String>) {
        self.error = Some(FieldError::Backend(message.into()));
    }

    /// Clears any backend error and re-runs client rules on the current value.
    pub fn clear_backend_error(&mut self) {
        if matches!(self.error, Some(FieldError::Backend(_))) {
            self.error = None;
            if self.parsed.is_some() {
                self.revalidate_parsed();
            }
        }
    }

    /// Resets the baseline and current value after confirmed save or reload.
    pub fn reset_baseline(&mut self, value: T, raw: impl Into<String>) {
        self.baseline = value.clone();
        self.parsed = Some(value);
        self.raw = raw.into();
        self.error = None;
        self.revalidate_parsed();
    }

    /// The baseline value loaded from the record.
    #[must_use]
    pub fn baseline(&self) -> &T {
        &self.baseline
    }

    /// The current raw operator input (always preserved).
    #[must_use]
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// The current parsed typed value, preserved even when a domain rule fails.
    #[must_use]
    pub fn parsed(&self) -> Option<&T> {
        self.parsed.as_ref()
    }

    /// The current field error, if any.
    #[must_use]
    pub fn error(&self) -> Option<&FieldError> {
        self.error.as_ref()
    }

    /// Whether the field differs from its loaded baseline.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        match &self.parsed {
            Some(current) => current != &self.baseline,
            None => true,
        }
    }

    /// Whether the field has a parsed value and no active error.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.parsed.is_some() && self.error.is_none()
    }

    fn revalidate_parsed(&mut self) {
        let Some(value) = &self.parsed else {
            return;
        };
        for rule in &self.rules {
            if let Err(msg) = rule(value) {
                self.error = Some(FieldError::Rule(msg));
                return;
            }
        }
        self.error = None;
    }
}

/// Typed text field built on [`FieldMachine<String>`].
pub struct TextField {
    machine: FieldMachine<String>,
}

impl TextField {
    /// Creates a text field initialized to `baseline`.
    #[must_use]
    pub fn new(baseline: impl Into<String>) -> Self {
        let baseline = baseline.into();
        Self {
            machine: FieldMachine::new(baseline.clone(), baseline, |raw| Ok(raw.to_owned())),
        }
    }

    /// Creates a text field with a custom parser (for testing or constrained
    /// text syntax where parse errors are distinct from domain rules).
    #[must_use]
    pub fn with_parser(
        baseline: impl Into<String>,
        parser: impl Fn(&str) -> Result<String, String> + 'static,
    ) -> Self {
        let baseline = baseline.into();
        Self {
            machine: FieldMachine::new(baseline.clone(), baseline, parser),
        }
    }

    /// Attaches a declarative or closure domain rule.
    #[must_use]
    pub fn with_rule(mut self, rule: impl Fn(&String) -> Result<(), String> + 'static) -> Self {
        self.machine = self.machine.with_rule(rule);
        self
    }

    /// Declarative rule: value must not be empty or whitespace-only.
    #[must_use]
    pub fn required(self) -> Self {
        self.with_rule(|v| {
            if v.trim().is_empty() {
                Err("must not be empty".to_owned())
            } else {
                Ok(())
            }
        })
    }

    /// Declarative rule: character length must not exceed `max`.
    #[must_use]
    pub fn max_len(self, max: usize) -> Self {
        self.with_rule(move |v| {
            if v.chars().count() > max {
                Err(format!("must be at most {max} characters"))
            } else {
                Ok(())
            }
        })
    }

    /// Updates raw input.
    pub fn set_raw(&mut self, raw: impl Into<String>) {
        self.machine.set_raw(raw);
    }

    /// Applies a backend validation error, overriding any client verdict.
    pub fn apply_backend_error(&mut self, message: impl Into<String>) {
        self.machine.apply_backend_error(message);
    }

    /// Resets the baseline after confirmation.
    pub fn reset_baseline(&mut self, value: impl Into<String>) {
        let value = value.into();
        self.machine.reset_baseline(value.clone(), value);
    }

    /// Current raw input.
    #[must_use]
    pub fn raw(&self) -> &str {
        self.machine.raw()
    }

    /// Current parsed value (preserved through domain-rule failures).
    #[must_use]
    pub fn parsed(&self) -> Option<&String> {
        self.machine.parsed()
    }

    /// Current field error.
    #[must_use]
    pub fn error(&self) -> Option<&FieldError> {
        self.machine.error()
    }

    /// Whether the field differs from its baseline.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.machine.is_dirty()
    }

    /// Whether the field is valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.machine.is_valid()
    }
}

/// One selectable option for an [`EnumSelectField`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumOption<E> {
    /// Typed enum variant.
    pub value: E,
    /// Canonical string representation shown in the select control.
    pub label: String,
}

impl<E> EnumOption<E> {
    /// Creates an option pairing `value` with `label`.
    #[must_use]
    pub fn new(value: E, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

/// Typed enum-select field built on [`FieldMachine<E>`].
pub struct EnumSelectField<E: Clone + PartialEq + 'static> {
    options: Vec<EnumOption<E>>,
    machine: FieldMachine<E>,
}

impl<E: Clone + PartialEq + 'static> EnumSelectField<E> {
    /// Creates an enum-select field with `baseline` and its allowed `options`.
    #[must_use]
    pub fn new(baseline: E, options: Vec<EnumOption<E>>) -> Self {
        let initial_label = options
            .iter()
            .find(|opt| opt.value == baseline)
            .map_or_default(|opt| opt.label.clone());
        let lookup = options.clone();
        let machine = FieldMachine::new(baseline, initial_label, move |raw| {
            lookup
                .iter()
                .find(|opt| opt.label == raw)
                .map(|opt| opt.value.clone())
                .ok_or_else(|| format!("unknown option `{raw}`"))
        });
        Self { options, machine }
    }

    /// Attaches a declarative or closure domain rule over the parsed enum value.
    #[must_use]
    pub fn with_rule(mut self, rule: impl Fn(&E) -> Result<(), String> + 'static) -> Self {
        self.machine = self.machine.with_rule(rule);
        self
    }

    /// Available options in declaration order.
    #[must_use]
    pub fn options(&self) -> &[EnumOption<E>] {
        &self.options
    }

    /// Selects a value by its canonical label (e.g. from `SelectEvent::Confirm`).
    pub fn set_raw(&mut self, raw: impl Into<String>) {
        self.machine.set_raw(raw);
    }

    /// Selects a typed enum variant directly.
    pub fn select(&mut self, value: &E) {
        if let Some(opt) = self.options.iter().find(|opt| &opt.value == value) {
            let label = opt.label.clone();
            self.machine.set_raw(label);
        }
    }

    /// Applies a backend validation error, overriding any client verdict.
    pub fn apply_backend_error(&mut self, message: impl Into<String>) {
        self.machine.apply_backend_error(message);
    }

    /// Resets the baseline after confirmation.
    pub fn reset_baseline(&mut self, value: E) {
        let label = self
            .options
            .iter()
            .find(|opt| opt.value == value)
            .map_or_default(|opt| opt.label.clone());
        self.machine.reset_baseline(value, label);
    }

    /// Current raw label.
    #[must_use]
    pub fn raw(&self) -> &str {
        self.machine.raw()
    }

    /// Current parsed enum variant (preserved through domain-rule failures).
    #[must_use]
    pub fn parsed(&self) -> Option<&E> {
        self.machine.parsed()
    }

    /// Current field error.
    #[must_use]
    pub fn error(&self) -> Option<&FieldError> {
        self.machine.error()
    }

    /// Whether the selected value differs from its baseline.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.machine.is_dirty()
    }

    /// Whether the field is valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.machine.is_valid()
    }

    /// Index of the currently parsed value within `options`, if any.
    #[must_use]
    pub fn selected_index(&self) -> Option<usize> {
        let current = self.machine.parsed()?;
        self.options.iter().position(|opt| &opt.value == current)
    }
}

/// Entity-held substrate binding connecting a `gpui-component` [`InputState`]
/// to a parse-preserving [`TextField`].
pub struct TextFieldBinding {
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl TextFieldBinding {
    /// Creates an [`InputState`] initialized with `initial_value` and subscribes
    /// to [`InputEvent::Change`], forwarding raw edits to `on_change`.
    pub fn new<V: 'static>(
        initial_value: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<V>,
        mut on_change: impl FnMut(&mut V, String, &mut Context<V>) + 'static,
    ) -> Self {
        let initial = initial_value.into();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        let subscription = cx.subscribe(&input, move |view, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let raw = input.read(cx).value().to_string();
                on_change(view, raw, cx);
                cx.notify();
            }
        });
        Self {
            input,
            _subscription: subscription,
        }
    }

    /// Underlying `gpui-component` input entity for rendering with `Input::new`.
    #[must_use]
    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }
}

/// Entity-held substrate binding connecting a `gpui-component` [`SelectState`]
/// to a parse-preserving [`EnumSelectField`].
pub struct EnumSelectBinding {
    select: Entity<SelectState<SearchableVec<SharedString>>>,
    _subscription: Subscription,
}

impl EnumSelectBinding {
    /// Creates a [`SelectState`] populated with `labels` and `selected_index`,
    /// subscribing to [`SelectEvent::Confirm`] and forwarding the chosen label
    /// to `on_confirm`.
    pub fn new<V: 'static>(
        labels: Vec<SharedString>,
        selected_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<V>,
        mut on_confirm: impl FnMut(&mut V, Option<String>, &mut Context<V>) + 'static,
    ) -> Self {
        let delegate = SearchableVec::new(labels);
        let initial_index = selected_index.map(IndexPath::new);
        let select = cx.new(|cx| SelectState::new(delegate, initial_index, window, cx));
        let subscription = cx.subscribe(
            &select,
            move |view, _select, event: &SelectEvent<SearchableVec<SharedString>>, cx| {
                let SelectEvent::Confirm(value) = event;
                on_confirm(view, value.as_ref().map(ToString::to_string), cx);
                cx.notify();
            },
        );
        Self {
            select,
            _subscription: subscription,
        }
    }

    /// Underlying `gpui-component` select entity for rendering with `Select::new`.
    #[must_use]
    pub fn select(&self) -> &Entity<SelectState<SearchableVec<SharedString>>> {
        &self.select
    }
}
