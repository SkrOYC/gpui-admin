//! `gpui-admin scaffold`: one-time, Adopter-owned declarations (EPIC-Q). The
//! overwrite refusal is contract behavior and holds before generation exists.

use super::{ScaffoldArgs, exit, not_yet_implemented};
use crate::snapshot::model::{singular, snake};

pub(crate) fn run(args: &ScaffoldArgs) -> u8 {
    if !args.force {
        let owned: Vec<_> = args
            .resources
            .iter()
            .map(|resource| {
                args.out_dir
                    .join(format!("{}.rs", snake(&singular(resource))))
            })
            .filter(|path| path.exists())
            .collect();
        if !owned.is_empty() {
            for path in &owned {
                eprintln!(
                    "gpui-admin: refusing to overwrite Adopter-owned {} (pass --force)",
                    path.display()
                );
            }
            return exit::REFUSED;
        }
    }
    not_yet_implemented("scaffold")
}
