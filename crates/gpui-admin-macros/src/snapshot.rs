//! Token-only derivation engine over committed format-2 Schema Snapshots (B4, ADR-001).
//!
//! This module never reads the filesystem. Every derived `FieldIdent`,
//! `Resource`, `Create<Record>`, Snapshot namespace marker, `FieldSet` width
//! assertion, and `DerivedResource` registration glue is synthesized purely
//! from the token stream of the committed Snapshot module.
//!
//! The emitted `Namespace` item lives beside the resource submodules, so
//! every Resource in one `#[snapshot]` expansion shares one namespace type.
//! For several separately expanded `#[resource_snapshot]` modules belonging
//! to the same non-default Snapshot, pass the same
//! `namespace = path/to/Namespace` item to each expansion.
//!
//! Every macro-generated struct carrying serde derives (the `Create<Record>`
//! payload) also carries `#[serde(crate = "<core>::derived::serde")]`, so
//! adopters depending only on the facade — with no direct `serde` dependency
//! — compile cleanly: `serde_derive` otherwise emits `extern crate serde`.

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::{
    Attribute, Expr, ExprArray, ExprStruct, Fields, Ident, Item, ItemConst, ItemEnum, ItemMod,
    ItemStruct, Lit, LitInt, LitStr, Meta, Path, Token, Type,
};

/// Current format marker accepted by derivation.
pub(crate) const SUPPORTED_SNAPSHOT_FORMAT: u32 = 2;

/// Maximum field count matching `FieldSet<F>`'s `u128` bitmask.
pub(crate) const MAX_FIELDSET_WIDTH: usize = 128;

/// Parsed attributes for `#[resource_snapshot(...)]`.
#[derive(Default)]
pub(crate) struct ResourceSnapshotArgs {
    pub(crate) format: Option<(u32, Span)>,
    pub(crate) key: Option<String>,
    pub(crate) resource: Option<Ident>,
    pub(crate) binding: Option<String>,
    pub(crate) namespace: Option<Path>,
    pub(crate) core_path: Option<Path>,
}

impl Parse for ResourceSnapshotArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut args = Self::default();
        while !input.is_empty() {
            let ident: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            match ident.to_string().as_str() {
                "format" => {
                    let lit: LitInt = input.parse()?;
                    let value = lit.base10_parse::<u32>()?;
                    args.format = Some((value, lit.span()));
                }
                "key" => {
                    let lit: LitStr = input.parse()?;
                    args.key = Some(lit.value());
                }
                "resource" => {
                    let res_ident: Ident = input.parse()?;
                    args.resource = Some(res_ident);
                }
                "binding" => {
                    let lit: LitStr = input.parse()?;
                    args.binding = Some(lit.value());
                }
                "namespace" => {
                    let path: Path = input.parse()?;
                    args.namespace = Some(path);
                }
                "core" => {
                    let path: Path = input.parse()?;
                    args.core_path = Some(path);
                }
                other => {
                    return Err(syn::Error::new(
                        ident.span(),
                        format!(
                            "unknown `resource_snapshot` argument `{other}`; expected one of: format, key, resource, binding, namespace, core"
                        ),
                    ));
                }
            }
            if !input.is_empty() {
                let _comma: Token![,] = input.parse()?;
            }
        }
        Ok(args)
    }
}

/// Parsed attributes for `#[snapshot(...)]`.
#[derive(Default)]
pub(crate) struct SnapshotArgs {
    pub(crate) binding: Option<String>,
    pub(crate) core_path: Option<Path>,
}

impl Parse for SnapshotArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut args = Self::default();
        while !input.is_empty() {
            let ident: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            match ident.to_string().as_str() {
                "binding" => {
                    let lit: LitStr = input.parse()?;
                    args.binding = Some(lit.value());
                }
                "core" => {
                    let path: Path = input.parse()?;
                    args.core_path = Some(path);
                }
                other => {
                    return Err(syn::Error::new(
                        ident.span(),
                        format!(
                            "unknown `snapshot` argument `{other}`; expected one of: binding, core"
                        ),
                    ));
                }
            }
            if !input.is_empty() {
                let _comma: Token![,] = input.parse()?;
            }
        }
        Ok(args)
    }
}

#[derive(Clone, Debug)]
struct ParsedFieldMeta {
    variant: Ident,
    name: String,
    nullable: bool,
    server_owned: bool,
    unique: bool,
    kind: String,
}

#[derive(Clone, Debug)]
struct ParsedRelationMeta {
    via_variant: String,
    target_key: String,
    self_ref: bool,
}

fn namespace_marker_items(binding: &str, core_path: &Path) -> TokenStream {
    if binding == "default" {
        quote! {
            /// Snapshot namespace marker for the default Provider Binding.
            pub type Namespace = #core_path::derived::DefaultNamespace;
        }
    } else {
        quote! {
            /// Snapshot namespace marker for this Snapshot's Provider Binding.
            #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
            pub struct Namespace;

            impl #core_path::derived::SnapshotNamespace for Namespace {
                const BINDING: &'static str = #binding;
            }
        }
    }
}

/// Expands `#[snapshot]` over a top-level Snapshot module containing
/// `SNAPSHOT_FORMAT` and one or more inline Resource submodules.
pub(crate) fn expand_snapshot(args: SnapshotArgs, mut module: ItemMod) -> syn::Result<TokenStream> {
    let mod_span = module.ident.span();
    let Some((_, ref mut items)) = module.content else {
        return Err(syn::Error::new(
            mod_span,
            "`#[snapshot]` requires an inline module body (`pub mod schema { ... }`); proc-macros never read files at expansion time (ADR-001)",
        ));
    };

    check_format_const(items, mod_span)?;

    let binding = args.binding.unwrap_or_else(|| "default".to_owned());
    let core_path = args
        .core_path
        .unwrap_or_else(|| syn::parse_quote!(::gpui_admin_core));
    let namespace_type = quote!(super::Namespace);
    let no_local_namespace_items = TokenStream::new();

    for item in items.iter_mut() {
        if let Item::Mod(submod) = item
            && submod.content.is_some()
        {
            expand_resource_mod_in_place(
                submod,
                None,
                None,
                &binding,
                &core_path,
                &namespace_type,
                &no_local_namespace_items,
            )?;
        }
    }

    let namespace_marker: syn::File = syn::parse2(namespace_marker_items(&binding, &core_path))?;
    items.extend(namespace_marker.items);

    Ok(quote!(#module))
}

/// Expands `#[resource_snapshot(...)]` over a single inline Resource module.
pub(crate) fn expand_resource_snapshot(
    args: ResourceSnapshotArgs,
    mut module: ItemMod,
) -> syn::Result<TokenStream> {
    let mod_span = module.ident.span();
    let Some((_, ref items)) = module.content else {
        return Err(syn::Error::new(
            mod_span,
            "`#[resource_snapshot]` requires an inline module body (`pub mod user { ... }`); proc-macros never read files at expansion time (ADR-001)",
        ));
    };

    if let Some((version, span)) = args.format {
        check_format_version(version, span)?;
    } else {
        check_format_const(items, mod_span)?;
    }

    let binding = args.binding.unwrap_or_else(|| "default".to_owned());
    let core_path = args
        .core_path
        .unwrap_or_else(|| syn::parse_quote!(::gpui_admin_core));
    let (namespace_type, namespace_items) = if let Some(namespace) = args.namespace.as_ref() {
        (quote!(#namespace), TokenStream::new())
    } else {
        (
            quote!(Namespace),
            namespace_marker_items(&binding, &core_path),
        )
    };

    expand_resource_mod_in_place(
        &mut module,
        args.key.as_deref(),
        args.resource.as_ref(),
        &binding,
        &core_path,
        &namespace_type,
        &namespace_items,
    )?;

    Ok(quote!(#module))
}

fn check_format_const(items: &[Item], fallback_span: Span) -> syn::Result<()> {
    let format_const = items.iter().find_map(|item| match item {
        Item::Const(c) if c.ident == "SNAPSHOT_FORMAT" => Some(c),
        _ => None,
    });
    let Some(format_const) = format_const else {
        return Err(syn::Error::new(
            fallback_span,
            format!(
                "missing `SNAPSHOT_FORMAT` marker (expected format {SUPPORTED_SNAPSHOT_FORMAT}); re-run `gpui-admin introspect`"
            ),
        ));
    };
    let (version, span) = parse_u32_expr(&format_const.expr)?;
    check_format_version(version, span)
}

fn check_format_version(found: u32, span: Span) -> syn::Result<()> {
    if found != SUPPORTED_SNAPSHOT_FORMAT {
        return Err(syn::Error::new(
            span,
            format!(
                "incompatible snapshot format {found} (expected {SUPPORTED_SNAPSHOT_FORMAT}); re-run `gpui-admin introspect`"
            ),
        ));
    }
    Ok(())
}

struct ResourceModuleParts {
    record_struct: ItemStruct,
    field_enum: ItemEnum,
    parsed_fields: Vec<ParsedFieldMeta>,
    parsed_relations: Vec<ParsedRelationMeta>,
    has_all_impl: bool,
}

fn extract_module_parts(
    items: &[Item],
    mod_name_clean: &str,
    mod_span: Span,
) -> syn::Result<ResourceModuleParts> {
    let mut record_struct: Option<ItemStruct> = None;
    let mut candidate_field_enums: Vec<ItemEnum> = Vec::new();
    let mut fields_const: Option<ItemConst> = None;
    let mut relations_const: Option<ItemConst> = None;

    for item in items {
        match item {
            Item::Struct(s) => {
                let name = s.ident.to_string();
                if !matches!(
                    name.as_str(),
                    "FieldMeta" | "RelationMeta" | "JunctionMeta" | "InferredMeta"
                ) && record_struct.is_none()
                {
                    record_struct = Some(s.clone());
                }
            }
            Item::Enum(e) => {
                if e.ident.to_string().ends_with("Field") {
                    candidate_field_enums.push(e.clone());
                }
            }
            Item::Const(c) => match c.ident.to_string().as_str() {
                "FIELDS" => fields_const = Some(c.clone()),
                "RELATIONS" => relations_const = Some(c.clone()),
                _ => {}
            },
            _ => {}
        }
    }

    let record_struct = record_struct.ok_or_else(|| {
        syn::Error::new(
            mod_span,
            format!("resource module `{mod_name_clean}` is missing its Record struct"),
        )
    })?;
    let expected_field_enum = format!("{}Field", record_struct.ident);
    let field_enum = candidate_field_enums
        .iter()
        .find(|e| e.ident == expected_field_enum)
        .or_else(|| candidate_field_enums.first())
        .cloned()
        .ok_or_else(|| {
            syn::Error::new(
                mod_span,
                format!("resource module `{mod_name_clean}` is missing its `<Record>Field` enum"),
            )
        })?;
    let fields_const = fields_const.ok_or_else(|| {
        syn::Error::new(
            mod_span,
            format!("resource module `{mod_name_clean}` is missing `const FIELDS`"),
        )
    })?;

    let has_all_impl = items.iter().any(|item| {
        let Item::Impl(imp) = item else {
            return false;
        };
        if imp.trait_.is_some() {
            return false;
        }
        let Type::Path(tp) = imp.self_ty.as_ref() else {
            return false;
        };
        tp.path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == field_enum.ident)
            && imp
                .items
                .iter()
                .any(|ii| matches!(ii, syn::ImplItem::Const(c) if c.ident == "ALL"))
    });

    let parsed_fields = parse_fields_table(&fields_const)?;
    let parsed_relations = match &relations_const {
        Some(c) => parse_relations_table(c)?,
        None => Vec::new(),
    };

    if parsed_fields.len() > MAX_FIELDSET_WIDTH {
        return Err(syn::Error::new(
            field_enum.ident.span(),
            format!(
                "resource `{}` declares {} fields, exceeding FieldSet<F> u128 capacity of {MAX_FIELDSET_WIDTH}",
                record_struct.ident,
                parsed_fields.len()
            ),
        ));
    }

    Ok(ResourceModuleParts {
        record_struct,
        field_enum,
        parsed_fields,
        parsed_relations,
        has_all_impl,
    })
}

fn build_create_struct(
    record_struct: &ItemStruct,
    parsed_fields: &[ParsedFieldMeta],
    create_ident: &Ident,
    core_path: &Path,
) -> syn::Result<TokenStream> {
    let Fields::Named(named) = &record_struct.fields else {
        return Err(syn::Error::new(
            record_struct.ident.span(),
            "Record struct must have named fields",
        ));
    };

    let mut create_fields = Vec::new();
    let mut create_can_derive_eq = true;
    for meta in parsed_fields {
        if meta.server_owned {
            continue;
        }
        if matches!(meta.kind.as_str(), "F64" | "Json") {
            create_can_derive_eq = false;
        }
        let Some(struct_field) = find_struct_field(&named.named, &meta.name) else {
            return Err(syn::Error::new(
                record_struct.ident.span(),
                format!(
                    "Snapshot `FIELDS` lists `{}` which is missing from struct `{}`",
                    meta.name, record_struct.ident
                ),
            ));
        };
        let f_ident = &struct_field.ident;
        let f_ty = &struct_field.ty;
        let serde_attrs: Vec<&Attribute> = struct_field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("serde"))
            .collect();
        create_fields.push(quote! {
            #(#serde_attrs)*
            pub #f_ident: #f_ty
        });
    }

    let create_derives = if create_can_derive_eq {
        quote!(#[derive(Clone, Debug, PartialEq, Eq, #core_path::derived::serde::Serialize, #core_path::derived::serde::Deserialize)])
    } else {
        quote!(#[derive(Clone, Debug, PartialEq, #core_path::derived::serde::Serialize, #core_path::derived::serde::Deserialize)])
    };
    let serde_crate = serde_crate_path(core_path);

    Ok(quote! {
        /// Derived create payload excluding `server_owned` fields.
        #create_derives
        #[serde(crate = #serde_crate)]
        pub struct #create_ident {
            #(#create_fields,)*
        }
    })
}

/// Renders the hidden serde re-export path for `#[serde(crate = "...")]` as a
/// clean string with no whitespace around `::`, derived from `core_path`.
fn serde_crate_path(core_path: &Path) -> String {
    let mut rendered = String::new();
    if core_path.leading_colon.is_some() {
        rendered.push_str("::");
    }
    let segments: Vec<String> = core_path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    rendered.push_str(&segments.join("::"));
    rendered.push_str("::derived::serde");
    rendered
}

fn marker_item_tokens(resource_ident: &Ident, emit: bool) -> TokenStream {
    if !emit {
        return TokenStream::new();
    }
    quote! {
        /// Derived Resource marker type.
        pub struct #resource_ident;
    }
}

fn all_impl_tokens(
    field_enum_ident: &Ident,
    field_count: usize,
    variant_idents: &[&Ident],
    emit: bool,
) -> TokenStream {
    if !emit {
        return TokenStream::new();
    }
    quote! {
        impl #field_enum_ident {
            /// Every field in Snapshot canonical order.
            pub const ALL: [Self; #field_count] = [#(Self::#variant_idents),*];
        }
    }
}

fn field_name_match_arms(parsed_fields: &[ParsedFieldMeta]) -> Vec<TokenStream> {
    parsed_fields
        .iter()
        .map(|f| {
            let variant = &f.variant;
            let name = &f.name;
            quote!(Self::#variant => #name)
        })
        .collect()
}

fn namespace_binding_assertion(
    binding: &str,
    namespace_type: &TokenStream,
    core_path: &Path,
) -> TokenStream {
    quote! {
        const _: () = {
            let expected = #binding.as_bytes();
            let actual = <#namespace_type as #core_path::derived::SnapshotNamespace>::BINDING.as_bytes();
            assert!(
                expected.len() == actual.len(),
                "Snapshot namespace binding does not match the derivation binding"
            );
            let mut index = 0;
            while index < expected.len() {
                assert!(
                    expected[index] == actual[index],
                    "Snapshot namespace binding does not match the derivation binding"
                );
                index += 1;
            }
        };
    }
}

fn expand_resource_mod_in_place(
    module: &mut ItemMod,
    key_override: Option<&str>,
    resource_override: Option<&Ident>,
    binding: &str,
    core_path: &Path,
    namespace_type: &TokenStream,
    namespace_items: &TokenStream,
) -> syn::Result<()> {
    let mod_span = module.ident.span();
    let mod_name = module.ident.to_string();
    let mod_name_clean = mod_name.strip_prefix("r#").unwrap_or(&mod_name);
    let doc_key = extract_resource_key_from_docs(&module.attrs);

    let Some((_, ref mut items)) = module.content else {
        return Err(syn::Error::new(
            mod_span,
            "resource module must have an inline body",
        ));
    };

    let parts = extract_module_parts(items, mod_name_clean, mod_span)?;
    let record_ident = &parts.record_struct.ident;
    let field_enum_ident = &parts.field_enum.ident;
    let create_ident = format_ident!("Create{record_ident}");
    let resource_key = key_override
        .map(str::to_owned)
        .or(doc_key)
        .unwrap_or_else(|| format!("{mod_name_clean}s"));

    let (resource_ident, emit_marker_struct) = match resource_override {
        Some(ident) if ident != record_ident => (ident.clone(), true),
        _ => (record_ident.clone(), false),
    };

    let Fields::Named(named) = &parts.record_struct.fields else {
        return Err(syn::Error::new(
            record_ident.span(),
            "Record struct must have named fields",
        ));
    };
    let id_type = resolve_id_type(&named.named, &parts.parsed_fields, record_ident.span())?;
    let create_struct_tokens = build_create_struct(
        &parts.record_struct,
        &parts.parsed_fields,
        &create_ident,
        core_path,
    )?;

    let field_count = parts.parsed_fields.len();
    let variant_idents: Vec<&Ident> = parts.parsed_fields.iter().map(|f| &f.variant).collect();
    let name_arms = field_name_match_arms(&parts.parsed_fields);

    let derived_field_rows = build_derived_field_rows(&parts.parsed_fields, core_path);
    let derived_relation_rows =
        build_derived_relation_rows(&parts.parsed_fields, &parts.parsed_relations, core_path);

    let marker_item = marker_item_tokens(&resource_ident, emit_marker_struct);
    let all_impl = all_impl_tokens(
        field_enum_ident,
        field_count,
        &variant_idents,
        !parts.has_all_impl,
    );
    let namespace_binding_check = namespace_binding_assertion(binding, namespace_type, core_path);

    let generated: syn::File = syn::parse2(quote! {
        #namespace_items
        #marker_item
        #create_struct_tokens
        #all_impl

        const _: () = assert!(
            #field_count <= #core_path::derived::MAX_FIELDSET_WIDTH,
            "derived Resource exceeds FieldSet u128 capacity of 128 fields"
        );

        #namespace_binding_check

        impl #core_path::provider::FieldIdent for #field_enum_ident {
            const COUNT: usize = #field_count;

            fn index(self) -> usize {
                self as usize
            }

            fn name(self) -> &'static str {
                match self {
                    #(#name_arms,)*
                }
            }
        }

        impl #core_path::provider::Resource for #resource_ident {
            const KEY: &'static str = #resource_key;
            type Record = #record_ident;
            type Id = #id_type;
            type Field = #field_enum_ident;
            type CreatePayload = #create_ident;
        }

        /// Static Snapshot-derived registration metadata.
        pub const DERIVED_META: #core_path::derived::DerivedResourceMeta =
            #core_path::derived::DerivedResourceMeta {
                key: #resource_key,
                binding: #binding,
                snapshot_format: #SUPPORTED_SNAPSHOT_FORMAT,
                fields: &[#(#derived_field_rows),*],
                relations: &[#(#derived_relation_rows),*],
                fieldset_width: #field_count,
            };

        impl #core_path::derived::DerivedResource for #resource_ident {
            type Namespace = #namespace_type;

            const DERIVED: #core_path::derived::DerivedResourceMeta = DERIVED_META;
        }
    })?;

    items.extend(generated.items);
    Ok(())
}

fn build_derived_field_rows(
    parsed_fields: &[ParsedFieldMeta],
    core_path: &Path,
) -> Vec<TokenStream> {
    parsed_fields
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let name = &f.name;
            let variant = f.variant.to_string();
            let nullable = f.nullable;
            let server_owned = f.server_owned;
            let unique = f.unique;
            let kind_ident = format_ident!("{}", f.kind);
            quote! {
                #core_path::derived::DerivedFieldMeta {
                    name: #name,
                    variant: #variant,
                    index: #index,
                    nullable: #nullable,
                    server_owned: #server_owned,
                    unique: #unique,
                    kind: #core_path::derived::DerivedFieldKind::#kind_ident,
                }
            }
        })
        .collect()
}

fn build_derived_relation_rows(
    parsed_fields: &[ParsedFieldMeta],
    parsed_relations: &[ParsedRelationMeta],
    core_path: &Path,
) -> Vec<TokenStream> {
    parsed_relations
        .iter()
        .map(|rel| {
            let via_name = parsed_fields
                .iter()
                .find(|f| f.variant == rel.via_variant)
                .map_or(rel.via_variant.as_str(), |f| f.name.as_str());
            let target_key = &rel.target_key;
            let self_ref = rel.self_ref;
            quote! {
                #core_path::derived::DerivedRelationMeta {
                    via_field: #via_name,
                    target_key: #target_key,
                    self_ref: #self_ref,
                }
            }
        })
        .collect()
}

fn resolve_id_type(
    named_fields: &syn::punctuated::Punctuated<syn::Field, Token![,]>,
    parsed_fields: &[ParsedFieldMeta],
    fallback_span: Span,
) -> syn::Result<Type> {
    if let Some(id_field) = find_struct_field(named_fields, "id") {
        return Ok(id_field.ty.clone());
    }
    if let Some(pk_meta) = parsed_fields.iter().find(|f| f.server_owned && f.unique)
        && let Some(field) = find_struct_field(named_fields, &pk_meta.name)
    {
        return Ok(field.ty.clone());
    }
    if let Some(first) = named_fields.first() {
        return Ok(first.ty.clone());
    }
    Err(syn::Error::new(
        fallback_span,
        "Record struct has no fields; cannot derive `Resource::Id`",
    ))
}

fn find_struct_field<'a>(
    named_fields: &'a syn::punctuated::Punctuated<syn::Field, Token![,]>,
    canonical_name: &str,
) -> Option<&'a syn::Field> {
    named_fields.iter().find(|f| {
        if serde_rename_value(&f.attrs).as_deref() == Some(canonical_name) {
            return true;
        }
        f.ident.as_ref().is_some_and(|ident| {
            let s = ident.to_string();
            let clean = s.strip_prefix("r#").unwrap_or(&s);
            clean == canonical_name
        })
    })
}

fn serde_rename_value(attrs: &[Attribute]) -> Option<String> {
    let mut renamed = None;
    for attr in attrs {
        if !attr.path().is_ident("serde") {
            continue;
        }
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename") {
                let value = meta.value()?;
                let lit: LitStr = value.parse()?;
                renamed = Some(lit.value());
            }
            Ok(())
        });
        if renamed.is_some() {
            return renamed;
        }
    }
    None
}

fn extract_resource_key_from_docs(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let Meta::NameValue(nv) = &attr.meta
            && let Expr::Lit(lit) = &nv.value
            && let Lit::Str(s) = &lit.lit
        {
            let text = s.value();
            let trimmed = text.trim();
            if let Some(rest) = trimmed.strip_prefix("Resource `")
                && let Some(end) = rest.find('`')
            {
                return Some(rest[..end].to_owned());
            }
        }
    }
    None
}

fn parse_fields_table(const_item: &ItemConst) -> syn::Result<Vec<ParsedFieldMeta>> {
    let array = unwrap_ref_array(&const_item.expr)?;
    let mut out = Vec::with_capacity(array.elems.len());
    for elem in &array.elems {
        let Expr::Struct(st) = elem else {
            return Err(syn::Error::new_spanned(
                elem,
                "expected `FieldMeta { ... }` entry in `FIELDS`",
            ));
        };
        out.push(parse_field_meta(st)?);
    }
    Ok(out)
}

fn parse_field_meta(st: &ExprStruct) -> syn::Result<ParsedFieldMeta> {
    let mut variant = None;
    let mut name = None;
    let mut nullable = None;
    let mut server_owned = None;
    let mut unique = None;
    let mut kind = None;

    for fv in &st.fields {
        let syn::Member::Named(ident) = &fv.member else {
            continue;
        };
        match ident.to_string().as_str() {
            "field" => variant = Some(parse_last_path_ident(&fv.expr)?),
            "name" => name = Some(parse_str_expr(&fv.expr)?),
            "nullable" => nullable = Some(parse_bool_expr(&fv.expr)?),
            "server_owned" => server_owned = Some(parse_bool_expr(&fv.expr)?),
            "unique" => unique = Some(parse_bool_expr(&fv.expr)?),
            "kind" => kind = Some(parse_last_path_ident(&fv.expr)?.to_string()),
            _ => {}
        }
    }

    Ok(ParsedFieldMeta {
        variant: variant
            .ok_or_else(|| syn::Error::new_spanned(st, "missing `field` in `FieldMeta`"))?,
        name: name.ok_or_else(|| syn::Error::new_spanned(st, "missing `name` in `FieldMeta`"))?,
        nullable: nullable
            .ok_or_else(|| syn::Error::new_spanned(st, "missing `nullable` in `FieldMeta`"))?,
        server_owned: server_owned
            .ok_or_else(|| syn::Error::new_spanned(st, "missing `server_owned` in `FieldMeta`"))?,
        unique: unique
            .ok_or_else(|| syn::Error::new_spanned(st, "missing `unique` in `FieldMeta`"))?,
        kind: kind.ok_or_else(|| syn::Error::new_spanned(st, "missing `kind` in `FieldMeta`"))?,
    })
}

fn parse_relations_table(const_item: &ItemConst) -> syn::Result<Vec<ParsedRelationMeta>> {
    let array = unwrap_ref_array(&const_item.expr)?;
    let mut out = Vec::with_capacity(array.elems.len());
    for elem in &array.elems {
        let Expr::Struct(st) = elem else {
            return Err(syn::Error::new_spanned(
                elem,
                "expected `RelationMeta { ... }` entry in `RELATIONS`",
            ));
        };
        let mut via_variant = None;
        let mut target_key = None;
        let mut self_ref = None;
        for fv in &st.fields {
            let syn::Member::Named(ident) = &fv.member else {
                continue;
            };
            match ident.to_string().as_str() {
                "via" => via_variant = Some(parse_last_path_ident(&fv.expr)?.to_string()),
                "target_key" => target_key = Some(parse_str_expr(&fv.expr)?),
                "self_ref" => self_ref = Some(parse_bool_expr(&fv.expr)?),
                _ => {}
            }
        }
        out.push(ParsedRelationMeta {
            via_variant: via_variant
                .ok_or_else(|| syn::Error::new_spanned(st, "missing `via` in `RelationMeta`"))?,
            target_key: target_key.ok_or_else(|| {
                syn::Error::new_spanned(st, "missing `target_key` in `RelationMeta`")
            })?,
            self_ref: self_ref.unwrap_or(false),
        });
    }
    Ok(out)
}

fn unwrap_ref_array(expr: &Expr) -> syn::Result<&ExprArray> {
    match expr {
        Expr::Reference(r) => match r.expr.as_ref() {
            Expr::Array(a) => Ok(a),
            other => Err(syn::Error::new_spanned(other, "expected `&[...]` array")),
        },
        Expr::Array(a) => Ok(a),
        other => Err(syn::Error::new_spanned(other, "expected `&[...]` array")),
    }
}

fn parse_u32_expr(expr: &Expr) -> syn::Result<(u32, Span)> {
    if let Expr::Lit(lit) = expr
        && let Lit::Int(int) = &lit.lit
    {
        return Ok((int.base10_parse::<u32>()?, int.span()));
    }
    Err(syn::Error::new_spanned(
        expr,
        "expected integer literal for `SNAPSHOT_FORMAT`",
    ))
}

fn parse_str_expr(expr: &Expr) -> syn::Result<String> {
    if let Expr::Lit(lit) = expr
        && let Lit::Str(s) = &lit.lit
    {
        return Ok(s.value());
    }
    Err(syn::Error::new_spanned(expr, "expected string literal"))
}

fn parse_bool_expr(expr: &Expr) -> syn::Result<bool> {
    if let Expr::Lit(lit) = expr
        && let Lit::Bool(b) = &lit.lit
    {
        return Ok(b.value);
    }
    Err(syn::Error::new_spanned(expr, "expected boolean literal"))
}

fn parse_last_path_ident(expr: &Expr) -> syn::Result<Ident> {
    if let Expr::Path(path) = expr
        && let Some(seg) = path.path.segments.last()
    {
        return Ok(seg.ident.clone());
    }
    Err(syn::Error::new_spanned(expr, "expected path expression"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_incompatible_snapshot_format_with_both_versions() {
        let module: ItemMod = syn::parse_quote! {
            pub mod schema {
                pub const SNAPSHOT_FORMAT: u32 = 1;
            }
        };
        let err = expand_snapshot(SnapshotArgs::default(), module)
            .expect_err("incompatible snapshot format");
        let msg = err.to_string();
        assert!(msg.contains('1'), "expected found version in `{msg}`");
        assert!(msg.contains('2'), "expected expected version in `{msg}`");
        assert!(
            msg.contains("gpui-admin introspect"),
            "expected re-run introspect guidance in `{msg}`"
        );
    }

    #[test]
    fn expands_resource_snapshot_with_create_payload_and_trait_impls() {
        let args: ResourceSnapshotArgs =
            syn::parse_quote!(format = 2, key = "users", resource = Users);
        let module: ItemMod = syn::parse_quote! {
            pub mod user {
                pub struct User {
                    pub id: uuid::Uuid,
                    pub name: String,
                    pub created_at: time::OffsetDateTime,
                }
                pub enum UserField { Id, Name, CreatedAt }
                pub const FIELDS: &[FieldMeta] = &[
                    FieldMeta { field: UserField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::Uuid },
                    FieldMeta { field: UserField::Name, name: "name", nullable: false, server_owned: false, unique: false, kind: FieldKind::Text },
                    FieldMeta { field: UserField::CreatedAt, name: "created_at", nullable: false, server_owned: true, unique: false, kind: FieldKind::TimestampAware },
                ];
            }
        };
        let expanded = expand_resource_snapshot(args, module).expect("expand");
        let code = expanded.to_string();
        assert!(code.contains("pub struct Users"));
        assert!(code.contains("pub struct CreateUser"));
        assert!(code.contains("pub name : String"));
        assert!(!code.contains("pub struct CreateUser { pub id"));
        assert!(code.contains("impl :: gpui_admin_core :: provider :: FieldIdent for UserField"));
        assert!(code.contains("impl :: gpui_admin_core :: provider :: Resource for Users"));
        assert!(code.contains("impl :: gpui_admin_core :: derived :: DerivedResource for Users"));
        assert!(
            code.contains(":: gpui_admin_core :: derived :: serde :: Serialize"),
            "generated Create payload derives must use the hidden core serde re-export"
        );
        assert!(
            code.contains("pub type Namespace = :: gpui_admin_core :: derived :: DefaultNamespace")
        );
        assert!(code.contains("type Namespace = Namespace"));
    }

    #[test]
    fn non_default_resource_snapshot_emits_binding_namespace_marker() {
        let args: ResourceSnapshotArgs = syn::parse_quote!(
            format = 2,
            key = "accounts",
            resource = Accounts,
            binding = "billing"
        );
        let module: ItemMod = syn::parse_quote! {
            pub mod account {
                pub struct Account {
                    pub id: i64,
                }
                pub enum AccountField { Id }
                pub const FIELDS: &[FieldMeta] = &[
                    FieldMeta { field: AccountField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::I64 },
                ];
            }
        };

        let expanded = expand_resource_snapshot(args, module).expect("expand billing snapshot");
        let compact: String = expanded
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();

        assert_eq!(compact.matches("pubstructNamespace").count(), 1);
        assert!(compact.contains("impl::gpui_admin_core::derived::SnapshotNamespaceforNamespace"));
        assert!(compact.contains("constBINDING:&'staticstr=\"billing\";"));
        assert!(compact.contains("typeNamespace=Namespace;"));
    }

    #[test]
    fn resource_snapshot_can_use_an_explicit_shared_namespace_path() {
        let args: ResourceSnapshotArgs = syn::parse_quote!(
            format = 2,
            key = "accounts",
            resource = Accounts,
            binding = "billing",
            namespace = crate::schema::Namespace
        );
        let module: ItemMod = syn::parse_quote! {
            pub mod account {
                pub struct Account {
                    pub id: i64,
                }
                pub enum AccountField { Id }
                pub const FIELDS: &[FieldMeta] = &[
                    FieldMeta { field: AccountField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::I64 },
                ];
            }
        };

        let expanded = expand_resource_snapshot(args, module).expect("expand explicit namespace");
        let compact: String = expanded
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();

        assert!(!compact.contains("pubstructNamespace"));
        assert!(compact.contains("typeNamespace=crate::schema::Namespace;"));
    }

    #[test]
    fn snapshot_emits_one_shared_namespace_for_every_resource_module() {
        let args: SnapshotArgs = syn::parse_quote!(binding = "billing");
        let module: ItemMod = syn::parse_quote! {
            pub mod schema {
                pub const SNAPSHOT_FORMAT: u32 = 2;

                pub mod user {
                    pub struct User {
                        pub id: i64,
                    }
                    pub enum UserField { Id }
                    pub const FIELDS: &[FieldMeta] = &[
                        FieldMeta { field: UserField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::I64 },
                    ];
                }

                pub mod organization {
                    pub struct Organization {
                        pub id: i64,
                    }
                    pub enum OrganizationField { Id }
                    pub const FIELDS: &[FieldMeta] = &[
                        FieldMeta { field: OrganizationField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::I64 },
                    ];
                }
            }
        };

        let expanded = expand_snapshot(args, module).expect("expand snapshot");
        let compact: String = expanded
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();

        assert_eq!(compact.matches("pubstructNamespace").count(), 1);
        assert_eq!(
            compact.matches("typeNamespace=super::Namespace;").count(),
            2
        );
        assert!(compact.contains("constBINDING:&'staticstr=\"billing\";"));
    }

    #[test]
    fn snapshot_without_binding_uses_default_namespace() {
        let module: ItemMod = syn::parse_quote! {
            pub mod schema {
                pub const SNAPSHOT_FORMAT: u32 = 2;

                pub mod user {
                    pub struct User {
                        pub id: i64,
                    }
                    pub enum UserField { Id }
                    pub const FIELDS: &[FieldMeta] = &[
                        FieldMeta { field: UserField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::I64 },
                    ];
                }
            }
        };

        let expanded = expand_snapshot(SnapshotArgs::default(), module).expect("expand default");
        let compact: String = expanded
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();

        assert!(compact.contains("pubtypeNamespace=::gpui_admin_core::derived::DefaultNamespace;"));
        assert!(compact.contains("typeNamespace=super::Namespace;"));
        assert!(!compact.contains("pubstructNamespace"));
    }

    #[test]
    fn expands_create_payload_for_serde_renamed_camelcase_fields() {
        let args: ResourceSnapshotArgs =
            syn::parse_quote!(format = 2, key = "users", resource = Users);
        let module: ItemMod = syn::parse_quote! {
            pub mod user {
                pub struct User {
                    pub id: uuid::Uuid,
                    #[serde(rename = "displayName")]
                    pub display_name: String,
                }
                pub enum UserField { Id, DisplayName }
                pub const FIELDS: &[FieldMeta] = &[
                    FieldMeta { field: UserField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::Uuid },
                    FieldMeta { field: UserField::DisplayName, name: "displayName", nullable: false, server_owned: false, unique: false, kind: FieldKind::Text },
                ];
            }
        };
        let expanded = expand_resource_snapshot(args, module).expect("expand camelCase field");
        let code = expanded.to_string();
        assert!(code.contains("pub struct CreateUser"));
        assert!(code.contains("pub display_name : String"));
    }

    #[test]
    fn selects_record_field_enum_over_captured_enum_ending_in_field() {
        let args: ResourceSnapshotArgs =
            syn::parse_quote!(format = 2, key = "users", resource = Users);
        let module: ItemMod = syn::parse_quote! {
            pub mod user {
                pub struct User {
                    pub id: uuid::Uuid,
                    pub status: StatusField,
                }
                pub enum StatusField { Active, Inactive }
                pub enum UserField { Id, Status }
                pub const FIELDS: &[FieldMeta] = &[
                    FieldMeta { field: UserField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::Uuid },
                    FieldMeta { field: UserField::Status, name: "status", nullable: false, server_owned: false, unique: false, kind: FieldKind::Enum },
                ];
            }
        };
        let expanded = expand_resource_snapshot(args, module).expect("expand with StatusField");
        let code = expanded.to_string();
        assert!(code.contains("impl :: gpui_admin_core :: provider :: FieldIdent for UserField"));
        assert!(!code.contains("FieldIdent for StatusField"));
    }

    fn simple_user_module() -> ItemMod {
        syn::parse_quote! {
            pub mod user {
                pub struct User {
                    pub id: i64,
                    pub name: String,
                }
                pub enum UserField { Id, Name }
                pub const FIELDS: &[FieldMeta] = &[
                    FieldMeta { field: UserField::Id, name: "id", nullable: false, server_owned: true, unique: true, kind: FieldKind::I64 },
                    FieldMeta { field: UserField::Name, name: "name", nullable: false, server_owned: false, unique: false, kind: FieldKind::Text },
                ];
            }
        }
    }

    #[test]
    fn create_payload_emits_serde_crate_attribute_for_default_core_path() {
        let args: ResourceSnapshotArgs =
            syn::parse_quote!(format = 2, key = "users", resource = Users);
        let expanded =
            expand_resource_snapshot(args, simple_user_module()).expect("expand default core");
        let compact: String = expanded
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(
            compact.contains("#[serde(crate=\"::gpui_admin_core::derived::serde\")]"),
            "expected serde crate attribute for default core path in `{compact}`"
        );
    }

    #[test]
    fn create_payload_emits_serde_crate_attribute_for_facade_core_path() {
        let args: ResourceSnapshotArgs = syn::parse_quote!(
            format = 2,
            key = "users",
            resource = Users,
            core = ::gpui_admin::__private::core
        );
        let expanded =
            expand_resource_snapshot(args, simple_user_module()).expect("expand facade core");
        let compact: String = expanded
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(
            compact.contains("#[serde(crate=\"::gpui_admin::__private::core::derived::serde\")]"),
            "expected serde crate attribute for facade core path in `{compact}`"
        );
    }

    #[test]
    fn serde_crate_path_renders_cleanly_without_spaces() {
        let default_path: Path = syn::parse_quote!(::gpui_admin_core);
        assert_eq!(
            serde_crate_path(&default_path),
            "::gpui_admin_core::derived::serde"
        );
        let facade_path: Path = syn::parse_quote!(::gpui_admin::__private::core);
        assert_eq!(
            serde_crate_path(&facade_path),
            "::gpui_admin::__private::core::derived::serde"
        );
    }
}
