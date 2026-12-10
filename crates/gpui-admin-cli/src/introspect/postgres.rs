//! Catalog frontend: reads one PostgreSQL schema (tables, columns, types,
//! nullability, server-owned defaults, primary/unique keys, enums, foreign
//! keys) into the neutral model. Credentials come from `--url` or the
//! standard `PG*` environment variables and are never written anywhere.

use std::sync::Arc;
use std::time::Duration;

use postgres::config::SslMode;
use postgres::{Client, Config};
use tokio_postgres_rustls::MakeRustlsConnect;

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
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let mut config = if let Some(url) = url {
        let (normalized, url_sslmode) = normalize_url_sslmode(url)?;
        let mut config = normalized
            .parse::<Config>()
            .map_err(|e| Error::Usage(format!("invalid --url: {e}")))?;
        if let Some(mode) = url_sslmode {
            config.ssl_mode(mode);
        } else if let Some(mode) = env("PGSSLMODE") {
            config.ssl_mode(parse_sslmode(&mode, "PGSSLMODE")?);
        }
        config
    } else {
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
            config.ssl_mode(parse_sslmode(&mode, "PGSSLMODE")?);
        }
        config
    };
    if config.get_connect_timeout().is_none() {
        config.connect_timeout(Duration::from_secs(10));
    }
    Ok(config)
}

fn parse_sslmode(mode: &str, source: &str) -> Result<SslMode, Error> {
    match mode {
        "disable" => Ok(SslMode::Disable),
        "allow" | "prefer" => Ok(SslMode::Prefer),
        "require" | "verify-ca" | "verify-full" => Ok(SslMode::Require),
        _ => Err(Error::Usage(format!("invalid {source} {mode:?}"))),
    }
}

/// Maps libpq `sslmode` values that `postgres::Config::from_str` does not
/// recognize (`allow`, `verify-ca`, `verify-full`) onto `prefer` / `require`
/// while preserving credentials untouched and never echoing the URL on error.
fn normalize_url_sslmode(url: &str) -> Result<(String, Option<SslMode>), Error> {
    if let Some((base, query)) = url.split_once('?') {
        let mut parsed = None;
        let mut pairs = Vec::new();
        for pair in query.split('&') {
            if let Some(value) = pair.strip_prefix("sslmode=") {
                let mode = parse_sslmode(value, "sslmode")?;
                parsed = Some(mode);
                pairs.push(format!("sslmode={}", sslmode_wire_name(mode)));
            } else {
                pairs.push(pair.to_string());
            }
        }
        return Ok((format!("{base}?{}", pairs.join("&")), parsed));
    }
    let mut parsed = None;
    let mut tokens = Vec::new();
    for token in url.split_whitespace() {
        if let Some(value) = token.strip_prefix("sslmode=") {
            let trimmed = value.trim_matches('\'');
            let mode = parse_sslmode(trimmed, "sslmode")?;
            parsed = Some(mode);
            tokens.push(format!("sslmode={}", sslmode_wire_name(mode)));
        } else {
            tokens.push(token.to_string());
        }
    }
    if parsed.is_some() {
        return Ok((tokens.join(" "), parsed));
    }
    Ok((url.to_string(), None))
}

fn sslmode_wire_name(mode: SslMode) -> &'static str {
    match mode {
        SslMode::Disable => "disable",
        SslMode::Require => "require",
        _ => "prefer",
    }
}

fn default_tls_config() -> Result<rustls::ClientConfig, Error> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let native = rustls_native_certs::load_native_certs();
    roots.add_parsable_certificates(native.certs);
    tls_config_with_roots(roots)
}

fn tls_config_with_roots(roots: rustls::RootCertStore) -> Result<rustls::ClientConfig, Error> {
    rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Source(format!("configuring TLS: {e}")))
        .map(|builder| builder.with_root_certificates(roots).with_no_client_auth())
}

/// Reads `schema` through `config` into a Snapshot.
pub(crate) fn introspect(config: &Config, schema: &str) -> Result<Snapshot, Error> {
    let tls_config = default_tls_config()?;
    introspect_with_tls(config, schema, tls_config)
}

fn introspect_with_tls(
    config: &Config,
    schema: &str,
    tls_config: rustls::ClientConfig,
) -> Result<Snapshot, Error> {
    let tls = MakeRustlsConnect::new(tls_config);
    let mut client = config
        .connect(tls)
        .map_err(|e| Error::Source(format!("cannot connect to PostgreSQL: {e}")))?;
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

    #[test]
    fn sslmode_values_are_honored_and_validated() {
        use postgres::config::SslMode;

        for (mode, expected) in [
            ("disable", SslMode::Disable),
            ("allow", SslMode::Prefer),
            ("prefer", SslMode::Prefer),
            ("require", SslMode::Require),
            ("verify-ca", SslMode::Require),
            ("verify-full", SslMode::Require),
        ] {
            let url = format!("postgres://user:secret@localhost:5432/db?sslmode={mode}");
            let cfg = config(Some(&url)).unwrap_or_else(|e| panic!("{mode}: {e}"));
            assert_eq!(cfg.get_ssl_mode(), expected, "{mode}");
        }
        let err = config(Some(
            "postgres://user:secret@localhost:5432/db?sslmode=bogus",
        ))
        .expect_err("invalid sslmode must fail");
        assert!(matches!(err, super::Error::Usage(_)));
        assert!(
            !err.to_string().contains("secret"),
            "credentials must never appear in error messages"
        );
    }

    /// Minimal PostgreSQL v3 wire-protocol test server supporting optional
    /// rustls TLS upgrade and the four catalog queries `read()` issues.
    mod mock_pg {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread;

        use rustls::pki_types::CertificateDer;
        use rustls::{RootCertStore, ServerConfig, ServerConnection, StreamOwned};

        const SSL_REQUEST_CODE: u32 = 80_877_103;
        const OID_BOOL: u32 = 16;
        const OID_TEXT: u32 = 25;

        pub(super) struct MockServer {
            pub(super) port: u16,
            pub(super) roots: RootCertStore,
            pub(super) tls_completed: Arc<AtomicBool>,
            pub(super) received_plaintext_startup: Arc<AtomicBool>,
            handle: Option<thread::JoinHandle<()>>,
        }

        impl Drop for MockServer {
            fn drop(&mut self) {
                if let Some(handle) = self.handle.take() {
                    let _ = handle.join();
                }
            }
        }

        pub(super) fn spawn(offer_tls: bool) -> MockServer {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock pg");
            let port = listener.local_addr().expect("local addr").port();

            let certified =
                rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).expect("rcgen");
            let cert_der: CertificateDer<'static> = certified.cert.der().clone();
            let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(
                certified.signing_key.serialize_der().into(),
            );

            let mut roots = RootCertStore::empty();
            roots.add(cert_der.clone()).expect("add test root");

            let server_config = Arc::new(
                ServerConfig::builder_with_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .with_safe_default_protocol_versions()
                .expect("server protocol versions")
                .with_no_client_auth()
                .with_single_cert(vec![cert_der], key_der)
                .expect("server cert"),
            );

            let tls_completed = Arc::new(AtomicBool::new(false));
            let received_plaintext_startup = Arc::new(AtomicBool::new(false));
            let tls_flag = Arc::clone(&tls_completed);
            let plain_flag = Arc::clone(&received_plaintext_startup);

            let handle = thread::spawn(move || {
                let Ok((mut tcp, _)) = listener.accept() else {
                    return;
                };
                let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                let Some((first_len, first_code)) = read_startup_header(&mut tcp) else {
                    return;
                };
                if first_code == SSL_REQUEST_CODE {
                    if offer_tls {
                        if tcp.write_all(b"S").is_err() || tcp.flush().is_err() {
                            return;
                        }
                        let conn = ServerConnection::new(server_config).expect("server conn");
                        let mut tls_stream = StreamOwned::new(conn, tcp);
                        let Some((len, _)) = read_startup_header(&mut tls_stream) else {
                            return;
                        };
                        if discard(&mut tls_stream, len.saturating_sub(8)).is_err() {
                            return;
                        }
                        tls_flag.store(true, Ordering::SeqCst);
                        serve_session(&mut tls_stream);
                    } else {
                        let _ = tcp.write_all(b"N");
                        let _ = tcp.flush();
                        let Some((len, _)) = read_startup_header(&mut tcp) else {
                            return;
                        };
                        plain_flag.store(true, Ordering::SeqCst);
                        if discard(&mut tcp, len.saturating_sub(8)).is_err() {
                            return;
                        }
                        serve_session(&mut tcp);
                    }
                } else {
                    plain_flag.store(true, Ordering::SeqCst);
                    if discard(&mut tcp, first_len.saturating_sub(8)).is_err() {
                        return;
                    }
                    serve_session(&mut tcp);
                }
            });

            MockServer {
                port,
                roots,
                tls_completed,
                received_plaintext_startup,
                handle: Some(handle),
            }
        }

        fn read_startup_header<R: Read>(stream: &mut R) -> Option<(usize, u32)> {
            let mut hdr = [0u8; 8];
            stream.read_exact(&mut hdr).ok()?;
            let len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
            let code = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
            Some((len, code))
        }

        fn discard<R: Read>(stream: &mut R, n: usize) -> std::io::Result<()> {
            let mut buf = vec![0u8; n];
            stream.read_exact(&mut buf)
        }

        fn send_msg<W: Write>(stream: &mut W, tag: u8, payload: &[u8]) -> std::io::Result<()> {
            let len = u32::try_from(payload.len() + 4).expect("msg len");
            stream.write_all(&[tag])?;
            stream.write_all(&len.to_be_bytes())?;
            stream.write_all(payload)?;
            Ok(())
        }

        fn write_row_desc<W: Write>(stream: &mut W, cols: &[(&str, u32)]) -> std::io::Result<()> {
            let mut p = Vec::new();
            p.extend_from_slice(&u16::try_from(cols.len()).expect("col count").to_be_bytes());
            for &(name, oid) in cols {
                p.extend_from_slice(name.as_bytes());
                p.push(0);
                p.extend_from_slice(&0u32.to_be_bytes()); // table oid
                p.extend_from_slice(&0u16.to_be_bytes()); // col attr
                p.extend_from_slice(&oid.to_be_bytes()); // type oid
                let size: i16 = if oid == OID_BOOL { 1 } else { -1 };
                p.extend_from_slice(&size.to_be_bytes());
                p.extend_from_slice(&(-1i32).to_be_bytes()); // typmod
                p.extend_from_slice(&0u16.to_be_bytes()); // format
            }
            send_msg(stream, b'T', &p)
        }

        fn write_data_row<W: Write>(
            stream: &mut W,
            values: &[Option<&[u8]>],
        ) -> std::io::Result<()> {
            let mut p = Vec::new();
            p.extend_from_slice(
                &u16::try_from(values.len())
                    .expect("val count")
                    .to_be_bytes(),
            );
            for val in values {
                match val {
                    None => p.extend_from_slice(&(-1i32).to_be_bytes()),
                    Some(bytes) => {
                        p.extend_from_slice(
                            &i32::try_from(bytes.len()).expect("val len").to_be_bytes(),
                        );
                        p.extend_from_slice(bytes);
                    }
                }
            }
            send_msg(stream, b'D', &p)
        }

        fn parse_bind_result_formats(body: &[u8]) -> Vec<u16> {
            let mut formats = Vec::new();
            let mut idx = 0;
            for _ in 0..2 {
                while idx < body.len() && body[idx] != 0 {
                    idx += 1;
                }
                idx += 1;
            }
            if idx + 2 <= body.len() {
                let pf_count = u16::from_be_bytes([body[idx], body[idx + 1]]) as usize;
                idx += 2 + pf_count * 2;
            }
            if idx + 2 <= body.len() {
                let p_count = u16::from_be_bytes([body[idx], body[idx + 1]]) as usize;
                idx += 2;
                for _ in 0..p_count {
                    if idx + 4 > body.len() {
                        break;
                    }
                    let plen = i32::from_be_bytes([
                        body[idx],
                        body[idx + 1],
                        body[idx + 2],
                        body[idx + 3],
                    ]);
                    idx += 4;
                    if plen > 0 {
                        idx += usize::try_from(plen).unwrap_or(0);
                    }
                }
            }
            if idx + 2 <= body.len() {
                let rf_count = u16::from_be_bytes([body[idx], body[idx + 1]]) as usize;
                idx += 2;
                for _ in 0..rf_count {
                    if idx + 2 <= body.len() {
                        formats.push(u16::from_be_bytes([body[idx], body[idx + 1]]));
                        idx += 2;
                    }
                }
            }
            formats
        }

        fn send_describe<W: Write>(stream: &mut W, query: &str) -> std::io::Result<()> {
            let mut p = Vec::new();
            p.extend_from_slice(&1u16.to_be_bytes());
            p.extend_from_slice(&OID_TEXT.to_be_bytes());
            send_msg(stream, b't', &p)?;
            let cols: &[(&str, u32)] = if query.contains("pg_namespace where") {
                &[("exists", OID_BOOL)]
            } else if query.contains("from pg_enum") {
                &[("typname", OID_TEXT), ("enumlabel", OID_TEXT)]
            } else if query.contains("from pg_class") {
                &[
                    ("relname", OID_TEXT),
                    ("attname", OID_TEXT),
                    ("typname", OID_TEXT),
                    ("typtype", OID_TEXT),
                    ("typcategory", OID_TEXT),
                    ("attnotnull", OID_BOOL),
                    ("expr", OID_TEXT),
                    ("attidentity", OID_TEXT),
                    ("attgenerated", OID_TEXT),
                    ("pk", OID_BOOL),
                    ("uniq", OID_BOOL),
                ]
            } else {
                &[
                    ("relname", OID_TEXT),
                    ("attname", OID_TEXT),
                    ("target", OID_TEXT),
                ]
            };
            write_row_desc(stream, cols)
        }

        fn send_execute<W: Write>(
            stream: &mut W,
            query: &str,
            result_formats: &[u16],
        ) -> std::io::Result<()> {
            let bool_bytes = |col_idx: usize, val: bool| -> &'static [u8] {
                let fmt = match result_formats.len() {
                    0 => 0,
                    1 => result_formats[0],
                    _ => result_formats.get(col_idx).copied().unwrap_or(0),
                };
                if fmt == 1 {
                    if val { &[1] } else { &[0] }
                } else if val {
                    b"t"
                } else {
                    b"f"
                }
            };
            if query.contains("pg_namespace where") {
                write_data_row(stream, &[Some(bool_bytes(0, true))])?;
                send_msg(stream, b'C', b"SELECT 1\0")
            } else if query.contains("from pg_class") {
                write_data_row(
                    stream,
                    &[
                        Some(b"widgets"),
                        Some(b"id"),
                        Some(b"uuid"),
                        Some(b"b"),
                        Some(b"U"),
                        Some(bool_bytes(5, true)),
                        None,
                        Some(b""),
                        Some(b""),
                        Some(bool_bytes(9, true)),
                        Some(bool_bytes(10, true)),
                    ],
                )?;
                send_msg(stream, b'C', b"SELECT 1\0")
            } else {
                send_msg(stream, b'C', b"SELECT 0\0")
            }
        }

        fn serve_session<S: Read + Write>(stream: &mut S) {
            if send_msg(stream, b'R', &0u32.to_be_bytes()).is_err()
                || send_msg(stream, b'Z', b"I").is_err()
                || stream.flush().is_err()
            {
                return;
            }
            let mut last_query = String::new();
            let mut result_formats: Vec<u16> = Vec::new();
            loop {
                let mut hdr = [0u8; 5];
                if stream.read_exact(&mut hdr).is_err() {
                    return;
                }
                let tag = hdr[0];
                let len = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
                let mut body = vec![0u8; len.saturating_sub(4)];
                if stream.read_exact(&mut body).is_err() {
                    return;
                }
                let ok = match tag {
                    b'P' => {
                        let mut parts = body.split(|&b| b == 0);
                        let _stmt = parts.next();
                        if let Some(q) = parts.next() {
                            last_query = String::from_utf8_lossy(q).into_owned();
                        }
                        send_msg(stream, b'1', &[]).is_ok()
                    }
                    b'D' => send_describe(stream, &last_query).is_ok(),
                    b'B' => {
                        result_formats = parse_bind_result_formats(&body);
                        send_msg(stream, b'2', &[]).is_ok()
                    }
                    b'E' => send_execute(stream, &last_query, &result_formats).is_ok(),
                    b'S' => send_msg(stream, b'Z', b"I").is_ok() && stream.flush().is_ok(),
                    b'C' => send_msg(stream, b'3', &[]).is_ok(),
                    b'X' => return,
                    _ => true,
                };
                if !ok {
                    return;
                }
            }
        }
    }

    #[test]
    fn tls_offered_succeeds_with_sslmode_require() {
        let server = mock_pg::spawn(true);
        let url = format!(
            "postgres://postgres@localhost:{}/db?sslmode=require&connect_timeout=5",
            server.port
        );
        let cfg = config(Some(&url)).expect("config");
        let tls_cfg = super::tls_config_with_roots(server.roots.clone()).expect("tls cfg");
        let snapshot = super::introspect_with_tls(&cfg, "public", tls_cfg).expect("tls introspect");
        assert!(
            server
                .tls_completed
                .load(std::sync::atomic::Ordering::SeqCst),
            "connection must have upgraded to TLS"
        );
        assert_eq!(snapshot.resources.len(), 1);
        assert_eq!(snapshot.resources[0].key, "widgets");
        assert_eq!(snapshot.resources[0].fields[0].name, "id");
        assert_eq!(snapshot.resources[0].fields[0].kind, FieldKind::Uuid);
    }

    #[test]
    fn tls_not_offered_fails_with_sslmode_require_without_downgrade() {
        let server = mock_pg::spawn(false);
        let url = format!(
            "postgres://postgres@localhost:{}/db?sslmode=require&connect_timeout=5",
            server.port
        );
        let cfg = config(Some(&url)).expect("config");
        let tls_cfg = super::tls_config_with_roots(server.roots.clone()).expect("tls cfg");
        let err = super::introspect_with_tls(&cfg, "public", tls_cfg)
            .expect_err("sslmode=require against non-TLS server must fail");
        assert!(matches!(err, super::Error::Source(_)));
        assert!(
            !server
                .received_plaintext_startup
                .load(std::sync::atomic::Ordering::SeqCst),
            "sslmode=require must never fall back to plaintext"
        );
    }

    #[test]
    fn tls_not_offered_falls_back_with_sslmode_prefer() {
        let server = mock_pg::spawn(false);
        let url = format!(
            "postgres://postgres@localhost:{}/db?sslmode=prefer&connect_timeout=5",
            server.port
        );
        let cfg = config(Some(&url)).expect("config");
        let tls_cfg = super::tls_config_with_roots(server.roots.clone()).expect("tls cfg");
        let snapshot =
            super::introspect_with_tls(&cfg, "public", tls_cfg).expect("prefer fallback");
        assert!(
            !server
                .tls_completed
                .load(std::sync::atomic::Ordering::SeqCst),
            "non-TLS server should not report TLS"
        );
        assert!(
            server
                .received_plaintext_startup
                .load(std::sync::atomic::Ordering::SeqCst),
            "prefer should fall back to plaintext"
        );
        assert_eq!(snapshot.resources.len(), 1);
    }

    #[test]
    fn sslmode_disable_stays_plaintext() {
        let server = mock_pg::spawn(true);
        let url = format!(
            "postgres://postgres@localhost:{}/db?sslmode=disable&connect_timeout=5",
            server.port
        );
        let cfg = config(Some(&url)).expect("config");
        let tls_cfg = super::tls_config_with_roots(server.roots.clone()).expect("tls cfg");
        let snapshot = super::introspect_with_tls(&cfg, "public", tls_cfg).expect("disable plain");
        assert!(
            !server
                .tls_completed
                .load(std::sync::atomic::Ordering::SeqCst),
            "disable must not negotiate TLS"
        );
        assert!(
            server
                .received_plaintext_startup
                .load(std::sync::atomic::Ordering::SeqCst),
            "disable must connect plaintext directly"
        );
        assert_eq!(snapshot.resources.len(), 1);
    }
}
