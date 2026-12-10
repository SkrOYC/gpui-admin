//! `gpui-admin introspect postgres|openapi` (GA-E004, GA-E005).

use super::{OpenapiArgs, PostgresArgs, Selection, exit};
use crate::introspect::{self, Error};
use crate::snapshot::model::Snapshot;

pub(crate) fn postgres(args: &PostgresArgs) -> u8 {
    let snapshot = introspect::postgres::config(args.url.as_deref())
        .and_then(|config| introspect::postgres::introspect(&config, &args.schema));
    finish(snapshot, &args.selection)
}

pub(crate) fn openapi(args: &OpenapiArgs) -> u8 {
    finish(introspect::openapi::introspect(&args.spec), &args.selection)
}

fn finish(snapshot: Result<Snapshot, Error>, selection: &Selection) -> u8 {
    let result = snapshot.and_then(|s| {
        introspect::capture(s, &selection.include, &selection.exclude, &selection.out)
    });
    match result {
        Ok(count) => {
            eprintln!(
                "gpui-admin: captured {count} resource(s) into {}",
                selection.out.display()
            );
            exit::OK
        }
        Err(error) => {
            eprintln!("gpui-admin: introspect: {error}");
            match error {
                Error::Usage(_) => exit::USAGE,
                Error::Source(_) => exit::SOURCE,
            }
        }
    }
}
