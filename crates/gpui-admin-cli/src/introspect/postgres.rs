//! Catalog frontend: reads one PostgreSQL schema (tables, columns, types,
//! nullability, server-owned defaults, primary/unique keys, enums, foreign
//! keys) into the neutral model. Credentials come from `--url` or the
//! standard `PG*` environment variables and are never written anywhere.

use std::time::Duration;

use postgres::config::SslMode;
use postgres::{Client, Config, NoTls};

use super::{Error, is_server_default};
use crate::snapshot::model::{
    Aspect, EnumType, Field, FieldKind, Relation, Resource, Snapshot, Source,
};

const COLUMNS: &str = "
select c.relname::text, a.attname::text, t.typname::text, t.typtype::text, t.typcategory::text,
       a.attnotnull, pg_get_expr(d.adbin, d.adrelid), a.attidentity::text, a.attgenerated::text,
       exists(select 1 from pg_constraint k where k.conrelid = c.oid and k.contype = 'p'
              and a.attnum = any(k.conkey)),
       exists(select 1 from pg_constraint k where k.conrelid = c.oid and k.contype in ('p', 'u')
              and k.conkey = array[a.attnum])
from pg_class c
join pg_namespace n on n.oid = c.relnamespace
join pg_attribute a on a.attrelid = c.oid and a.attnum > 0 and not a.attisdropped
join pg_type t on t.oid = a.atttypid
left join pg_attrdef d on d.adrelid = c.oid and d.adnum = a.attnum
where n.nspname = $1 and c.relkind in ('r', 'p')
order by c.relname, a.attnum";

const ENUMS: &str = "
select t.typname::text, e.enumlabel::text
from pg_enum e
join pg_type t on t.oid = e.enumtypid
where t.oid in (select a.atttypid from pg_attribute a
                join pg_class c on c.oid = a.attrelid
                join pg_namespace n on n.oid = c.relnamespace
                where n.nspname = $1 and c.relkind in ('r', 'p'))
order by t.typname, e.enumsortorder";

/// Single-column foreign keys to tables of the same schema; composite keys
/// have no neutral representation and other schemas are not captured.
const FOREIGN_KEYS: &str = "
select c.relname::text, a.attname::text, f.relname::text
from pg_constraint k
join pg_class c on c.oid = k.conrelid
join pg_namespace n on n.oid = c.relnamespace
join pg_class f on f.oid = k.confrelid
join pg_attribute a on a.attrelid = c.oid and a.attnum = k.conkey[1]
where n.nspname = $1 and k.contype = 'f' and cardinality(k.conkey) = 1
  and f.relnamespace = n.oid
order by c.relname, a.attnum, f.relname";

/// Builds the connection config from `--url` or the `PG*` environment.
pub(crate) fn config(url: Option<&str>) -> Result<Config, Error> {
    let mut config = if let Some(url) = url {
        url.parse::<Config>()
            .map_err(|e| Error::Usage(format!("invalid --url: {e}")))?
    } else {
        {
            let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
            let mut config = Config::new();
            config.host(&env("PGHOST").unwrap_or_else(|| "localhost".into()));
            if let Some(port) = env("PGPORT") {
                config.port(
                    port.parse()
                        .map_err(|_| Error::Usage(format!("invalid PGPORT {port:?}")))?,
                );
            }
            let user = env("PGUSER")
                .or_else(|| env("USER"))
                .unwrap_or_else(|| "postgres".into());
            config.dbname(&env("PGDATABASE").unwrap_or_else(|| user.clone()));
            config.user(&user);
            if let Some(password) = env("PGPASSWORD") {
                config.password(password);
            }
            if let Some(mode) = env("PGSSLMODE") {
                config.ssl_mode(match mode.as_str() {
                    "disable" => SslMode::Disable,
                    "allow" | "prefer" => SslMode::Prefer,
                    "require" | "verify-ca" | "verify-full" => SslMode::Require,
                    _ => return Err(Error::Usage(format!("invalid PGSSLMODE {mode:?}"))),
                });
            }
            config
        }
    };
    if config.get_connect_timeout().is_none() {
        config.connect_timeout(Duration::from_secs(10));
    }
    Ok(config)
}

/// Reads `schema` through `config` into a Snapshot.
pub(crate) fn introspect(config: &Config, schema: &str) -> Result<Snapshot, Error> {
    let mut client = config.connect(NoTls).map_err(|e| {
        let hint = if config.get_ssl_mode() == SslMode::Require {
            " (TLS is not supported yet; sslmode=require refuses a plaintext connection)"
        } else {
            ""
        };
        Error::Source(format!("cannot connect to PostgreSQL: {e}{hint}"))
    })?;
    read(&mut client, schema)
}

fn read(client: &mut Client, schema: &str) -> Result<Snapshot, Error> {
    let query = |client: &mut Client, sql: &str| {
        client
            .query(sql, &[&schema])
            .map_err(|e| Error::Source(format!("reading the catalog: {e}")))
    };
    let found: bool = client
        .query_one(
            "select exists(select 1 from pg_namespace where nspname = $1)",
            &[&schema],
        )
        .map_err(|e| Error::Source(format!("reading the catalog: {e}")))?
        .get(0);
    if !found {
        return Err(Error::Usage(format!("schema {schema:?} does not exist")));
    }
    let mut snapshot = Snapshot {
        source: Source::Postgres {
            schema: schema.to_string(),
        },
        binding: "default".into(),
        enums: Vec::new(),
        resources: Vec::new(),
    };
    for row in query(client, ENUMS)? {
        let (name, label): (String, String) = (row.get(0), row.get(1));
        match snapshot.enums.last_mut() {
            Some(last) if last.name == name => last.variants.push(label),
            _ => snapshot.enums.push(EnumType {
                name,
                variants: vec![label],
            }),
        }
    }
    for row in query(client, COLUMNS)? {
        let table: String = row.get(0);
        if snapshot.resources.last().is_none_or(|r| r.key != table) {
            snapshot.resources.push(Resource {
                key: table,
                fields: Vec::new(),
                relations: Vec::new(),
            });
        }
        let (typname, typtype, typcategory): (String, String, String) =
            (row.get(2), row.get(3), row.get(4));
        let default: Option<String> = row.get(6);
        let (identity, generated): (String, String) = (row.get(7), row.get(8));
        let (kind, exact) = kind(&typname, &typtype, &typcategory);
        let field = Field {
            name: row.get(1),
            kind,
            enum_type: (kind == FieldKind::Enum).then_some(typname),
            nullable: !row.get::<_, bool>(5),
            server_owned: !identity.is_empty()
                || !generated.is_empty()
                || default.as_deref().is_some_and(is_server_default),
            unique: row.get(10),
            primary_key: row.get(9),
            inferred: if exact {
                Vec::new()
            } else {
                vec![Aspect::Kind]
            },
        };
        if let Some(resource) = snapshot.resources.last_mut() {
            resource.fields.push(field);
        }
    }
    for row in query(client, FOREIGN_KEYS)? {
        let (table, via, target_key): (String, String, String) =
            (row.get(0), row.get(1), row.get(2));
        if let Some(resource) = snapshot.resources.iter_mut().find(|r| r.key == table) {
            resource.relations.push(Relation { via, target_key });
        }
    }
    Ok(snapshot)
}

/// Maps a catalog type onto the format-2 taxonomy. `false` = no faithful kind
/// exists; the field is captured as the conservative kind and marked.
fn kind(typname: &str, typtype: &str, typcategory: &str) -> (FieldKind, bool) {
    if typtype == "e" {
        return (FieldKind::Enum, true);
    }
    if typcategory == "A" {
        return (FieldKind::Json, false);
    }
    let kind = match typname {
        "bool" => FieldKind::Bool,
        "int2" | "int4" => FieldKind::I32,
        "int8" => FieldKind::I64,
        "float4" | "float8" => FieldKind::F64,
        "numeric" | "money" => FieldKind::Decimal,
        "text" | "varchar" | "bpchar" | "name" | "citext" => FieldKind::Text,
        "date" => FieldKind::Date,
        "time" => FieldKind::Time,
        "timestamp" => FieldKind::TimestampNaive,
        "timestamptz" => FieldKind::TimestampAware,
        "uuid" => FieldKind::Uuid,
        "json" | "jsonb" => FieldKind::Json,
        _ => return (FieldKind::Text, false),
    };
    (kind, true)
}

#[cfg(test)]
mod tests {
    use super::{config, introspect, kind};
    use crate::snapshot::model::{FieldKind, Snapshot};

    /// The compose fixture (`gpui-admin showcase up`).
    const SHOWCASE_URL: &str =
        "postgres://postgres:postgres@localhost:5432/showcase?connect_timeout=3";

    fn showcase() -> Option<Snapshot> {
        let url = std::env::var("GPUI_ADMIN_TEST_PG_URL").unwrap_or_else(|_| SHOWCASE_URL.into());
        let config = config(Some(&url)).unwrap_or_else(|e| panic!("{e}"));
        match introspect(&config, "showcase") {
            Ok(snapshot) => Some(snapshot),
            Err(error) => {
                eprintln!(
                    "SKIPPED: showcase fixture unreachable ({error}); run `gpui-admin showcase up`"
                );
                None
            }
        }
    }

    #[test]
    fn maps_catalog_types() {
        assert_eq!(
            kind("timestamptz", "b", "D"),
            (FieldKind::TimestampAware, true)
        );
        assert_eq!(
            kind("timestamp", "b", "D"),
            (FieldKind::TimestampNaive, true)
        );
        assert_eq!(kind("numeric", "b", "N"), (FieldKind::Decimal, true));
        assert_eq!(kind("user_status", "e", "E"), (FieldKind::Enum, true));
        assert_eq!(kind("_int4", "b", "A"), (FieldKind::Json, false));
        assert_eq!(kind("bytea", "b", "U"), (FieldKind::Text, false));
    }

    #[test]
    fn showcase_fixture_server_owned_enums_and_relations() {
        let Some(snapshot) = showcase() else { return };
        let keys: Vec<&str> = snapshot.resources.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["organizations", "tickets", "users"]);
        for resource in &snapshot.resources {
            let owned: Vec<&str> = resource
                .fields
                .iter()
                .filter(|f| f.server_owned)
                .map(|f| f.name.as_str())
                .collect();
            let expected: &[&str] = if resource.key == "tickets" {
                &["id", "created_at", "updated_at"]
            } else {
                &["id", "created_at"]
            };
            assert_eq!(owned, expected, "{}", resource.key);
            assert!(
                resource.fields.iter().all(|f| f.inferred.is_empty()),
                "catalog states everything"
            );
        }
        let enums: Vec<(&str, usize)> = snapshot
            .enums
            .iter()
            .map(|e| (e.name.as_str(), e.variants.len()))
            .collect();
        assert_eq!(enums, [("ticket_priority", 4), ("user_status", 3)]);
        let relations: Vec<(&str, &str, &str)> = snapshot
            .resources
            .iter()
            .flat_map(|r| {
                r.relations
                    .iter()
                    .map(move |rel| (r.key.as_str(), rel.via.as_str(), rel.target_key.as_str()))
            })
            .collect();
        assert_eq!(
            relations,
            [
                ("tickets", "org_id", "organizations"),
                ("tickets", "assignee_id", "users"),
                ("users", "org_id", "organizations")
            ]
        );
        let users = &snapshot.resources[2];
        let field = |name: &str| {
            users
                .fields
                .iter()
                .find(|f| f.name == name)
                .unwrap_or_else(|| panic!("{name}"))
        };
        assert!(field("email").unique && !field("email").nullable);
        assert!(field("id").primary_key && field("id").unique);
        assert!(field("last_seen_at").nullable);
        assert_eq!(field("last_seen_at").kind, FieldKind::TimestampAware);
        assert_eq!(field("status").enum_type.as_deref(), Some("user_status"));
        assert!(
            !field("status").server_owned,
            "a constant default stays client-settable"
        );
    }

    #[test]
    fn missing_schema_is_a_usage_error_not_an_empty_capture() {
        let Some(_) = showcase() else { return };
        let url = std::env::var("GPUI_ADMIN_TEST_PG_URL").unwrap_or_else(|_| SHOWCASE_URL.into());
        let config = config(Some(&url)).unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            introspect(&config, "no_such_schema"),
            Err(super::Error::Usage(_))
        ));
    }

    #[test]
    fn unreachable_source_is_a_source_error() {
        let config = config(Some("postgres://nobody@127.0.0.1:1/none?connect_timeout=1"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            introspect(&config, "public"),
            Err(super::Error::Source(_))
        ));
    }

    #[test]
    fn required_tls_is_never_downgraded() {
        let config = config(Some(
            "postgres://nobody@127.0.0.1:5432/none?sslmode=require&connect_timeout=1",
        ))
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            introspect(&config, "public"),
            Err(super::Error::Source(_))
        ));
    }

    #[test]
    fn malformed_url_is_a_usage_error() {
        assert!(matches!(
            config(Some("postgres://[bad")),
            Err(super::Error::Usage(_))
        ));
    }
}
