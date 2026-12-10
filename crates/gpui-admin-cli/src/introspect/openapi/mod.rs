//! API-description frontend: reads an OpenAPI 3.0 / 3.1 document (and the
//! Swagger 2.0 description PostgREST generates) into the neutral model.
//!
//! Weak truth (Snapshot invariant 5): where the document does not state an
//! aspect the catalog would, the safer reading is captured and the aspect is
//! recorded in the Field's `inferred` markers:
//! - `Nullable`: an optional property without an explicit null statement is
//!   captured as nullable.
//! - `Unique`: API descriptions carry no uniqueness vocabulary; non-key
//!   fields are captured as not unique.
//! - `Relation`: a reference-shaped `<x>_id` field without a reference
//!   annotation gets no relation (its target is not guessed).
//! - `Kind`: an integer or number without a format is captured as `I64` /
//!   `Decimal`; an untyped property as `Json`.

pub(crate) mod http;
mod json;

use json::Json;

use super::{Error, is_server_default};
use crate::snapshot::model::{
    Aspect, EnumType, Field, FieldKind, Relation, Resource, Snapshot, Source, singular, snake,
};

/// Reads the document at `spec` (a file path or an `http://` / `https://` URL).
pub(crate) fn introspect(spec: &str) -> Result<Snapshot, Error> {
    let text = if spec.contains("://") {
        http::get(spec)?
    } else {
        std::fs::read_to_string(spec)
            .map_err(|e| Error::Source(format!("cannot read {spec}: {e}")))?
    };
    parse(&text).map_err(|e| Error::Source(format!("{spec}: {e}")))
}

/// Parses an API description document (JSON or YAML).
pub(crate) fn parse(text: &str) -> Result<Snapshot, String> {
    let doc = Json::parse(text)?;
    let schemas = match (doc.str("openapi"), doc.str("swagger")) {
        (Some(v), _) if v.starts_with("3.0") || v.starts_with("3.1") => doc
            .get("components")
            .map_or(&[][..], |c| c.entries("schemas")),
        (_, Some("2.0")) => doc.entries("definitions"),
        (v, w) => {
            return Err(format!(
                "unsupported document version {:?}; expected OpenAPI 3.0/3.1",
                v.or(w).unwrap_or("none")
            ));
        }
    };
    let info = doc.get("info");
    let reader = Reader {
        doc: &doc,
        schemas,
        siblings: doc.str("openapi").is_some_and(|v| v.starts_with("3.1")),
    };
    let mut snapshot = Snapshot {
        source: Source::OpenApi {
            title: info
                .and_then(|i| i.str("title"))
                .unwrap_or_default()
                .to_string(),
            version: info
                .and_then(|i| i.str("version"))
                .unwrap_or_default()
                .to_string(),
        },
        binding: "default".into(),
        enums: Vec::new(),
        resources: Vec::new(),
    };
    let objects: Vec<(&str, &Json, String)> = schemas
        .iter()
        .filter(|(_, s)| {
            s.str("type") == Some("object")
                || reader
                    .members(s, 0)
                    .iter()
                    .any(|m| m.get("properties").is_some())
        })
        .map(|(name, schema)| (name.as_str(), schema, reader.resource_key(name)))
        .collect();
    for (_, schema, key) in &objects {
        let resource = reader.resource(key, schema, &mut snapshot.enums);
        snapshot.resources.push(resource);
    }
    Ok(snapshot)
}

struct Reader<'a> {
    doc: &'a Json,
    schemas: &'a [(String, Json)],
    /// OpenAPI 3.1 applies keywords beside `$ref`; 3.0 and Swagger 2.0 ignore them.
    siblings: bool,
}

/// One property after `$ref` / nullable-union resolution.
struct Property<'a> {
    schema: &'a Json,
    ref_name: Option<&'a str>,
    explicit_null: bool,
    ty: Option<&'a str>,
}

impl<'a> Reader<'a> {
    fn lookup(&self, reference: &str) -> Option<(&'a str, &'a Json)> {
        let name = reference
            .strip_prefix("#/components/schemas/")
            .or_else(|| reference.strip_prefix("#/definitions/"))?;
        self.schemas
            .iter()
            .find(|(n, _)| n == name)
            .map(|(n, s)| (n.as_str(), s))
    }

    /// The collection key: the `/<segment>` path whose GET returns an array
    /// of this schema, else the snake-cased schema name.
    fn resource_key(&self, name: &str) -> String {
        for (path, item) in self.doc.entries("paths") {
            let Some(segment) = path
                .strip_prefix('/')
                .filter(|s| !s.is_empty() && !s.contains(['/', '{']))
            else {
                continue;
            };
            let Some(ok) = item
                .get("get")
                .and_then(|g| g.get("responses"))
                .and_then(|r| r.get("200"))
            else {
                continue;
            };
            let schema = ok.get("schema").or_else(|| {
                ok.get("content")
                    .and_then(|c| c.get("application/json"))
                    .and_then(|m| m.get("schema"))
            });
            let target = schema
                .and_then(|s| s.get("items"))
                .and_then(|i| i.str("$ref"))
                .and_then(|r| self.lookup(r));
            if target.is_some_and(|(n, _)| n == name) {
                return segment.to_string();
            }
        }
        snake(name)
    }

    fn property(&self, schema: &'a Json) -> Property<'a> {
        let (mut ty, mut explicit_null) = type_of(schema);
        let mut schema = schema;
        let variants = ["anyOf", "oneOf"]
            .iter()
            .flat_map(|k| schema.array(k))
            .collect::<Vec<_>>();
        if ty.is_none() && !variants.is_empty() {
            explicit_null |= variants.iter().any(|v| v.str("type") == Some("null"));
            let rest: Vec<&Json> = variants
                .into_iter()
                .filter(|v| v.str("type") != Some("null"))
                .collect();
            if let [only] = rest.as_slice() {
                let inner = self.property(only);
                return Property {
                    explicit_null: explicit_null || inner.explicit_null,
                    ..inner
                };
            }
        }
        let reference = schema.str("$ref").or_else(|| match schema.array("allOf") {
            [only] => only.str("$ref"),
            _ => None,
        });
        let mut ref_name = None;
        let ignored_siblings = schema.str("$ref").is_some() && !self.siblings;
        if let Some((name, target)) = reference.and_then(|r| self.lookup(r)) {
            ref_name = Some(name);
            let own = schema;
            schema = target;
            let (target_ty, target_null) = type_of(target);
            explicit_null = if self.siblings {
                // 3.1: keywords beside `$ref` intersect with the target.
                admits_null(own) && admits_null(target)
            } else if ignored_siblings {
                target_null
            } else {
                // 3.0 idiom: `nullable` on an `allOf: [$ref]` wrapper widens it.
                explicit_null || target_null
            };
            ty = if ignored_siblings {
                target_ty
            } else {
                target_ty.or(ty)
            };
        }
        Property {
            schema,
            ref_name,
            explicit_null,
            ty,
        }
    }

    /// The schema and every member it composes through `allOf` (following
    /// `$ref`), outermost first; depth-bounded against reference cycles.
    fn members(&self, schema: &'a Json, depth: usize) -> Vec<&'a Json> {
        let mut out = vec![schema];
        if depth < 16 {
            for part in schema.array("allOf") {
                if let Some((_, target)) = part.str("$ref").and_then(|r| self.lookup(r)) {
                    out.extend(self.members(target, depth + 1));
                }
                // 3.1 allows members beside `$ref`; the part's own keys count too.
                if part.str("$ref").is_none() || self.siblings {
                    out.extend(self.members(part, depth + 1));
                }
            }
        }
        out
    }

    fn resource(&self, key: &str, schema: &'a Json, enums: &mut Vec<EnumType>) -> Resource {
        let members = self.members(schema, 0);
        let required: Vec<&str> = members
            .iter()
            .flat_map(|m| m.array("required"))
            .filter_map(Json::as_str)
            .collect();
        let mut properties: Vec<&(String, Json)> = Vec::new();
        for entry in members.iter().flat_map(|m| m.entries("properties")) {
            if !properties.iter().any(|(name, _)| *name == entry.0) {
                properties.push(entry);
            }
        }
        let mut resource = Resource {
            key: key.to_string(),
            fields: Vec::new(),
            relations: Vec::new(),
        };
        for (name, raw) in properties {
            let property = self.property(raw);
            let description = raw.str("description").unwrap_or_default();
            let mut inferred = Vec::new();
            let is_required = required.contains(&name.as_str());
            if !is_required && !property.explicit_null {
                inferred.push(Aspect::Nullable);
            }
            let primary_key = description.contains("<pk/>");
            if !primary_key {
                inferred.push(Aspect::Unique);
            }
            let (kind, exact) = kind(&property);
            if !exact {
                inferred.push(Aspect::Kind);
            }
            let enum_type = (kind == FieldKind::Enum).then(|| {
                let enum_name = enum_name(&property, key, name);
                let variants = property
                    .schema
                    .array("enum")
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect();
                if !enums.iter().any(|e| e.name == enum_name) {
                    enums.push(EnumType {
                        name: enum_name.clone(),
                        variants,
                    });
                }
                enum_name
            });
            if let Some(target_key) = fk_target(description) {
                resource.relations.push(Relation {
                    via: name.clone(),
                    target_key,
                });
            } else if !primary_key && name.ends_with("_id") {
                inferred.push(Aspect::Relation);
            }
            let default = raw
                .get("default")
                .or_else(|| property.schema.get("default"));
            resource.fields.push(Field {
                name: name.clone(),
                kind,
                enum_type,
                nullable: property.explicit_null || !is_required,
                server_owned: raw.flag("readOnly")
                    || property.schema.flag("readOnly")
                    || default
                        .and_then(Json::as_str)
                        .is_some_and(is_server_default),
                unique: primary_key,
                primary_key,
                inferred,
            });
        }
        resource
    }
}

/// The scalar `type` and whether the schema itself admits null
/// (`nullable`, `x-nullable`, a 3.1 `type` array containing `"null"`, or an
/// untyped `enum` listing `null`).
fn type_of(schema: &Json) -> (Option<&str>, bool) {
    let null = schema.flag("nullable") || schema.flag("x-nullable");
    match schema.get("type") {
        Some(Json::String(t)) => (Some(t.as_str()), null),
        Some(Json::Array(types)) => (
            types.iter().filter_map(Json::as_str).find(|t| *t != "null"),
            null || types.iter().any(|t| t.as_str() == Some("null")),
        ),
        _ => (
            None,
            null || schema.array("enum").iter().any(|v| matches!(v, Json::Null)),
        ),
    }
}

/// Whether a schema's own `type`, `enum` and `const` all accept null; a schema
/// that constrains none of them accepts anything.
fn admits_null(schema: &Json) -> bool {
    let typed = schema.flag("nullable")
        || schema.flag("x-nullable")
        || match schema.get("type") {
            Some(Json::String(t)) => t == "null",
            Some(Json::Array(types)) => types.iter().any(|t| t.as_str() == Some("null")),
            _ => true,
        };
    let null = |v: &Json| matches!(v, Json::Null);
    typed
        && (schema.get("enum").is_none() || schema.array("enum").iter().any(null))
        && schema.get("const").is_none_or(null)
}

/// PostgREST's reference annotation: `<fk table='organizations' column='id'/>`.
fn fk_target(description: &str) -> Option<String> {
    let rest = &description[description.find("<fk table='")? + "<fk table='".len()..];
    Some(rest[..rest.find('\'')?].to_string())
}

fn enum_name(property: &Property<'_>, key: &str, field: &str) -> String {
    if let Some(name) = property.ref_name {
        return snake(name);
    }
    match property.schema.str("format") {
        // PostgREST names the database enum type (`schema.type`) in `format`.
        Some(format) if format.contains('.') => {
            format.rsplit('.').next().unwrap_or(format).to_string()
        }
        _ => format!("{}_{field}", singular(key)),
    }
}

/// `false` = the document left the kind underspecified (marked `Kind`).
fn kind(property: &Property<'_>) -> (FieldKind, bool) {
    let format = property.schema.str("format").unwrap_or_default();
    let values = property.schema.array("enum");
    // Snapshot enums are string-labelled; a numeric enum keeps its scalar kind.
    // A `null` entry only admits null (stated by the type), it is not a label.
    let mut labels = values
        .iter()
        .filter(|v| !matches!(v, Json::Null))
        .peekable();
    if labels.peek().is_some() && labels.all(|v| v.as_str().is_some()) {
        return (FieldKind::Enum, true);
    }
    match property.ty {
        Some("boolean") => (FieldKind::Bool, true),
        Some("integer") => match format {
            "int32" | "integer" | "smallint" => (FieldKind::I32, true),
            "int64" | "bigint" => (FieldKind::I64, true),
            _ => (FieldKind::I64, false),
        },
        Some("number") => match format {
            "float" | "double" | "real" | "double precision" => (FieldKind::F64, true),
            "decimal" | "numeric" => (FieldKind::Decimal, true),
            _ => (FieldKind::Decimal, false),
        },
        Some("string") => match format {
            "uuid" => (FieldKind::Uuid, true),
            "date" => (FieldKind::Date, true),
            "time" | "time without time zone" => (FieldKind::Time, true),
            "date-time" | "timestamp with time zone" => (FieldKind::TimestampAware, true),
            "timestamp without time zone" => (FieldKind::TimestampNaive, true),
            "decimal" | "numeric" => (FieldKind::Decimal, true),
            "json" | "jsonb" => (FieldKind::Json, true),
            _ => (FieldKind::Text, true),
        },
        Some("object" | "array") => (FieldKind::Json, true),
        _ => (FieldKind::Json, false),
    }
}

#[cfg(test)]
mod tests {
    use super::{introspect, parse};
    use crate::introspect::Error;
    use crate::snapshot::model::{Aspect, FieldKind, Snapshot};

    fn doc(version: &str, properties: &str, required: &str) -> String {
        format!(
            r#"{{"openapi": "{version}", "info": {{"title": "T", "version": "1"}},
                "components": {{"schemas": {{"Widget": {{"type": "object", "required": [{required}],
                "properties": {{{properties}}}}}}}}}}}"#
        )
    }

    fn snapshot(text: &str) -> Snapshot {
        parse(text).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn omitted_nullability_is_conservative_and_marked() {
        let s = snapshot(&doc("3.0.3", r#""label": {"type": "string"}"#, ""));
        let field = &s.resources[0].fields[0];
        assert!(
            field.nullable,
            "optional without a null statement reads as nullable"
        );
        assert!(field.inferred.contains(&Aspect::Nullable));
    }

    #[test]
    fn stated_nullability_carries_no_marker() {
        for (version, property, required) in [
            (
                "3.0.3",
                r#""a": {"type": "string", "nullable": true}"#,
                r#""a""#,
            ),
            ("3.1.0", r#""a": {"type": ["string", "null"]}"#, r#""a""#),
            (
                "3.1.0",
                r#""a": {"anyOf": [{"type": "string"}, {"type": "null"}]}"#,
                "",
            ),
        ] {
            let s = snapshot(&doc(version, property, required));
            let field = &s.resources[0].fields[0];
            assert!(
                field.nullable && !field.inferred.contains(&Aspect::Nullable),
                "{property}"
            );
            assert_eq!(field.kind, FieldKind::Text);
        }
        let s = snapshot(&doc("3.1.0", r#""a": {"type": "string"}"#, r#""a""#));
        assert!(!s.resources[0].fields[0].nullable);
        assert!(
            !s.resources[0].fields[0]
                .inferred
                .contains(&Aspect::Nullable)
        );
    }

    #[test]
    fn formats_map_to_the_scalar_taxonomy() {
        let properties = r#""a": {"type": "integer", "format": "int32"}, "b": {"type": "integer"},
            "c": {"type": "number", "format": "double"}, "d": {"type": "number"},
            "e": {"type": "string", "format": "date-time"}, "f": {"type": "string", "format": "uuid"},
            "g": {"type": "object"}, "h": {"type": "string", "enum": ["x", "y"]},
            "i": {"type": "integer", "format": "int32", "enum": [1, 2]},
            "j": {"type": ["string", "null"], "enum": ["x", null]}"#;
        let s = snapshot(&doc("3.1.0", properties, ""));
        let kinds: Vec<(FieldKind, bool)> = s.resources[0]
            .fields
            .iter()
            .map(|f| (f.kind, f.inferred.contains(&Aspect::Kind)))
            .collect();
        assert_eq!(
            kinds,
            [
                (FieldKind::I32, false),
                (FieldKind::I64, true),
                (FieldKind::F64, false),
                (FieldKind::Decimal, true),
                (FieldKind::TimestampAware, false),
                (FieldKind::Uuid, false),
                (FieldKind::Json, false),
                (FieldKind::Enum, false),
                (FieldKind::I32, false),
                (FieldKind::Enum, false),
            ]
        );
        assert_eq!(
            s.resources[0].fields[7].enum_type.as_deref(),
            Some("widget_h")
        );
        assert_eq!(s.enums[0].variants, ["x", "y"]);
    }

    #[test]
    fn read_only_and_generated_defaults_are_server_owned() {
        let properties = r#""id": {"type": "string", "readOnly": true}, "at": {"type": "string", "default": "now()"},
            "plan": {"type": "string", "default": "free"}"#;
        let s = snapshot(&doc("3.0.3", properties, ""));
        let owned: Vec<bool> = s.resources[0]
            .fields
            .iter()
            .map(|f| f.server_owned)
            .collect();
        assert_eq!(owned, [true, true, false]);
    }

    #[test]
    fn unannotated_reference_shaped_field_is_marked_not_guessed() {
        let text = r#"{"openapi": "3.1.0", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "orgs": {"type": "object", "properties": {"id": {"type": "string"}}},
            "members": {"type": "object", "properties": {"org_id": {"type": "string"}}}}}}"#;
        let s = snapshot(text);
        let members = &s.resources[1];
        assert_eq!(members.relations, []);
        assert!(members.fields[0].inferred.contains(&Aspect::Relation));
    }

    #[test]
    fn referenced_nullability_and_type_arrays_carry_through() {
        let text = r##"{"openapi": "3.1.0", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "Stamp": {"type": ["string", "null"], "format": "date-time"},
            "Widget": {"type": "object", "required": ["at"],
                       "properties": {"at": {"$ref": "#/components/schemas/Stamp"}}}}}}"##;
        let s = snapshot(text);
        let field = &s.resources[0].fields[0];
        assert!(field.nullable && !field.inferred.contains(&Aspect::Nullable));
        assert_eq!(field.kind, FieldKind::TimestampAware);
        let narrowed = r##"{"openapi": "3.1.0", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "Stamp": {"type": ["string", "null"], "format": "date-time"},
            "Widget": {"type": "object", "required": ["at"],
                       "properties": {"at": {"$ref": "#/components/schemas/Stamp", "type": "string"}}}}}}"##;
        assert!(!snapshot(narrowed).resources[0].fields[0].nullable);
    }

    #[test]
    fn composed_resources_keep_every_member() {
        let text = r##"{"openapi": "3.0.3", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "Base": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string", "format": "uuid"}}},
            "Widget": {"allOf": [{"$ref": "#/components/schemas/Base"},
                                 {"type": "object", "required": ["label"], "properties": {"label": {"type": "string"}}}]}}}}"##;
        let s = snapshot(text);
        let widget = s
            .resources
            .iter()
            .find(|r| r.key == "widget")
            .unwrap_or_else(|| panic!("widget"));
        let fields: Vec<(&str, bool)> = widget
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.nullable))
            .collect();
        assert_eq!(fields, [("id", false), ("label", false)]);
    }

    #[test]
    fn composed_reference_keeps_sibling_members() {
        let text = r##"{"openapi": "3.1.0", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "Base": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string", "format": "uuid"}}},
            "Widget": {"allOf": [{"$ref": "#/components/schemas/Base",
                                  "required": ["label"], "properties": {"label": {"type": "string"}}}]}}}}"##;
        let s = snapshot(text);
        let widget = s
            .resources
            .iter()
            .find(|r| r.key == "widget")
            .unwrap_or_else(|| panic!("widget"));
        let fields: Vec<(&str, bool)> = widget
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.nullable))
            .collect();
        assert_eq!(fields, [("id", false), ("label", false)]);
    }

    #[test]
    fn untyped_enum_listing_null_admits_null() {
        let s = snapshot(&doc("3.1.0", r#""s": {"enum": ["draft", null]}"#, r#""s""#));
        let field = &s.resources[0].fields[0];
        assert!(field.nullable && field.kind == FieldKind::Enum);
    }

    #[test]
    fn narrowing_an_unconstrained_reference_keeps_null() {
        let text = r##"{"openapi": "3.1.0", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "Any": {},
            "Widget": {"type": "object", "required": ["at"],
                       "properties": {"at": {"$ref": "#/components/schemas/Any", "type": ["string", "null"]}}}}}}"##;
        assert!(snapshot(text).resources[0].fields[0].nullable);
    }

    #[test]
    fn openapi_3_0_ignores_reference_siblings() {
        let text = r##"{"openapi": "3.0.3", "info": {"title": "T", "version": "1"}, "components": {"schemas": {
            "Stamp": {"type": "string", "format": "date-time"},
            "Base": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string", "format": "uuid"}}},
            "Widget": {"allOf": [{"$ref": "#/components/schemas/Base",
                                  "required": ["at"], "properties": {"label": {"type": "string"}}},
                                 {"type": "object", "properties": {"at": {"$ref": "#/components/schemas/Stamp", "nullable": true}}}]}}}}"##;
        let s = snapshot(text);
        let widget = s
            .resources
            .iter()
            .find(|r| r.key == "widget")
            .unwrap_or_else(|| panic!("widget"));
        let fields: Vec<(&str, bool, bool)> = widget
            .fields
            .iter()
            .map(|f| {
                (
                    f.name.as_str(),
                    f.nullable,
                    f.inferred.contains(&Aspect::Nullable),
                )
            })
            .collect();
        assert_eq!(fields, [("id", false, false), ("at", true, true)]);
    }

    #[test]
    fn reference_siblings_intersect_on_null() {
        let field = |target: &str, sibling: &str| {
            let text = format!(
                r##"{{"openapi": "3.1.0", "info": {{"title": "T", "version": "1"}}, "components": {{"schemas": {{
                    "Target": {target},
                    "Widget": {{"type": "object", "required": ["at"],
                               "properties": {{"at": {{"$ref": "#/components/schemas/Target"{sibling}}}}}}}}}}}}}"##
            );
            snapshot(&text).resources[0].fields[0].nullable
        };
        assert!(!field(
            r#"{"const": "x"}"#,
            r#", "type": ["string", "null"]"#
        ));
        assert!(!field(
            r#"{"type": "string"}"#,
            r#", "enum": ["draft", null]"#
        ));
        assert!(field(
            r#"{"type": ["string", "null"]}"#,
            r#", "enum": ["draft", null]"#
        ));
        assert!(!field(r#"{"type": "string", "enum": ["a", "b"]}"#, ""));
    }

    #[test]
    fn unsupported_documents_are_rejected() {
        assert!(parse(r#"{"openapi": "4.0.0"}"#).is_err());
        assert!(parse("openapi: 4.0.0").is_err());
        assert!(parse("openapi: [unclosed").is_err());
        assert!(matches!(
            introspect("/nonexistent/openapi.json"),
            Err(Error::Source(_))
        ));
        assert!(matches!(
            introspect("ftp://example.invalid/openapi.json"),
            Err(Error::Usage(_))
        ));
        assert!(matches!(
            introspect("https://127.0.0.1:1/openapi.json"),
            Err(Error::Source(_))
        ));
        assert!(matches!(
            introspect("http://127.0.0.1:1/"),
            Err(Error::Source(_))
        ));
    }

    #[test]
    fn json_and_yaml_emit_byte_identical_snapshots() {
        const JSON_DOC: &str = r##"{
            "openapi": "3.1.0",
            "info": {"title": "Catalog", "version": "1.2.0"},
            "paths": {"/widgets": {"get": {"responses": {"200": {
                "description": "ok",
                "content": {"application/json": {"schema": {
                    "type": "array",
                    "items": {"$ref": "#/components/schemas/Widget"}
                }}}
            }}}}},
            "components": {"schemas": {
                "WidgetStatus": {"type": "string", "enum": ["draft", "active", "archived"]},
                "Widget": {
                    "type": "object",
                    "required": ["id", "zeta", "alpha", "status", "created_at"],
                    "properties": {
                        "id": {"type": "string", "format": "uuid", "readOnly": true},
                        "zeta": {"type": "string"},
                        "alpha": {"type": "number", "format": "decimal"},
                        "status": {"$ref": "#/components/schemas/WidgetStatus"},
                        "note": {"type": ["string", "null"]},
                        "created_at": {"type": "string", "format": "date-time", "readOnly": true}
                    }
                }
            }}
        }"##;
        const YAML_DOC: &str = r##"
openapi: "3.1.0"
info: { title: Catalog, version: "1.2.0" }
paths:
  /widgets:
    get:
      responses:
        200:
          description: ok
          content:
            application/json:
              schema:
                type: array
                items: { $ref: "#/components/schemas/Widget" }
components:
  schemas:
    WidgetStatus: { type: string, enum: [draft, active, archived] }
    Widget:
      type: object
      required: [id, zeta, alpha, status, created_at]
      properties:
        id: { type: string, format: uuid, readOnly: true }
        zeta: { type: string }
        alpha: { type: number, format: decimal }
        status: { $ref: "#/components/schemas/WidgetStatus" }
        note: { type: [string, "null"] }
        created_at: { type: string, format: date-time, readOnly: true }
"##;
        let mut from_json = parse(JSON_DOC).expect("parse json");
        from_json.canonicalize();
        let mut from_yaml = parse(YAML_DOC).expect("parse yaml");
        from_yaml.canonicalize();

        let emitted_json = crate::snapshot::emit::emit(&from_json);
        let emitted_yaml = crate::snapshot::emit::emit(&from_yaml);
        assert_eq!(emitted_json, emitted_yaml);
        let field_names: Vec<&str> = from_yaml.resources[0]
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(
            field_names,
            ["id", "zeta", "alpha", "status", "note", "created_at"]
        );
    }

    #[test]
    fn https_spec_url_succeeds_with_trusted_cert_and_rejects_untrusted() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::thread;

        let certified =
            rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).expect("rcgen");
        let cert_der = certified.cert.der().clone();
        let key_der =
            rustls::pki_types::PrivateKeyDer::Pkcs8(certified.signing_key.serialize_der().into());
        let server_config = Arc::new(
            rustls::ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(vec![cert_der.clone()], key_der)
                .expect("server cert"),
        );

        let body = "openapi: '3.1.0'\ninfo:\n  title: Secure\n  version: '1'\ncomponents:\n  schemas:\n    Item:\n      type: object\n      required: [id]\n      properties:\n        id:\n          type: string\n          format: uuid\n";
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind https");
        let port = listener.local_addr().expect("local addr").port();

        let server_cfg_clone = Arc::clone(&server_config);
        let handle = thread::spawn(move || {
            for _ in 0..2 {
                let Ok((tcp, _)) = listener.accept() else {
                    return;
                };
                let conn =
                    rustls::ServerConnection::new(Arc::clone(&server_cfg_clone)).expect("conn");
                let mut stream = rustls::StreamOwned::new(conn, tcp);
                let mut req = [0u8; 2048];
                if stream.read(&mut req).is_err() {
                    continue;
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/yaml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });

        let url = format!("https://localhost:{port}/openapi.yaml");
        let trusted = ureq::tls::RootCerts::new_with_certs(&[ureq::tls::Certificate::from_der(
            cert_der.as_ref(),
        )
        .to_owned()]);
        let fetched = super::http::get_with_roots(&url, trusted).expect("https fetch");
        let snap = parse(&fetched).expect("parse fetched yaml");
        assert_eq!(snap.resources.len(), 1);
        assert_eq!(snap.resources[0].key, "item");

        // Untrusted (default webpki roots) must fail with Error::Source (exit 2).
        let untrusted_err = introspect(&url).expect_err("self-signed cert must be rejected");
        assert!(matches!(untrusted_err, Error::Source(_)));

        let _ = handle.join();
    }

    /// The PostgREST-generated description of the showcase backend reads
    /// with the same types, keys, server ownership and relations as the
    /// catalog frontend reads the normative DDL.
    #[test]
    fn showcase_generated_description() {
        let text = include_str!("../../../tests/fixtures/equivalence/showcase/openapi.json");
        let s = snapshot(text);
        let keys: Vec<&str> = s.resources.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["organizations", "users", "tickets"]);
        let users = &s.resources[1];
        let shape: Vec<(&str, FieldKind, bool, bool)> = users
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.kind, f.nullable, f.server_owned))
            .collect();
        assert_eq!(
            shape,
            [
                ("id", FieldKind::Uuid, false, true),
                ("org_id", FieldKind::Uuid, false, false),
                ("name", FieldKind::Text, false, false),
                ("email", FieldKind::Text, false, false),
                ("status", FieldKind::Enum, false, false),
                ("last_seen_at", FieldKind::TimestampAware, true, false),
                ("created_at", FieldKind::TimestampAware, false, true),
            ]
        );
        assert!(users.fields[0].primary_key);
        assert_eq!(users.fields[4].enum_type.as_deref(), Some("user_status"));
        assert_eq!(users.fields[5].inferred, [Aspect::Nullable, Aspect::Unique]);
        let relations: Vec<(&str, &str)> = s.resources[2]
            .relations
            .iter()
            .map(|r| (r.via.as_str(), r.target_key.as_str()))
            .collect();
        assert_eq!(
            relations,
            [("org_id", "organizations"), ("assignee_id", "users")]
        );
        let mut enums: Vec<&str> = s.enums.iter().map(|e| e.name.as_str()).collect();
        enums.sort_unstable();
        assert_eq!(enums, ["ticket_priority", "user_status"]);
    }
}
