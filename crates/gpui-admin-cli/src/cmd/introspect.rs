//! `gpui-admin introspect postgres|openapi` (GA-E004, GA-E005).

use super::{OpenapiArgs, PostgresArgs, not_yet_implemented};

pub(crate) fn postgres(_args: &PostgresArgs) -> u8 {
    not_yet_implemented("introspect postgres")
}

pub(crate) fn openapi(_args: &OpenapiArgs) -> u8 {
    not_yet_implemented("introspect openapi")
}
