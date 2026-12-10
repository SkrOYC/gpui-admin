//! Format-2 Schema Snapshot (`schema.rs`) parser backed by `syn`.

use anyhow::{Context, Result, anyhow, bail};
use syn::{Attribute, Expr, ExprArray, ExprStruct, File, Item, ItemConst, ItemMod, Lit, Meta};

use crate::snapshot::model::{Aspect, FORMAT, FieldKind};

/// Parsed representation of a format-2 `schema.rs` Snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedSnapshot {
    /// Provider binding from the Snapshot banner (`"default"` when omitted).
    pub binding: String,
    /// Captured Resources in Snapshot order.
    pub resources: Vec<ParsedResource>,
}

/// One Resource module parsed from a Snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedResource {
    /// Snapshot Resource key (e.g. `"users"`).
    pub key: String,
    /// Unescaped Rust module name (e.g. `"user"`).
    pub module_name: String,
    /// Record struct type name (e.g. `"User"`).
    pub record_name: String,
    /// Typed field enum name (e.g. `"UserField"`).
    pub field_enum_name: String,
    /// Per-Field metadata in Snapshot canonical order.
    pub fields: Vec<ParsedField>,
    /// FK relations in field order.
    pub relations: Vec<ParsedRelation>,
    /// Advisory junction candidates.
    pub junctions: Vec<ParsedJunction>,
    /// Weak-truth markers from `INFERRED`.
    pub inferred: Vec<ParsedInferred>,
}

/// One row from a Resource module's `FIELDS` table.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct ParsedField {
    /// Variant name on `<Record>Field` (e.g. `"OrgId"`).
    pub variant: String,
    /// Canonical wire/column name (e.g. `"org_id"`).
    pub name: String,
    /// Whether the Field admits null/absence.
    pub nullable: bool,
    /// Whether the Field is server-defaulted/generated.
    pub server_owned: bool,
    /// Whether the Field is unique across the Resource.
    pub unique: bool,
    /// Format-2 scalar kind.
    pub kind: FieldKind,
}

/// One row from a Resource module's `RELATIONS` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedRelation {
    /// Variant name on `<Record>Field` (e.g. `"OrgId"`).
    pub via: String,
    /// Target Resource key (e.g. `"organizations"`).
    pub target_key: String,
    /// Whether the relation points back to the same Resource.
    pub self_ref: bool,
}

/// One row from a Resource module's `JUNCTIONS` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedJunction {
    /// Junction Resource key.
    pub key: String,
    /// First side as `(target_key, via_field_name)`.
    pub side_a: (String, String),
    /// Second side as `(target_key, via_field_name)`.
    pub side_b: (String, String),
}

/// One row from a Resource module's `INFERRED` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedInferred {
    /// Variant name on `<Record>Field`.
    pub field: String,
    /// Weak-truth aspect left unstated by the Schema Source.
    pub aspect: Aspect,
}

/// Parses a format-2 Schema Snapshot source file.
pub(crate) fn parse_snapshot(source: &str) -> Result<ParsedSnapshot> {
    let binding = parse_binding_banner(source).unwrap_or_else(|| "default".to_owned());
    let file: File = syn::parse_file(source).context("failed to parse Snapshot as Rust source")?;

    verify_format(&file)?;

    let mut resources = Vec::new();
    for item in &file.items {
        if let Item::Mod(module) = item
            && module.content.is_some()
        {
            resources.push(parse_resource_module(module)?);
        }
    }

    if resources.is_empty() {
        bail!("Snapshot contains no Resource modules");
    }

    Ok(ParsedSnapshot { binding, resources })
}

fn parse_binding_banner(source: &str) -> Option<String> {
    for line in source.lines().take(32) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("// binding:") {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn verify_format(file: &File) -> Result<()> {
    let format_const = file.items.iter().find_map(|item| match item {
        Item::Const(c) if c.ident == "SNAPSHOT_FORMAT" => Some(c),
        _ => None,
    });
    let Some(format_const) = format_const else {
        bail!("missing `SNAPSHOT_FORMAT` constant; re-run `gpui-admin introspect`");
    };
    let version = parse_u32(&format_const.expr).context("invalid `SNAPSHOT_FORMAT` value")?;
    if version != FORMAT {
        bail!(
            "unsupported snapshot format {version} (expected {FORMAT}); re-run `gpui-admin introspect`"
        );
    }
    Ok(())
}

fn parse_resource_module(module: &ItemMod) -> Result<ParsedResource> {
    let raw_mod = module.ident.to_string();
    let module_name = raw_mod.strip_prefix("r#").unwrap_or(&raw_mod).to_owned();
    let (_, items) = module
        .content
        .as_ref()
        .ok_or_else(|| anyhow!("module `{module_name}` has no inline body"))?;

    let mut record_name: Option<String> = None;
    let mut field_enum_name: Option<String> = None;
    let mut fields_const: Option<&ItemConst> = None;
    let mut relations_const: Option<&ItemConst> = None;
    let mut junctions_const: Option<&ItemConst> = None;
    let mut inferred_const: Option<&ItemConst> = None;

    for item in items {
        match item {
            Item::Struct(s) => {
                let name = s.ident.to_string();
                if !matches!(
                    name.as_str(),
                    "FieldMeta" | "RelationMeta" | "JunctionMeta" | "InferredMeta"
                ) && record_name.is_none()
                {
                    record_name = Some(name);
                }
            }
            Item::Enum(e) => {
                let name = e.ident.to_string();
                if name.ends_with("Field") {
                    field_enum_name = Some(name);
                }
            }
            Item::Const(c) => match c.ident.to_string().as_str() {
                "FIELDS" => fields_const = Some(c),
                "RELATIONS" => relations_const = Some(c),
                "JUNCTIONS" => junctions_const = Some(c),
                "INFERRED" => inferred_const = Some(c),
                _ => {}
            },
            _ => {}
        }
    }

    let record_name = record_name
        .ok_or_else(|| anyhow!("resource module `{module_name}` is missing its Record struct"))?;
    let expected_field_enum = format!("{record_name}Field");
    let field_enum_name = field_enum_name.unwrap_or(expected_field_enum);

    let fields = match fields_const {
        Some(c) => parse_fields(c)
            .with_context(|| format!("parsing `FIELDS` in module `{module_name}`"))?,
        None => bail!("resource module `{module_name}` is missing `FIELDS`"),
    };
    let relations = match relations_const {
        Some(c) => parse_relations(c)
            .with_context(|| format!("parsing `RELATIONS` in module `{module_name}`"))?,
        None => Vec::new(),
    };
    let junctions = match junctions_const {
        Some(c) => parse_junctions(c)
            .with_context(|| format!("parsing `JUNCTIONS` in module `{module_name}`"))?,
        None => Vec::new(),
    };
    let inferred = match inferred_const {
        Some(c) => parse_inferred(c)
            .with_context(|| format!("parsing `INFERRED` in module `{module_name}`"))?,
        None => Vec::new(),
    };

    let key = parse_resource_key_doc(&module.attrs)
        .or_else(|| junctions.first().map(|j| j.key.clone()))
        .unwrap_or_else(|| module_name.clone());

    Ok(ParsedResource {
        key,
        module_name,
        record_name,
        field_enum_name,
        fields,
        relations,
        junctions,
        inferred,
    })
}

/// Extracts `<key>` from `/// Resource \`<key>\`.` on a resource module.
fn parse_resource_key_doc(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        let Meta::NameValue(nv) = &attr.meta else {
            continue;
        };
        let Ok(doc) = parse_str(&nv.value) else {
            continue;
        };
        let trimmed = doc.trim();
        if let Some(rest) = trimmed.strip_prefix("Resource `")
            && let Some(end) = rest.find('`')
        {
            return Some(rest[..end].to_owned());
        }
    }
    None
}

fn slice_array(item: &ItemConst) -> Result<&ExprArray> {
    match item.expr.as_ref() {
        Expr::Reference(expr_ref) => match expr_ref.expr.as_ref() {
            Expr::Array(array) => Ok(array),
            _ => bail!("expected slice array literal `&[...]`"),
        },
        Expr::Array(array) => Ok(array),
        _ => bail!("expected slice literal `&[...]`"),
    }
}

fn parse_fields(item: &ItemConst) -> Result<Vec<ParsedField>> {
    let array = slice_array(item)?;
    let mut out = Vec::with_capacity(array.elems.len());
    for elem in &array.elems {
        let s = expect_struct(elem, "FieldMeta")?;
        out.push(ParsedField {
            variant: parse_path_tail(struct_field(s, "field")?)?,
            name: parse_str(struct_field(s, "name")?)?,
            nullable: parse_bool(struct_field(s, "nullable")?)?,
            server_owned: parse_bool(struct_field(s, "server_owned")?)?,
            unique: parse_bool(struct_field(s, "unique")?)?,
            kind: parse_field_kind(&parse_path_tail(struct_field(s, "kind")?)?)?,
        });
    }
    Ok(out)
}

fn parse_relations(item: &ItemConst) -> Result<Vec<ParsedRelation>> {
    let array = slice_array(item)?;
    let mut out = Vec::with_capacity(array.elems.len());
    for elem in &array.elems {
        let s = expect_struct(elem, "RelationMeta")?;
        out.push(ParsedRelation {
            via: parse_path_tail(struct_field(s, "via")?)?,
            target_key: parse_str(struct_field(s, "target_key")?)?,
            self_ref: parse_bool(struct_field(s, "self_ref")?)?,
        });
    }
    Ok(out)
}

fn parse_junctions(item: &ItemConst) -> Result<Vec<ParsedJunction>> {
    let array = slice_array(item)?;
    let mut out = Vec::with_capacity(array.elems.len());
    for elem in &array.elems {
        let s = expect_struct(elem, "JunctionMeta")?;
        out.push(ParsedJunction {
            key: parse_str(struct_field(s, "key")?)?,
            side_a: parse_str_pair(struct_field(s, "side_a")?)?,
            side_b: parse_str_pair(struct_field(s, "side_b")?)?,
        });
    }
    Ok(out)
}

fn parse_inferred(item: &ItemConst) -> Result<Vec<ParsedInferred>> {
    let array = slice_array(item)?;
    let mut out = Vec::with_capacity(array.elems.len());
    for elem in &array.elems {
        let s = expect_struct(elem, "InferredMeta")?;
        out.push(ParsedInferred {
            field: parse_path_tail(struct_field(s, "field")?)?,
            aspect: parse_aspect(&parse_path_tail(struct_field(s, "aspect")?)?)?,
        });
    }
    Ok(out)
}

fn expect_struct<'a>(expr: &'a Expr, expected: &str) -> Result<&'a ExprStruct> {
    match expr {
        Expr::Struct(s) => Ok(s),
        _ => bail!("expected `{expected}` struct literal"),
    }
}

fn struct_field<'a>(s: &'a ExprStruct, name: &str) -> Result<&'a Expr> {
    for field in &s.fields {
        if let syn::Member::Named(ident) = &field.member
            && ident == name
        {
            return Ok(&field.expr);
        }
    }
    bail!("missing field `{name}` in struct literal")
}

fn parse_path_tail(expr: &Expr) -> Result<String> {
    match expr {
        Expr::Path(p) => p
            .path
            .segments
            .last()
            .map(|seg| seg.ident.to_string())
            .ok_or_else(|| anyhow!("empty path expression")),
        _ => bail!("expected path expression"),
    }
}

fn parse_str(expr: &Expr) -> Result<String> {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Str(s) => Ok(s.value()),
            _ => bail!("expected string literal"),
        },
        _ => bail!("expected string literal"),
    }
}

fn parse_bool(expr: &Expr) -> Result<bool> {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Bool(b) => Ok(b.value()),
            _ => bail!("expected bool literal"),
        },
        _ => bail!("expected bool literal"),
    }
}

fn parse_u32(expr: &Expr) -> Result<u32> {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Int(i) => i.base10_parse::<u32>().context("parsing u32 literal"),
            _ => bail!("expected integer literal"),
        },
        _ => bail!("expected integer literal"),
    }
}

fn parse_str_pair(expr: &Expr) -> Result<(String, String)> {
    match expr {
        Expr::Tuple(tuple) if tuple.elems.len() == 2 => {
            Ok((parse_str(&tuple.elems[0])?, parse_str(&tuple.elems[1])?))
        }
        _ => bail!("expected 2-tuple of string literals"),
    }
}

fn parse_field_kind(name: &str) -> Result<FieldKind> {
    match name {
        "Bool" => Ok(FieldKind::Bool),
        "I32" => Ok(FieldKind::I32),
        "I64" => Ok(FieldKind::I64),
        "F64" => Ok(FieldKind::F64),
        "Decimal" => Ok(FieldKind::Decimal),
        "Text" => Ok(FieldKind::Text),
        "Date" => Ok(FieldKind::Date),
        "Time" => Ok(FieldKind::Time),
        "TimestampNaive" => Ok(FieldKind::TimestampNaive),
        "TimestampAware" => Ok(FieldKind::TimestampAware),
        "Uuid" => Ok(FieldKind::Uuid),
        "Enum" => Ok(FieldKind::Enum),
        "Json" => Ok(FieldKind::Json),
        other => bail!("unknown `FieldKind` variant `{other}`"),
    }
}

fn parse_aspect(name: &str) -> Result<Aspect> {
    match name {
        "Nullable" => Ok(Aspect::Nullable),
        "Unique" => Ok(Aspect::Unique),
        "Relation" => Ok(Aspect::Relation),
        "Kind" => Ok(Aspect::Kind),
        other => bail!("unknown `Aspect` variant `{other}`"),
    }
}
