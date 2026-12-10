//! `gpui-admin showcase up|down|seed` (GA-E003).

use super::{Showcase, not_yet_implemented};

pub(crate) fn run(verb: &Showcase) -> u8 {
    match verb {
        Showcase::Up => not_yet_implemented("showcase up"),
        Showcase::Down => not_yet_implemented("showcase down"),
        Showcase::Seed => not_yet_implemented("showcase seed"),
    }
}
