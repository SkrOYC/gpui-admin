//! `gpui-admin showcase up|down|seed`: the contributor showcase backend
//! (ADR-008), a docker compose stack in `backends/showcase`.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{Showcase, exit};
use crate::introspect::openapi::http;

const COMPOSE_DIR: &str = "backends/showcase";
/// The data API's root (compose.yaml publishes it on localhost:3000).
const API_URL: &str = "http://127.0.0.1:3000/";

pub(crate) fn run(verb: &Showcase) -> u8 {
    let Some(dir) = compose_dir() else {
        eprintln!(
            "gpui-admin: showcase: {COMPOSE_DIR}/compose.yaml not found; run from the gpui-admin repository"
        );
        return exit::USAGE;
    };
    let result = match verb {
        Showcase::Up => {
            compose(&dir, &["up", "--detach", "--wait"], None).and_then(|()| api_ready())
        }
        Showcase::Down => compose(&dir, &["down", "--volumes", "--remove-orphans"], None),
        Showcase::Seed => seed(&dir),
    };
    match result {
        Ok(()) => exit::OK,
        Err(message) => {
            eprintln!("gpui-admin: showcase: {message}");
            exit::USAGE
        }
    }
}

/// Compose waits for the API container to run, not for PostgREST to serve its
/// schema cache; poll the root until it answers.
fn api_ready() -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match http::get(API_URL) {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => {
                return Err(format!("data API not ready at {API_URL}: {error}"));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// The compose project: the working directory's checkout, else the one this
/// binary was built from.
fn compose_dir() -> Option<PathBuf> {
    let built = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(COMPOSE_DIR);
    [PathBuf::from(COMPOSE_DIR), built]
        .into_iter()
        .find(|dir| dir.join("compose.yaml").is_file())
}

fn compose(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Result<(), String> {
    let mut command = Command::new("docker");
    command
        .arg("compose")
        .arg("--project-directory")
        .arg(dir)
        .arg("--file")
        .arg(dir.join("compose.yaml"))
        .args(args);
    // Human output stays on stderr (CLI contract).
    command.stdout(std::io::stderr());
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot run `docker compose`: {e}"))?;
    if let Some(bytes) = stdin {
        let mut pipe = child
            .stdin
            .take()
            .ok_or("no stdin pipe to `docker compose`")?;
        pipe.write_all(bytes)
            .map_err(|e| format!("writing to `docker compose`: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("waiting for `docker compose`: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "`docker compose {}` failed ({status})",
            args.join(" ")
        ))
    }
}

/// Drops the showcase schema and role, then re-applies every init script in
/// name order (the normative DDL first) in one transaction, and asks the data
/// API to reload its schema cache.
fn seed(dir: &Path) -> Result<(), String> {
    let init = dir.join("init");
    let mut scripts: Vec<PathBuf> = std::fs::read_dir(&init)
        .map_err(|e| format!("reading {}: {e}", init.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
        .collect();
    scripts.sort();
    let mut sql = String::from(
        "drop schema if exists showcase cascade;\ndrop role if exists showcase_anon;\n",
    );
    for script in &scripts {
        sql.push_str(
            &std::fs::read_to_string(script)
                .map_err(|e| format!("reading {}: {e}", script.display()))?,
        );
        sql.push('\n');
    }
    sql.push_str("notify pgrst, 'reload schema';\n");
    compose(
        dir,
        &[
            "exec",
            "-T",
            "db",
            "psql",
            "--quiet",
            "--single-transaction",
            "-v",
            "ON_ERROR_STOP=1",
            "-U",
            "postgres",
            "-d",
            "showcase",
        ],
        Some(sql.as_bytes()),
    )?;
    eprintln!(
        "gpui-admin: showcase: applied {} init script(s)",
        scripts.len()
    );
    Ok(())
}
