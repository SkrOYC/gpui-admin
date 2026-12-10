//! An order-preserving JSON value: property order is Snapshot field order.

use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use yaml_rust2::{Yaml, YamlLoader};

#[derive(Debug, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Parses a JSON or YAML document into the order-preserving `Json` tree.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if let Ok(doc) = serde_json::from_str::<Self>(text) {
            return Ok(doc);
        }
        let docs = YamlLoader::load_from_str(text)
            .map_err(|e| format!("not a JSON or YAML API description: {e}"))?;
        let Some(first) = docs.into_iter().next() else {
            return Err("empty API description".into());
        };
        from_yaml(first)
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Self::String(s)) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn flag(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Self::Bool(true)))
    }

    pub(crate) fn array(&self, key: &str) -> &[Json] {
        match self.get(key) {
            Some(Self::Array(items)) => items,
            _ => &[],
        }
    }

    pub(crate) fn entries(&self, key: &str) -> &[(String, Json)] {
        match self.get(key) {
            Some(Self::Object(entries)) => entries,
            _ => &[],
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_bool<E>(self, v: bool) -> Result<Json, E> {
        Ok(Json::Bool(v))
    }

    #[allow(clippy::cast_precision_loss)]
    fn visit_i64<E>(self, v: i64) -> Result<Json, E> {
        Ok(Json::Number(v as f64))
    }

    #[allow(clippy::cast_precision_loss)]
    fn visit_u64<E>(self, v: u64) -> Result<Json, E> {
        Ok(Json::Number(v as f64))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Json, E> {
        Ok(Json::Number(v))
    }

    fn visit_str<E>(self, v: &str) -> Result<Json, E> {
        Ok(Json::String(v.to_string()))
    }

    fn visit_string<E>(self, v: String) -> Result<Json, E> {
        Ok(Json::String(v))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(Json::Object(entries))
    }
}

#[allow(clippy::cast_precision_loss)]
fn from_yaml(value: Yaml) -> Result<Json, String> {
    match value {
        Yaml::Null | Yaml::BadValue => Ok(Json::Null),
        Yaml::Boolean(b) => Ok(Json::Bool(b)),
        Yaml::Integer(i) => Ok(Json::Number(i as f64)),
        Yaml::Real(s) => s
            .parse::<f64>()
            .map(Json::Number)
            .map_err(|e| format!("invalid YAML number {s:?}: {e}")),
        Yaml::String(s) => Ok(Json::String(s)),
        Yaml::Array(items) => items
            .into_iter()
            .map(from_yaml)
            .collect::<Result<Vec<_>, _>>()
            .map(Json::Array),
        Yaml::Hash(map) => map
            .into_iter()
            .map(|(k, v)| Ok((yaml_key(k)?, from_yaml(v)?)))
            .collect::<Result<Vec<_>, String>>()
            .map(Json::Object),
        Yaml::Alias(_) => Err("unresolved YAML alias".into()),
    }
}

fn yaml_key(key: Yaml) -> Result<String, String> {
    match key {
        Yaml::String(s) | Yaml::Real(s) => Ok(s),
        Yaml::Integer(i) => Ok(i.to_string()),
        Yaml::Boolean(b) => Ok(b.to_string()),
        Yaml::Null => Ok("null".into()),
        _ => Err("YAML mapping key must be a scalar".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::Json;

    #[test]
    fn preserves_property_order() {
        let json: Json =
            serde_json::from_str(r#"{"z": 1, "a": [true, null], "m": "x"}"#).unwrap_or(Json::Null);
        let keys: Vec<&str> = match &json {
            Json::Object(entries) => entries.iter().map(|(k, _)| k.as_str()).collect(),
            _ => Vec::new(),
        };
        assert_eq!(keys, ["z", "a", "m"]);
        assert_eq!(json.array("a"), [Json::Bool(true), Json::Null]);
        assert_eq!(json.str("m"), Some("x"));
    }

    #[test]
    fn yaml_preserves_property_order_identically_to_json() {
        let json = Json::parse(r#"{"z": 1, "a": [true, null], "m": "x", "200": {"ok": false}}"#)
            .expect("json");
        let yaml =
            Json::parse("z: 1\na:\n  - true\n  - null\nm: x\n200:\n  ok: false\n").expect("yaml");
        assert_eq!(yaml, json);
    }
}
