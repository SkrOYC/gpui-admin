//! Canonical builder declaration emitter (`prettyplease`-formatted).
//!
//! Materializes every inferred default as explicit code (CAP-103) and surfaces
//! weak-truth markers, junction candidates, and self-references as `// REVIEW`
//! comments for Adopter inspection.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use anyhow::{Context, Result};
use quote::{format_ident, quote};

use crate::snapshot::model::{Aspect, FieldKind, singular, snake};

use super::parse::{ParsedField, ParsedResource, ParsedSnapshot};

/// Maximum columns included in the materialized default List projection.
const MAX_LIST_COLUMNS: usize = 6;

/// Renders one Adopter-owned declaration file for `resource`.
pub(crate) fn emit_resource(
    snapshot: &ParsedSnapshot,
    resource: &ParsedResource,
) -> Result<String> {
    let mod_ident = rust_ident(&resource.module_name);
    let record_ident = format_ident!("{}", resource.record_name);
    let field_enum_ident = format_ident!("{}", resource.field_enum_name);
    let fn_ident = rust_ident(&snake(&resource.key));

    let (singular_label, plural_label) = resource_labels(&resource.key);
    let binding = snapshot.binding.as_str();

    let relation_fields: Vec<&str> = resource.relations.iter().map(|r| r.via.as_str()).collect();

    // Resolve `belongs_to` targets present in this Snapshot; collect external imports.
    let mut external_imports: BTreeMap<String, String> = BTreeMap::new();
    let mut resolved_relations = Vec::new();
    let mut unresolved_relations = Vec::new();
    for rel in &resource.relations {
        if let Some(target) = snapshot
            .resources
            .iter()
            .find(|candidate| candidate.key == rel.target_key)
        {
            if target.key != resource.key {
                external_imports
                    .entry(target.module_name.clone())
                    .or_insert_with(|| target.record_name.clone());
            }
            resolved_relations.push((rel, target));
        } else {
            unresolved_relations.push(rel);
        }
    }

    let field_calls = build_field_calls(resource, &field_enum_ident, &relation_fields);
    let relation_calls: Vec<_> = resolved_relations
        .iter()
        .map(|(rel, target)| {
            let target_ident = format_ident!("{}", target.record_name);
            let via_ident = format_ident!("{}", rel.via);
            quote! {
                .belongs_to::<#target_ident>(#field_enum_ident::#via_ident)
            }
        })
        .collect();

    let (view_calls, has_default_sort, no_editable_fields) =
        build_view_calls(resource, &field_enum_ident, &relation_fields);

    let sort_import = has_default_sort.then(|| {
        quote!(
            use gpui_admin_core::provider::SortDir;
        )
    });
    let resource_import = if resource.fields.is_empty() {
        quote!(
            use gpui_admin_core::resource::{ResourceDecl, resource};
        )
    } else {
        quote!(
            use gpui_admin_core::resource::{ResourceDecl, Widget, resource};
        )
    };
    let target_imports: Vec<_> = external_imports
        .iter()
        .map(|(target_mod, target_record)| {
            let t_mod = rust_ident(target_mod);
            let t_rec = format_ident!("{target_record}");
            quote!(use crate::schema::#t_mod::#t_rec;)
        })
        .collect();

    let tokens = quote! {
        use std::time::Duration;

        #sort_import
        #resource_import

        #(#target_imports)*
        use crate::schema::#mod_ident::{#record_ident, #field_enum_ident};

        pub fn #fn_ident() -> ResourceDecl<#record_ident> {
            resource::<#record_ident>()
                .label(#singular_label, #plural_label)
                .provider(#binding)
                .undo_window(Duration::from_secs(5))
                #field_calls
                #(#relation_calls)*
                #view_calls
                .build()
        }
    };

    let syn_file: syn::File =
        syn::parse2(tokens).context("internal error: generated builder tokens did not parse")?;
    let formatted = prettyplease::unparse(&syn_file);

    let with_reviews = inject_field_reviews(&formatted, resource);
    let header = file_header(resource, &unresolved_relations, no_editable_fields);

    Ok(format!("{header}{with_reviews}"))
}

fn build_field_calls(
    resource: &ParsedResource,
    field_enum_ident: &syn::Ident,
    relation_fields: &[&str],
) -> impl quote::ToTokens {
    let calls: Vec<_> = resource
        .fields
        .iter()
        .map(|field| {
            let variant = format_ident!("{}", field.variant);
            let label = human_label(&field.name);
            let is_relation = relation_fields.contains(&field.variant.as_str());
            let widget_name = infer_widget(field, is_relation);
            let widget_ident = format_ident!("{widget_name}");
            let required = !field.nullable;
            let filterable = is_filterable(field, widget_name).then(|| quote!(.filterable()));
            let sortable = is_sortable(field, widget_name).then(|| quote!(.sortable()));
            quote! {
                .field(#field_enum_ident::#variant, |f| {
                    f.label(#label)
                        .widget(Widget::#widget_ident)
                        .required(#required)
                        #filterable
                        #sortable
                })
            }
        })
        .collect();
    quote!(#(#calls)*)
}

fn build_view_calls(
    resource: &ParsedResource,
    field_enum_ident: &syn::Ident,
    relation_fields: &[&str],
) -> (impl quote::ToTokens, bool, bool) {
    let list_fields = list_projection(resource, relation_fields);
    let list_field_tokens: Vec<_> = list_fields
        .iter()
        .map(|f| {
            let variant = format_ident!("{}", f.variant);
            quote!(#field_enum_ident::#variant)
        })
        .collect();

    let sort_field = default_sort(resource, relation_fields);
    let sort_call = sort_field.map(|f| {
        let variant = format_ident!("{}", f.variant);
        quote!(.default_sort(#field_enum_ident::#variant, SortDir::Asc))
    });

    let show_field_tokens: Vec<_> = resource
        .fields
        .iter()
        .map(|f| {
            let variant = format_ident!("{}", f.variant);
            quote!(#field_enum_ident::#variant)
        })
        .collect();

    let form_fields = form_projection(resource);
    let form_field_tokens: Vec<_> = form_fields
        .iter()
        .map(|f| {
            let variant = format_ident!("{}", f.variant);
            quote!(#field_enum_ident::#variant)
        })
        .collect();
    let no_editable_fields = form_field_tokens.is_empty();
    let create_and_edit_calls = if no_editable_fields {
        quote!()
    } else {
        quote! {
            .create(|f| f.projection([#(#form_field_tokens),*]))
            .edit(|f| f.projection([#(#form_field_tokens),*]))
        }
    };

    let tokens = quote! {
        .list(|l| {
            l.projection([#(#list_field_tokens),*])
                #sort_call
                .page_hint(50)
        })
        .show([#(#show_field_tokens),*])
        #create_and_edit_calls
    };
    (tokens, sort_field.is_some(), no_editable_fields)
}

fn file_header(
    resource: &ParsedResource,
    unresolved_relations: &[&super::parse::ParsedRelation],
    no_editable_fields: bool,
) -> String {
    let mut out = format!(
        "//! Admin declaration for `{}` (scaffolded from Schema Snapshot; Adopter-owned).\n",
        resource.key
    );

    let mut advisories = Vec::new();
    for junction in &resource.junctions {
        advisories.push(format!(
            "// REVIEW (junction candidate): `{}` links `{}` (`{}`) and `{}` (`{}`); \
             wire `.many_to_many::<...>(...)` on the two sides if this is a pure junction.",
            junction.key,
            junction.side_a.0,
            junction.side_a.1,
            junction.side_b.0,
            junction.side_b.1
        ));
    }
    for rel in &resource.relations {
        if rel.self_ref {
            advisories.push(format!(
                "// REVIEW (self-reference): `{}` references `{}` itself (hierarchy cue).",
                rel.via, resource.key
            ));
        }
    }
    for rel in unresolved_relations {
        advisories.push(format!(
            "// REVIEW (unresolved relation): `{}` targets `{}` which is absent from this Snapshot; \
             add `.belongs_to::<Target>(...)` once registered.",
            rel.via, rel.target_key
        ));
    }
    if no_editable_fields {
        advisories.push(
            "// REVIEW: all fields are server-owned; add `.create(...)` / `.edit(...)` if manual entry is needed."
                .to_owned(),
        );
    }

    if !advisories.is_empty() {
        out.push('\n');
        for line in advisories {
            let _ = writeln!(out, "{line}");
        }
    }

    out.push('\n');
    out
}

/// Inserts `// REVIEW (weak truth): ...` comments immediately above each
/// corresponding `.field(<FieldEnum>::<Variant>, ...)` call in `formatted`.
fn inject_field_reviews(formatted: &str, resource: &ParsedResource) -> String {
    if resource.inferred.is_empty() {
        return formatted.to_owned();
    }

    let mut by_variant: BTreeMap<&str, Vec<Aspect>> = BTreeMap::new();
    for marker in &resource.inferred {
        by_variant
            .entry(marker.field.as_str())
            .or_default()
            .push(marker.aspect);
    }

    let enum_prefix = format!("{}::", resource.field_enum_name);
    let lines: Vec<&str> = formatted.lines().collect();
    let mut out = String::with_capacity(formatted.len() + resource.inferred.len() * 64);

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let variant = if let Some(rest) = trimmed.strip_prefix(".field(") {
            if rest.is_empty() {
                lines
                    .get(idx + 1)
                    .and_then(|next| next.trim_start().strip_prefix(&enum_prefix))
                    .and_then(|s| s.split(',').next())
            } else {
                rest.strip_prefix(&enum_prefix)
                    .and_then(|s| s.split(',').next())
            }
        } else {
            None
        };

        if let Some(variant) = variant
            && let Some(aspects) = by_variant.get(variant)
        {
            let indent = &line[..line.len() - trimmed.len()];
            let notes: Vec<&str> = aspects.iter().map(|a| aspect_note(*a)).collect();
            let _ = writeln!(out, "{indent}// REVIEW (weak truth): {}", notes.join("; "));
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn aspect_note(aspect: Aspect) -> &'static str {
    match aspect {
        Aspect::Nullable => "nullability unstated (captured as optional; verify required())",
        Aspect::Unique => "uniqueness unstated (captured as non-unique)",
        Aspect::Relation => {
            "reference-shaped field with no stated relation (add .belongs_to if applicable)"
        }
        Aspect::Kind => "scalar format unstated (widest exact kind chosen; verify widget())",
    }
}

fn resource_labels(key: &str) -> (String, String) {
    (human_label(&singular(key)), human_label(key))
}

/// Converts a `snake_case` (or separator-delimited) name into Title Case words.
fn human_label(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn infer_widget(field: &ParsedField, is_relation: bool) -> &'static str {
    if is_relation {
        return "RelationSelect";
    }
    match field.kind {
        FieldKind::Bool => "Switch",
        FieldKind::I32 | FieldKind::I64 | FieldKind::F64 => "Number",
        FieldKind::Decimal => "DecimalNumber",
        FieldKind::Date => "Date",
        FieldKind::Time => "Time",
        FieldKind::TimestampNaive | FieldKind::TimestampAware => "DateTime",
        FieldKind::Enum => "EnumSelect",
        FieldKind::Json => "TextArea",
        FieldKind::Uuid => "Text",
        FieldKind::Text => text_widget_from_name(&field.name),
    }
}

fn text_widget_from_name(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower == "email" || lower.ends_with("_email") {
        "Email"
    } else if lower == "url" || lower.ends_with("_url") || lower == "website" {
        "Url"
    } else if lower == "password" || lower.ends_with("_password") {
        "Password"
    } else if matches!(
        lower.as_str(),
        "body" | "description" | "notes" | "bio" | "content"
    ) {
        "TextArea"
    } else {
        "Text"
    }
}

fn is_filterable(field: &ParsedField, widget: &str) -> bool {
    !matches!(field.kind, FieldKind::Json) && !matches!(widget, "TextArea" | "Password")
}

fn is_sortable(field: &ParsedField, widget: &str) -> bool {
    !matches!(field.kind, FieldKind::Json | FieldKind::Uuid)
        && !matches!(widget, "TextArea" | "Password" | "RelationSelect")
}

fn list_projection<'a>(
    resource: &'a ParsedResource,
    relation_fields: &[&str],
) -> Vec<&'a ParsedField> {
    let preferred: Vec<&ParsedField> = resource
        .fields
        .iter()
        .filter(|f| {
            let is_rel = relation_fields.contains(&f.variant.as_str());
            let widget = infer_widget(f, is_rel);
            !f.server_owned && !matches!(f.kind, FieldKind::Json) && widget != "TextArea"
        })
        .take(MAX_LIST_COLUMNS)
        .collect();
    if preferred.is_empty() {
        resource.fields.iter().take(MAX_LIST_COLUMNS).collect()
    } else {
        preferred
    }
}

fn default_sort<'a>(
    resource: &'a ParsedResource,
    relation_fields: &[&str],
) -> Option<&'a ParsedField> {
    let sortable_non_server = resource.fields.iter().find(|f| {
        let is_rel = relation_fields.contains(&f.variant.as_str());
        let widget = infer_widget(f, is_rel);
        !f.server_owned && is_sortable(f, widget)
    });
    if sortable_non_server.is_some() {
        return sortable_non_server;
    }
    let any_sortable = resource.fields.iter().find(|f| {
        let is_rel = relation_fields.contains(&f.variant.as_str());
        let widget = infer_widget(f, is_rel);
        is_sortable(f, widget)
    });
    any_sortable.or_else(|| resource.fields.first())
}

fn form_projection(resource: &ParsedResource) -> Vec<&ParsedField> {
    resource.fields.iter().filter(|f| !f.server_owned).collect()
}

fn rust_ident(name: &str) -> syn::Ident {
    const KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod",
        "move", "mut", "pub", "ref", "return", "static", "struct", "trait", "true", "type",
        "unsafe", "use", "where", "while", "abstract", "become", "box", "do", "final", "macro",
        "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
    ];
    let clean = snake(name);
    let clean = match clean.chars().next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => clean,
        _ => format!("r_{clean}"),
    };
    if KEYWORDS.contains(&clean.as_str()) {
        format_ident!("r#{clean}")
    } else {
        format_ident!("{clean}")
    }
}
