//! Introspection frontends (B1): each reads one Schema Source dialect into the
//! neutral Snapshot model; [`capture`] hands the result to the single emitter.

pub(crate) mod openapi;
pub(crate) mod postgres;

use std::path::Path;

use crate::snapshot::{emit, model::Snapshot};

/// Why a capture failed; maps onto the CLI exit codes.
#[derive(Debug)]
pub(crate) enum Error {
    /// Bad flags or configuration (exit 1).
    Usage(String),
    /// The Schema Source is unreachable or unreadable (exit 2).
    Source(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message) | Self::Source(message) => f.write_str(message),
        }
    }
}

/// Applies the `--include` / `--exclude` globs, canonicalizes, emits, and
/// overwrites `out` (the Snapshot is machine-owned). Returns the Resource count.
pub(crate) fn capture(
    mut snapshot: Snapshot,
    include: &[String],
    exclude: &[String],
    out: &Path,
) -> Result<usize, Error> {
    snapshot.resources.retain(|r| {
        (include.is_empty() || include.iter().any(|g| glob(g, &r.key)))
            && !exclude.iter().any(|g| glob(g, &r.key))
    });
    snapshot.canonicalize();
    let text = emit::emit(&snapshot);
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|e| Error::Usage(format!("creating {}: {e}", dir.display())))?;
    }
    std::fs::write(out, text)
        .map_err(|e| Error::Usage(format!("writing {}: {e}", out.display())))?;
    Ok(snapshot.resources.len())
}

/// Shell-style glob over a Resource key: `*` any run, `?` one character.
pub(crate) fn glob(pattern: &str, key: &str) -> bool {
    fn go(p: &[char], k: &[char]) -> bool {
        match p.split_first() {
            None => k.is_empty(),
            Some(('*', rest)) => (0..=k.len()).any(|i| go(rest, &k[i..])),
            Some(('?', rest)) => !k.is_empty() && go(rest, &k[1..]),
            Some((c, rest)) => k.first() == Some(c) && go(rest, &k[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let k: Vec<char> = key.chars().collect();
    go(&p, &k)
}

/// Whether a column default is produced by the server at write time
/// (a function call such as `now()` / `gen_random_uuid()` / `nextval(..)`, or
/// an SQL value function) rather than a constant the client may also send.
pub(crate) fn is_server_default(expr: &str) -> bool {
    const VALUE_FUNCTIONS: &[&str] = &[
        "current_timestamp",
        "current_date",
        "current_time",
        "localtimestamp",
        "localtime",
        "current_user",
        "session_user",
    ];
    let lower = expr.trim().to_ascii_lowercase();
    if VALUE_FUNCTIONS.iter().any(|f| lower.starts_with(f)) {
        return true;
    }
    let mut in_literal = false;
    let mut prev_ident = false;
    for c in lower.chars() {
        match c {
            '\'' => in_literal = !in_literal,
            '(' if !in_literal && prev_ident => return true,
            _ => {}
        }
        prev_ident = !in_literal && (c.is_ascii_alphanumeric() || c == '_');
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{glob, is_server_default};

    #[test]
    fn globs_match_resource_keys() {
        assert!(glob("*", "users"));
        assert!(glob("user*", "users"));
        assert!(glob("?sers", "users"));
        assert!(!glob("tick*", "users"));
        assert!(glob("*_*", "user_roles"));
    }

    #[test]
    fn server_defaults_are_calls_not_constants() {
        for expr in [
            "now()",
            "gen_random_uuid()",
            "nextval('t_id_seq'::regclass)",
            "CURRENT_TIMESTAMP",
        ] {
            assert!(is_server_default(expr), "{expr}");
        }
        for expr in [
            "'free'::text",
            "true",
            "'invited'::showcase.user_status",
            "(-1)",
            "0",
            "'now()'::text",
            "free",
        ] {
            assert!(!is_server_default(expr), "{expr}");
        }
    }
}
