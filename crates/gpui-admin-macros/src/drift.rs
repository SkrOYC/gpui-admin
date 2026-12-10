//! Shared schema-drift engine (GA-F003 & GA-F005).
//!
//! One logic, two reporters:
//! - Build-time (`gpui-admin-macros`): emits `syn::Error` with the exact span
//!   pointing at the stale declaration call site.
//! - Offline CLI (`gpui-admin check`): emits human or `--format json` reports
//!   with `file:line` and exit code 3.
//!
//! Operates strictly on `syn` AST tokens — never touches the filesystem.

use std::collections::BTreeSet;

use syn::parse::{Parse, ParseStream};
use syn::{
    Attribute, Block, Expr, ExprCall, ExprClosure, ExprMethodCall, ExprPath, File, Ident, Item,
    ItemConst, ItemEnum, ItemFn, ItemMod, ItemStruct, Lit, LitInt, LitStr, Meta, Stmt, Token,
    parenthesized,
};

/// Expected Snapshot format version (matches `gpui_admin_core::derived::SUPPORTED_SNAPSHOT_FORMAT`).
pub const EXPECTED_SNAPSHOT_FORMAT: u32 = 2;

/// Classification of a detected drift between a committed Snapshot and declarations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriftKind {
    /// Snapshot `SNAPSHOT_FORMAT` does not match the expected format version.
    IncompatibleSnapshotFormat,
    /// A declaration references a `<Record>Field::<Variant>` removed from the Snapshot.
    RemovedField,
    /// A declaration marks a field `required(true)` while the Snapshot marks it `nullable: true`.
    NullabilityContradiction,
    /// A declaration references a relation target key that is no longer in the Snapshot.
    MissingRelationTarget,
    /// A projection (`projection`/`columns`/`select`/`fields`) includes a vanished field.
    VanishedProjectionField,
}

impl DriftKind {
    /// Stable machine-readable code used by `--format json` and diagnostics.
    #[allow(dead_code)]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IncompatibleSnapshotFormat => "incompatible_snapshot_format",
            Self::RemovedField => "removed_field",
            Self::NullabilityContradiction => "nullability_contradiction",
            Self::MissingRelationTarget => "missing_relation_target",
            Self::VanishedProjectionField => "vanished_projection_field",
        }
    }
}

/// Snapshot truth for a single field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldTruth {
    /// Wire/column name (e.g. `"bio"`).
    pub name: String,
    /// Enum variant name (e.g. `"Bio"`).
    pub variant: String,
    /// Whether the Snapshot marks this field nullable.
    pub nullable: bool,
    /// Whether the Snapshot marks this field server-owned.
    pub server_owned: bool,
}

/// Snapshot truth for a single relation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationTruth {
    /// Source field variant name.
    pub via_variant: String,
    /// Target resource key (e.g. `"orgs"`).
    pub target_key: String,
    /// Whether this relation targets its own resource.
    pub self_ref: bool,
}

/// Snapshot truth for a single resource module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceTruth {
    /// Resource key (e.g. `"users"`).
    pub key: String,
    /// Snapshot module name (e.g. `"user"`).
    pub mod_name: String,
    /// Record struct name (e.g. `"User"`).
    pub record_name: String,
    /// Field enum name (e.g. `"UserField"`).
    pub field_enum: String,
    /// Canonical fields from `FIELDS`.
    pub fields: Vec<FieldTruth>,
    /// Canonical relations from `RELATIONS`.
    pub relations: Vec<RelationTruth>,
}

impl ResourceTruth {
    fn find_variant(&self, variant: &str) -> Option<&FieldTruth> {
        self.fields.iter().find(|f| f.variant == variant)
    }

    fn available_variants_summary(&self) -> String {
        self.fields
            .iter()
            .map(|f| f.variant.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Complete Snapshot truth extracted from a committed Snapshot module/file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotTruth {
    /// Value of `const SNAPSHOT_FORMAT: u32`, if present.
    pub format: Option<u32>,
    /// Resources declared in the Snapshot.
    pub resources: Vec<ResourceTruth>,
    /// Explicit known target resource keys (union of resource keys + any declared targets).
    pub known_targets: BTreeSet<String>,
}

impl SnapshotTruth {
    /// Returns the resource matching a `<Record>Field` enum identifier.
    pub fn resource_by_field_enum(&self, enum_name: &str) -> Option<&ResourceTruth> {
        self.resources.iter().find(|r| r.field_enum == enum_name)
    }

    /// Returns all known target keys formatted for diagnostics.
    pub fn known_targets_summary(&self) -> String {
        if self.known_targets.is_empty() {
            return "(none)".to_owned();
        }
        self.known_targets
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn register_resource(&mut self, resource: ResourceTruth) {
        self.known_targets.insert(resource.key.clone());
        self.known_targets.insert(resource.mod_name.clone());
        self.resources.push(resource);
    }
}

/// A single drift finding carrying both structured data and a spanned `syn::Error`.
#[allow(dead_code)]
#[derive(Debug)]
pub struct DriftFinding {
    /// Drift classification.
    pub kind: DriftKind,
    /// Affected resource key (or `"<snapshot>"` for top-level format drift).
    pub resource: String,
    /// Offending field or relation target name.
    pub subject: String,
    /// Human-readable diagnostic naming the stale declaration and both truths.
    pub message: String,
    /// Search token used by offline reporters when `span-locations` is unavailable.
    pub needle: String,
    /// Spanned compile error pointing at the exact AST node.
    pub error: syn::Error,
}

impl DriftFinding {
    fn at_node<T: quote::ToTokens>(
        node: &T,
        kind: DriftKind,
        resource: impl Into<String>,
        subject: impl Into<String>,
        needle: impl Into<String>,
        message: String,
    ) -> Self {
        let error = syn::Error::new_spanned(node, &message);
        Self {
            kind,
            resource: resource.into(),
            subject: subject.into(),
            message,
            needle: needle.into(),
            error,
        }
    }
}

/// Extracts `SnapshotTruth` from a parsed `syn::File` (used by `gpui-admin check`).
#[allow(dead_code)]
pub fn extract_snapshot_truth_from_file(file: &File) -> SnapshotTruth {
    extract_snapshot_truth_from_items(&file.items)
}

/// Extracts `SnapshotTruth` from a slice of `syn::Item`s (used by both proc-macro and CLI).
pub fn extract_snapshot_truth_from_items(items: &[Item]) -> SnapshotTruth {
    let mut truth = SnapshotTruth::default();
    collect_truth_from_items(items, &mut truth);
    truth
}

fn collect_truth_from_items(items: &[Item], truth: &mut SnapshotTruth) {
    for item in items {
        match item {
            Item::Const(c) if c.ident == "SNAPSHOT_FORMAT" => {
                if let Some(v) = parse_u32_expr(&c.expr) {
                    truth.format = Some(v);
                }
            }
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    if let Some(res) = try_extract_resource_truth(m, inner) {
                        truth.register_resource(res);
                    } else {
                        collect_truth_from_items(inner, truth);
                    }
                }
            }
            _ => {}
        }
    }
}

fn try_extract_resource_truth(module: &ItemMod, items: &[Item]) -> Option<ResourceTruth> {
    let mut record_struct: Option<&ItemStruct> = None;
    let mut candidate_field_enums: Vec<&ItemEnum> = Vec::new();
    let mut fields_const: Option<&ItemConst> = None;
    let mut relations_const: Option<&ItemConst> = None;

    for item in items {
        match item {
            Item::Struct(s) => {
                let name = s.ident.to_string();
                if !matches!(
                    name.as_str(),
                    "FieldMeta" | "RelationMeta" | "JunctionMeta" | "InferredMeta"
                ) && record_struct.is_none()
                {
                    record_struct = Some(s);
                }
            }
            Item::Enum(e) => {
                if e.ident.to_string().ends_with("Field") {
                    candidate_field_enums.push(e);
                }
            }
            Item::Const(c) => match c.ident.to_string().as_str() {
                "FIELDS" => fields_const = Some(c),
                "RELATIONS" => relations_const = Some(c),
                _ => {}
            },
            _ => {}
        }
    }

    let record_struct = record_struct?;
    let expected_field_enum = format!("{}Field", record_struct.ident);
    let field_enum = candidate_field_enums
        .iter()
        .copied()
        .find(|e| e.ident == expected_field_enum)
        .or_else(|| candidate_field_enums.first().copied())?;
    let fields_const = fields_const?;

    let fields = parse_fields_truth(fields_const);
    let relations = relations_const.map_or_default(parse_relations_truth);

    let mod_raw = module.ident.to_string();
    let mod_name = mod_raw.strip_prefix("r#").unwrap_or(&mod_raw).to_owned();
    let key = extract_key_from_attrs(&module.attrs).unwrap_or_else(|| format!("{mod_name}s"));

    Some(ResourceTruth {
        key,
        mod_name,
        record_name: record_struct.ident.to_string(),
        field_enum: field_enum.ident.to_string(),
        fields,
        relations,
    })
}

fn extract_key_from_attrs(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if attr.path().is_ident("doc")
            && let Meta::NameValue(nv) = &attr.meta
            && let Expr::Lit(lit) = &nv.value
            && let Lit::Str(s) = &lit.lit
        {
            let text = s.value();
            if let Some(after) = text.split("key `").nth(1)
                && let Some(key) = after.split('`').next()
                && !key.is_empty()
            {
                return Some(key.to_owned());
            }
        }
        // Also support #[resource_snapshot(key = "...")] on the module.
        if attr
            .path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "resource_snapshot")
            && let Ok(nested) = attr
                .parse_args_with(syn::punctuated::Punctuated::<Meta, Token![,]>::parse_terminated)
        {
            for meta in nested {
                if let Meta::NameValue(nv) = meta
                    && nv.path.is_ident("key")
                    && let Expr::Lit(lit) = &nv.value
                    && let Lit::Str(s) = &lit.lit
                {
                    return Some(s.value());
                }
            }
        }
    }
    None
}

fn parse_u32_expr(expr: &Expr) -> Option<u32> {
    if let Expr::Lit(lit) = expr
        && let Lit::Int(i) = &lit.lit
    {
        return i.base10_parse::<u32>().ok();
    }
    None
}

fn parse_fields_truth(fields_const: &ItemConst) -> Vec<FieldTruth> {
    let array_elems = match fields_const.expr.as_ref() {
        Expr::Reference(r) => match r.expr.as_ref() {
            Expr::Array(a) => &a.elems,
            _ => return Vec::new(),
        },
        Expr::Array(a) => &a.elems,
        _ => return Vec::new(),
    };

    let mut out = Vec::new();
    for elem in array_elems {
        let Expr::Struct(st) = elem else { continue };
        let mut name = None;
        let mut variant = None;
        let mut nullable = false;
        let mut server_owned = false;

        for fv in &st.fields {
            let syn::Member::Named(ident) = &fv.member else {
                continue;
            };
            match ident.to_string().as_str() {
                "name" => name = extract_lit_str(&fv.expr),
                "field" => variant = extract_last_path_ident(&fv.expr),
                "nullable" => nullable = extract_lit_bool(&fv.expr).unwrap_or(false),
                "server_owned" => server_owned = extract_lit_bool(&fv.expr).unwrap_or(false),
                _ => {}
            }
        }
        if let (Some(name), Some(variant)) = (name, variant) {
            out.push(FieldTruth {
                name,
                variant,
                nullable,
                server_owned,
            });
        }
    }
    out
}

fn parse_relations_truth(relations_const: &ItemConst) -> Vec<RelationTruth> {
    let array_elems = match relations_const.expr.as_ref() {
        Expr::Reference(r) => match r.expr.as_ref() {
            Expr::Array(a) => &a.elems,
            _ => return Vec::new(),
        },
        Expr::Array(a) => &a.elems,
        _ => return Vec::new(),
    };

    let mut out = Vec::new();
    for elem in array_elems {
        let Expr::Struct(st) = elem else { continue };
        let mut via_variant = None;
        let mut target_key = None;
        let mut self_ref = false;

        for fv in &st.fields {
            let syn::Member::Named(ident) = &fv.member else {
                continue;
            };
            match ident.to_string().as_str() {
                "via" => via_variant = extract_last_path_ident(&fv.expr),
                "target_key" => target_key = extract_lit_str(&fv.expr),
                "self_ref" => self_ref = extract_lit_bool(&fv.expr).unwrap_or(false),
                _ => {}
            }
        }
        if let (Some(via_variant), Some(target_key)) = (via_variant, target_key) {
            out.push(RelationTruth {
                via_variant,
                target_key,
                self_ref,
            });
        }
    }
    out
}

fn extract_lit_str(expr: &Expr) -> Option<String> {
    if let Expr::Lit(lit) = expr
        && let Lit::Str(s) = &lit.lit
    {
        return Some(s.value());
    }
    None
}

fn extract_lit_bool(expr: &Expr) -> Option<bool> {
    if let Expr::Lit(lit) = expr
        && let Lit::Bool(b) = &lit.lit
    {
        return Some(b.value());
    }
    None
}

fn extract_last_path_ident(expr: &Expr) -> Option<String> {
    if let Expr::Path(p) = expr {
        return p.path.segments.last().map(|s| s.ident.to_string());
    }
    None
}

/// Checks a parsed declaration `syn::File` against `SnapshotTruth`.
#[allow(dead_code)]
pub fn check_file_against_snapshot(truth: &SnapshotTruth, file: &File) -> Vec<DriftFinding> {
    let mut findings = Vec::new();
    check_format_marker(truth, &file.items, &mut findings);
    check_items_against_snapshot(truth, &file.items, &mut findings);
    findings
}

/// Checks a Snapshot's own items for an incompatible or missing `SNAPSHOT_FORMAT` marker.
#[allow(dead_code)]
pub fn check_snapshot_format(
    truth: &SnapshotTruth,
    items: &[Item],
    findings: &mut Vec<DriftFinding>,
) {
    match truth.format {
        Some(found) if found != EXPECTED_SNAPSHOT_FORMAT => {
            check_format_marker(truth, items, findings);
        }
        Some(_) => {}
        None => {
            let msg = format!(
                "missing `SNAPSHOT_FORMAT` marker (expected {EXPECTED_SNAPSHOT_FORMAT}); re-run `gpui-admin introspect`"
            );
            if let Some(first) = items.first() {
                findings.push(DriftFinding::at_node(
                    first,
                    DriftKind::IncompatibleSnapshotFormat,
                    "<snapshot>",
                    "SNAPSHOT_FORMAT",
                    "pub",
                    msg,
                ));
            } else {
                findings.push(DriftFinding {
                    kind: DriftKind::IncompatibleSnapshotFormat,
                    resource: "<snapshot>".to_owned(),
                    subject: "SNAPSHOT_FORMAT".to_owned(),
                    needle: String::new(),
                    error: syn::Error::new_spanned(quote::quote! {}, &msg),
                    message: msg,
                });
            }
        }
    }
}

/// Checks a slice of declaration `syn::Item`s against `SnapshotTruth`.
pub fn check_items_against_snapshot(
    truth: &SnapshotTruth,
    items: &[Item],
    findings: &mut Vec<DriftFinding>,
) {
    let default_resource = truth.resources.first().map(|r| r.key.as_str());
    for item in items {
        check_item(truth, item, default_resource, findings);
    }
}

fn find_format_const(items: &[Item]) -> Option<&ItemConst> {
    for item in items {
        match item {
            Item::Const(c) if c.ident == "SNAPSHOT_FORMAT" => return Some(c),
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content
                    && let Some(found) = find_format_const(inner)
                {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn check_format_marker(truth: &SnapshotTruth, items: &[Item], findings: &mut Vec<DriftFinding>) {
    if let Some(found) = truth.format
        && found != EXPECTED_SNAPSHOT_FORMAT
    {
        let msg = format!(
            "incompatible snapshot format {found} (expected {EXPECTED_SNAPSHOT_FORMAT}); re-run `gpui-admin introspect`"
        );
        if let Some(c) = find_format_const(items) {
            findings.push(DriftFinding::at_node(
                c,
                DriftKind::IncompatibleSnapshotFormat,
                "<snapshot>",
                "SNAPSHOT_FORMAT",
                "SNAPSHOT_FORMAT",
                msg,
            ));
        }
    }
}

fn check_item(
    truth: &SnapshotTruth,
    item: &Item,
    default_resource: Option<&str>,
    findings: &mut Vec<DriftFinding>,
) {
    match item {
        Item::Fn(func) => {
            check_block(truth, &func.block, default_resource, findings);
        }
        Item::Const(c) => {
            if !matches!(
                c.ident.to_string().as_str(),
                "FIELDS" | "RELATIONS" | "SNAPSHOT_FORMAT" | "DERIVED_META"
            ) {
                check_expr(truth, &c.expr, default_resource, false, findings);
            }
        }
        Item::Static(s) => {
            check_expr(truth, &s.expr, default_resource, false, findings);
        }
        Item::Impl(imp) => {
            for impl_item in &imp.items {
                if let syn::ImplItem::Fn(f) = impl_item {
                    check_block(truth, &f.block, default_resource, findings);
                }
            }
        }
        Item::Mod(m) => {
            if let Some((_, inner)) = &m.content {
                // Skip raw Snapshot resource sub-modules when walking a combined module.
                let is_snapshot_mod = inner
                    .iter()
                    .any(|i| matches!(i, Item::Const(c) if c.ident == "FIELDS"));
                if !is_snapshot_mod {
                    for sub in inner {
                        check_item(truth, sub, default_resource, findings);
                    }
                }
            }
        }
        _ => {}
    }
}

fn check_block(
    truth: &SnapshotTruth,
    block: &Block,
    default_resource: Option<&str>,
    findings: &mut Vec<DriftFinding>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Local(local) => {
                if let Some(init) = &local.init {
                    check_expr(truth, &init.expr, default_resource, false, findings);
                    if let Some((_, diverge)) = &init.diverge {
                        check_expr(truth, diverge, default_resource, false, findings);
                    }
                }
            }
            Stmt::Item(item) => check_item(truth, item, default_resource, findings),
            Stmt::Expr(expr, _) => check_expr(truth, expr, default_resource, false, findings),
            Stmt::Macro(m) => check_macro_tokens(truth, &m.mac, default_resource, false, findings),
        }
    }
}

fn is_projection_method(name: &str) -> bool {
    matches!(
        name,
        "projection"
            | "columns"
            | "select"
            | "fields"
            | "only_fields"
            | "list_columns"
            | "detail_fields"
    )
}

fn is_relation_method(name: &str) -> bool {
    matches!(
        name,
        "relation"
            | "belongs_to"
            | "has_many"
            | "has_one"
            | "relation_target"
            | "target_resource"
            | "references"
    )
}

fn check_expr(
    truth: &SnapshotTruth,
    expr: &Expr,
    default_resource: Option<&str>,
    in_projection: bool,
    findings: &mut Vec<DriftFinding>,
) {
    match expr {
        Expr::MethodCall(mc) => {
            check_method_call(truth, mc, default_resource, in_projection, findings);
        }
        Expr::Call(call) => {
            check_call(truth, call, default_resource, in_projection, findings);
        }
        Expr::Path(path) => {
            check_field_path(truth, path, in_projection, findings);
        }
        Expr::Reference(r) => {
            check_expr(truth, &r.expr, default_resource, in_projection, findings);
        }
        Expr::Array(arr) => {
            for elem in &arr.elems {
                check_expr(truth, elem, default_resource, in_projection, findings);
            }
        }
        Expr::Tuple(t) => {
            for elem in &t.elems {
                check_expr(truth, elem, default_resource, in_projection, findings);
            }
        }
        Expr::Block(b) => check_block(truth, &b.block, default_resource, findings),
        Expr::Closure(cl) => check_expr(truth, &cl.body, default_resource, in_projection, findings),
        Expr::Paren(p) => check_expr(truth, &p.expr, default_resource, in_projection, findings),
        Expr::Group(g) => check_expr(truth, &g.expr, default_resource, in_projection, findings),
        Expr::If(i) => {
            check_expr(truth, &i.cond, default_resource, false, findings);
            check_block(truth, &i.then_branch, default_resource, findings);
            if let Some((_, else_branch)) = &i.else_branch {
                check_expr(truth, else_branch, default_resource, false, findings);
            }
        }
        Expr::Match(m) => {
            check_expr(truth, &m.expr, default_resource, false, findings);
            for arm in &m.arms {
                check_expr(truth, &arm.body, default_resource, false, findings);
            }
        }
        Expr::Struct(s) => {
            for fv in &s.fields {
                check_expr(truth, &fv.expr, default_resource, in_projection, findings);
            }
        }
        Expr::Macro(m) => {
            check_macro_tokens(truth, &m.mac, default_resource, in_projection, findings);
        }
        Expr::Return(r) => {
            if let Some(inner) = &r.expr {
                check_expr(truth, inner, default_resource, in_projection, findings);
            }
        }
        Expr::Try(t) => check_expr(truth, &t.expr, default_resource, in_projection, findings),
        Expr::Let(l) => check_expr(truth, &l.expr, default_resource, false, findings),
        Expr::Assign(a) => {
            check_expr(truth, &a.left, default_resource, false, findings);
            check_expr(truth, &a.right, default_resource, false, findings);
        }
        Expr::Binary(b) => {
            check_expr(truth, &b.left, default_resource, in_projection, findings);
            check_expr(truth, &b.right, default_resource, in_projection, findings);
        }
        Expr::Unary(u) => check_expr(truth, &u.expr, default_resource, in_projection, findings),
        Expr::Field(f) => check_expr(truth, &f.base, default_resource, in_projection, findings),
        Expr::Index(i) => {
            check_expr(truth, &i.expr, default_resource, in_projection, findings);
            check_expr(truth, &i.index, default_resource, false, findings);
        }
        Expr::ForLoop(fl) => {
            check_expr(truth, &fl.expr, default_resource, false, findings);
            check_block(truth, &fl.body, default_resource, findings);
        }
        Expr::While(w) => {
            check_expr(truth, &w.cond, default_resource, false, findings);
            check_block(truth, &w.body, default_resource, findings);
        }
        Expr::Loop(l) => check_block(truth, &l.body, default_resource, findings),
        _ => {}
    }
}

fn check_macro_tokens(
    truth: &SnapshotTruth,
    mac: &syn::Macro,
    default_resource: Option<&str>,
    in_projection: bool,
    findings: &mut Vec<DriftFinding>,
) {
    // Support `vec![UserField::Id, UserField::Ghost]` inside projections or builders.
    if let Ok(exprs) =
        mac.parse_body_with(syn::punctuated::Punctuated::<Expr, Token![,]>::parse_terminated)
    {
        for expr in exprs {
            check_expr(truth, &expr, default_resource, in_projection, findings);
        }
    }
}

fn check_call(
    truth: &SnapshotTruth,
    call: &ExprCall,
    default_resource: Option<&str>,
    in_projection: bool,
    findings: &mut Vec<DriftFinding>,
) {
    check_expr(truth, &call.func, default_resource, false, findings);
    let func_is_projection =
        extract_last_path_ident(&call.func).is_some_and(|name| is_projection_method(&name));
    let proj = in_projection || func_is_projection;
    for arg in &call.args {
        check_expr(truth, arg, default_resource, proj, findings);
    }
}

fn check_method_call(
    truth: &SnapshotTruth,
    mc: &ExprMethodCall,
    default_resource: Option<&str>,
    in_projection: bool,
    findings: &mut Vec<DriftFinding>,
) {
    let method = mc.method.to_string();

    // 1. Nullability contradiction:
    //    a) `Field::new(UserField::Bio).required(true)` / `...field(UserField::Bio).required(true)`
    //    b) `.required(UserField::Bio, true)`
    //    c) `.field(UserField::Bio, |f| f.required(true))`
    if method == "required" {
        if mc.args.len() == 1
            && extract_lit_bool(&mc.args[0]) == Some(true)
            && let Some((enum_name, variant)) = find_field_subject_in_receiver(&mc.receiver)
        {
            check_nullability_contradiction(truth, mc, &enum_name, &variant, findings);
        } else if mc.args.len() == 2
            && extract_lit_bool(&mc.args[1]) == Some(true)
            && let Some((enum_name, variant)) = extract_enum_variant(&mc.args[0])
        {
            check_nullability_contradiction(truth, mc, &enum_name, &variant, findings);
        }
    }

    if matches!(method.as_str(), "field" | "column")
        && mc.args.len() >= 2
        && let Some((enum_name, variant)) = extract_enum_variant(&mc.args[0])
        && let Expr::Closure(closure) = &mc.args[1]
    {
        check_closure_for_required_true(truth, closure, &enum_name, &variant, findings);
    }

    // 2. Relation target gone:
    if is_relation_method(&method) {
        check_relation_call(truth, mc, default_resource, findings);
    }

    // 3. Walk receiver and arguments (setting `in_projection` for projection calls).
    check_expr(
        truth,
        &mc.receiver,
        default_resource,
        in_projection,
        findings,
    );
    let arg_in_projection = in_projection || is_projection_method(&method);
    for arg in &mc.args {
        check_expr(truth, arg, default_resource, arg_in_projection, findings);
    }
}

fn check_closure_for_required_true(
    truth: &SnapshotTruth,
    closure: &ExprClosure,
    enum_name: &str,
    variant: &str,
    findings: &mut Vec<DriftFinding>,
) {
    find_required_true_in_expr(truth, &closure.body, enum_name, variant, findings);
}

fn find_required_true_in_expr(
    truth: &SnapshotTruth,
    expr: &Expr,
    enum_name: &str,
    variant: &str,
    findings: &mut Vec<DriftFinding>,
) {
    match expr {
        Expr::MethodCall(mc) => {
            if mc.method == "required"
                && mc.args.len() == 1
                && extract_lit_bool(&mc.args[0]) == Some(true)
            {
                check_nullability_contradiction(truth, mc, enum_name, variant, findings);
            }
            find_required_true_in_expr(truth, &mc.receiver, enum_name, variant, findings);
        }
        Expr::Block(b) => {
            for stmt in &b.block.stmts {
                if let Stmt::Expr(e, _) = stmt {
                    find_required_true_in_expr(truth, e, enum_name, variant, findings);
                }
            }
        }
        Expr::Paren(p) => find_required_true_in_expr(truth, &p.expr, enum_name, variant, findings),
        _ => {}
    }
}

fn find_field_subject_in_receiver(receiver: &Expr) -> Option<(String, String)> {
    match receiver {
        Expr::Call(call) => call.args.iter().find_map(extract_enum_variant),
        Expr::MethodCall(mc) => mc
            .args
            .iter()
            .find_map(extract_enum_variant)
            .or_else(|| find_field_subject_in_receiver(&mc.receiver)),
        Expr::Paren(p) => find_field_subject_in_receiver(&p.expr),
        _ => None,
    }
}

fn extract_enum_variant(expr: &Expr) -> Option<(String, String)> {
    let Expr::Path(p) = expr else { return None };
    let segs: Vec<&syn::PathSegment> = p.path.segments.iter().collect();
    if segs.len() < 2 {
        return None;
    }
    let enum_seg = segs[segs.len() - 2].ident.to_string();
    let var_seg = segs[segs.len() - 1].ident.to_string();
    if enum_seg.ends_with("Field") {
        Some((enum_seg, var_seg))
    } else {
        None
    }
}

fn check_nullability_contradiction(
    truth: &SnapshotTruth,
    node: &ExprMethodCall,
    enum_name: &str,
    variant: &str,
    findings: &mut Vec<DriftFinding>,
) {
    let Some(res) = truth.resource_by_field_enum(enum_name) else {
        return;
    };
    let Some(field) = res.find_variant(variant) else {
        return;
    };
    if field.nullable {
        let msg = format!(
            "drift (nullability contradiction): declaration marks `{enum_name}::{variant}` (`{}`) as `required(true)`, but Snapshot `{}` marks `{}` as nullable (`nullable: true`)",
            field.name, res.key, field.name
        );
        findings.push(DriftFinding::at_node(
            node,
            DriftKind::NullabilityContradiction,
            &res.key,
            &field.name,
            "required(true)",
            msg,
        ));
    }
}

fn check_relation_call(
    truth: &SnapshotTruth,
    mc: &ExprMethodCall,
    default_resource: Option<&str>,
    findings: &mut Vec<DriftFinding>,
) {
    if truth.known_targets.is_empty() {
        return;
    }
    let resource_key = default_resource.unwrap_or("<resource>");

    // Scaffolded declarations pass the target Record type via turbofish, e.g.
    // `.belongs_to::<Organization>(UserField::OrgId)`.
    if let Some(turbofish) = &mc.turbofish {
        for generic_arg in &turbofish.args {
            if let syn::GenericArgument::Type(syn::Type::Path(tp)) = generic_arg
                && let Some(seg) = tp.path.segments.last()
            {
                let target_type = seg.ident.to_string();
                let lower = target_type.to_ascii_lowercase();
                let known = truth.resources.iter().any(|r| r.record_name == target_type)
                    || truth.known_targets.contains(&target_type)
                    || truth.known_targets.contains(&lower);
                if !known {
                    let msg = format!(
                        "drift (relation target gone): declaration on resource `{resource_key}` references relation target `{target_type}`, which is not present in the Snapshot (known targets: {})",
                        truth.known_targets_summary()
                    );
                    findings.push(DriftFinding::at_node(
                        tp,
                        DriftKind::MissingRelationTarget,
                        resource_key,
                        &target_type,
                        format!("::<{target_type}>"),
                        msg,
                    ));
                }
            }
        }
    }

    // Target key may also be a string literal argument (e.g. `.relation("org", "orgs")` or `.belongs_to("orgs")`).
    let target_arg = mc
        .args
        .iter()
        .rev()
        .find_map(|arg| extract_lit_str(arg).map(|s| (arg, s)));
    let Some((arg_expr, target_key)) = target_arg else {
        return;
    };
    if !truth.known_targets.contains(&target_key) {
        let msg = format!(
            "drift (relation target gone): declaration on resource `{resource_key}` references relation target `{target_key}`, which is not present in the Snapshot (known targets: {})",
            truth.known_targets_summary()
        );
        findings.push(DriftFinding::at_node(
            arg_expr,
            DriftKind::MissingRelationTarget,
            resource_key,
            &target_key,
            format!("\"{target_key}\""),
            msg,
        ));
    }
}

fn check_field_path(
    truth: &SnapshotTruth,
    path: &ExprPath,
    in_projection: bool,
    findings: &mut Vec<DriftFinding>,
) {
    let segs: Vec<&syn::PathSegment> = path.path.segments.iter().collect();
    if segs.len() < 2 {
        return;
    }
    let enum_name = segs[segs.len() - 2].ident.to_string();
    let variant = segs[segs.len() - 1].ident.to_string();
    if !enum_name.ends_with("Field") || variant == "ALL" || variant == "COUNT" {
        return;
    }
    let Some(res) = truth.resource_by_field_enum(&enum_name) else {
        return;
    };
    if res.find_variant(&variant).is_some() {
        return;
    }

    let (kind, msg) = if in_projection {
        (
            DriftKind::VanishedProjectionField,
            format!(
                "drift (vanished projection field): projection on resource `{}` references `{enum_name}::{variant}`, which no longer exists in the Snapshot (available: {})",
                res.key,
                res.available_variants_summary()
            ),
        )
    } else {
        (
            DriftKind::RemovedField,
            format!(
                "drift (removed field): declaration on resource `{}` references `{enum_name}::{variant}`, which was removed from the Snapshot (available: {})",
                res.key,
                res.available_variants_summary()
            ),
        )
    };
    findings.push(DriftFinding::at_node(
        path,
        kind,
        &res.key,
        format!("{enum_name}::{variant}"),
        format!("{enum_name}::{variant}"),
        msg,
    ));
}

// ---------------------------------------------------------------------------
// Attribute parser & expansion for `#[gpui_admin_macros::check_drift(...)]`
// ---------------------------------------------------------------------------

/// Parsed arguments for `#[check_drift(...)]`.
#[derive(Default)]
pub struct CheckDriftArgs {
    /// Inline Snapshot truth declared directly in the attribute, if any.
    pub truth: Option<SnapshotTruth>,
}

fn parse_fields_arg(input: ParseStream<'_>) -> syn::Result<Vec<FieldTruth>> {
    let content;
    parenthesized!(content in input);
    let mut fields = Vec::new();
    while !content.is_empty() {
        let variant: Ident = content.parse()?;
        let mut nullable = false;
        let mut name = variant.to_string().to_lowercase();
        if content.peek(Token![:]) {
            let _: Token![:] = content.parse()?;
            let flag: Ident = content.parse()?;
            match flag.to_string().as_str() {
                "nullable" => nullable = true,
                "non_null" | "required" => nullable = false,
                other => {
                    return Err(syn::Error::new(
                        flag.span(),
                        format!("expected `nullable` or `non_null`, found `{other}`"),
                    ));
                }
            }
        }
        if content.peek(Token![=]) {
            let _: Token![=] = content.parse()?;
            let wire: LitStr = content.parse()?;
            name = wire.value();
        }
        fields.push(FieldTruth {
            name,
            variant: variant.to_string(),
            nullable,
            server_owned: false,
        });
        if content.peek(Token![,]) {
            let _: Token![,] = content.parse()?;
        }
    }
    Ok(fields)
}

impl Parse for CheckDriftArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self::default());
        }

        let mut resource_key = String::new();
        let mut field_enum = String::new();
        let mut fields = Vec::new();
        let mut targets = BTreeSet::new();
        let mut format = Some(EXPECTED_SNAPSHOT_FORMAT);

        while !input.is_empty() {
            let key: Ident = input.parse()?;
            match key.to_string().as_str() {
                "resource" => {
                    let _: Token![=] = input.parse()?;
                    let lit: LitStr = input.parse()?;
                    resource_key = lit.value();
                }
                "field_enum" => {
                    let _: Token![=] = input.parse()?;
                    let ident: Ident = input.parse()?;
                    field_enum = ident.to_string();
                }
                "format" => {
                    let _: Token![=] = input.parse()?;
                    let lit: LitInt = input.parse()?;
                    format = Some(lit.base10_parse::<u32>()?);
                }
                "fields" => fields.extend(parse_fields_arg(input)?),
                "targets" => {
                    let content;
                    parenthesized!(content in input);
                    while !content.is_empty() {
                        let lit: LitStr = content.parse()?;
                        targets.insert(lit.value());
                        if content.peek(Token![,]) {
                            let _: Token![,] = content.parse()?;
                        }
                    }
                }
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!(
                            "unknown #[check_drift] argument `{other}`; expected `resource`, `field_enum`, `fields(...)`, `targets(...)`, or `format`"
                        ),
                    ));
                }
            }
            if input.peek(Token![,]) {
                let _: Token![,] = input.parse()?;
            }
        }

        let mut truth = SnapshotTruth {
            format,
            resources: Vec::new(),
            known_targets: targets,
        };
        if !resource_key.is_empty() && !field_enum.is_empty() {
            let record_name = field_enum
                .strip_suffix("Field")
                .unwrap_or(&field_enum)
                .to_owned();
            let mod_name = record_name.to_lowercase();
            truth.register_resource(ResourceTruth {
                key: resource_key,
                mod_name,
                record_name,
                field_enum,
                fields,
                relations: Vec::new(),
            });
        }
        Ok(Self { truth: Some(truth) })
    }
}

/// Validates an item annotated with `#[gpui_admin_macros::check_drift(...)]`.
///
/// Returns the first spanned `syn::Error` pointing at the exact stale declaration
/// when drift is found; otherwise returns `Ok(())`.
#[allow(dead_code)]
pub fn validate_check_drift(args: &CheckDriftArgs, item: &Item) -> syn::Result<()> {
    let mut findings = Vec::new();
    match item {
        Item::Mod(m) => {
            if let Some((_, inner)) = &m.content {
                if let Some(t) = &args.truth {
                    check_format_marker(t, inner, &mut findings);
                    check_items_against_snapshot(t, inner, &mut findings);
                } else {
                    let truth = extract_snapshot_truth_from_items(inner);
                    check_snapshot_format(&truth, inner, &mut findings);
                    check_items_against_snapshot(&truth, inner, &mut findings);
                }
            }
        }
        Item::Fn(func) => {
            if let Some(truth) = &args.truth {
                check_item_fn_against_truth(truth, func, &mut findings);
            } else {
                return Err(syn::Error::new(
                    func.sig.ident.span(),
                    "#[check_drift] on a function requires explicit Snapshot truth arguments (`resource = \"...\", field_enum = ..., fields(...)`)",
                ));
            }
        }
        other => {
            return Err(syn::Error::new_spanned(
                other,
                "#[check_drift] is only supported on `mod` or `fn` items",
            ));
        }
    }

    if let Some(first) = findings.into_iter().next() {
        return Err(first.error);
    }

    Ok(())
}

#[allow(dead_code)]
fn check_item_fn_against_truth(
    truth: &SnapshotTruth,
    func: &ItemFn,
    findings: &mut Vec<DriftFinding>,
) {
    let default_resource = truth.resources.first().map(|r| r.key.as_str());
    check_block(truth, &func.block, default_resource, findings);
}
