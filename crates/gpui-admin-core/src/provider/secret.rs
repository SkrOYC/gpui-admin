//! Redacting secret values for credentials passed to first-party Provider
//! implementations.
//!
//! [`Secret`] is deliberately small: it redacts every formatting surface,
//! zeroizes its value on drop, and exposes the wrapped value only through an
//! explicitly named accessor.

use std::fmt;

use zeroize::{Zeroize, ZeroizeOnDrop};

const REDACTED_SECRET: &str = "[REDACTED]";

/// A redacting, zeroizing wrapper around a secret value.
///
/// `Debug` and `Display` always render `[REDACTED]` and never inspect the
/// wrapped value. Read the value only by calling [`Self::expose`]; the wrapper
/// zeroizes it when the wrapper is dropped. `Secret<T>` itself implements
/// [`Zeroize`] and [`ZeroizeOnDrop`], so credential structs built from it can
/// derive or compose zeroization without special casing.
///
/// `Secret<T>` intentionally does not implement [`serde::Serialize`], so a
/// credential cannot accidentally be written into a Snapshot, Draft, layout,
/// log payload, or other serialized surface:
///
/// ```compile_fail
/// use gpui_admin_core::provider::Secret;
/// use serde::Serialize;
///
/// fn require_serialize<T: Serialize>() {}
/// require_serialize::<Secret<String>>();
/// ```
///
/// When `T` implements `Clone`, `Secret<T>` also implements `Clone`. Cloning
/// is explicit and produces an independent wrapped value that is zeroized when
/// that clone is dropped.
pub struct Secret<T: Zeroize> {
    inner: T,
}

impl<T: Zeroize> Secret<T> {
    /// Wraps `value` in a redacting secret.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self { inner: value }
    }

    /// Returns a reference to the wrapped secret value.
    ///
    /// This is the only read access surface. Callers must not write the
    /// returned value into diagnostics, serialized state, or error chains.
    #[must_use]
    pub fn expose(&self) -> &T {
        &self.inner
    }
}

impl<T: Zeroize> From<T> for Secret<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: Clone + Zeroize> Clone for Secret<T> {
    fn clone(&self) -> Self {
        Self::new(self.inner.clone())
    }
}

impl<T: Zeroize> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_SECRET)
    }
}

impl<T: Zeroize> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_SECRET)
    }
}

impl<T: Zeroize> Zeroize for Secret<T> {
    fn zeroize(&mut self) {
        self.inner.zeroize();
    }
}

impl<T: Zeroize> ZeroizeOnDrop for Secret<T> {}

impl<T: Zeroize> Drop for Secret<T> {
    fn drop(&mut self) {
        self.inner.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SECRET_VALUE: &str = "correct-horse-battery-staple";

    #[test]
    fn debug_and_display_are_always_redacted() {
        let secret = Secret::new(SECRET_VALUE.to_owned());

        let debug = format!("{secret:?}");
        let display = secret.to_string();

        assert_eq!(debug, "[REDACTED]");
        assert_eq!(display, "[REDACTED]");
        assert!(!debug.contains(SECRET_VALUE));
        assert!(!display.contains(SECRET_VALUE));
    }

    #[test]
    fn derived_debug_struct_redacts_the_secret_field() {
        #[derive(Debug)]
        struct Credentials {
            user: &'static str,
            password: Secret<String>,
        }

        let credentials = Credentials {
            user: "operator",
            password: Secret::new(SECRET_VALUE.to_owned()),
        };
        assert_eq!(credentials.user, "operator");
        assert_eq!(credentials.password.expose().as_str(), SECRET_VALUE);
        let rendered = format!("{credentials:?}");

        assert!(rendered.contains("user: \"operator\""));
        assert!(rendered.contains("password: [REDACTED]"));
        assert!(!rendered.contains(SECRET_VALUE));
    }

    #[test]
    fn display_inside_a_struct_redacts_the_secret_field() {
        struct Credentials {
            password: Secret<String>,
        }

        impl fmt::Display for Credentials {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "password={}", self.password)
            }
        }

        let credentials = Credentials {
            password: Secret::new(SECRET_VALUE.to_owned()),
        };
        let rendered = credentials.to_string();

        assert_eq!(rendered, "password=[REDACTED]");
        assert!(!rendered.contains(SECRET_VALUE));
    }

    #[test]
    fn expose_is_the_only_read_accessor_and_from_wraps_a_value() {
        let secret: Secret<String> = SECRET_VALUE.to_owned().into();

        assert_eq!(secret.expose().as_str(), SECRET_VALUE);
    }

    #[derive(Clone)]
    struct ZeroizeProbe {
        value: String,
        zeroize_calls: Arc<AtomicUsize>,
    }

    impl Zeroize for ZeroizeProbe {
        fn zeroize(&mut self) {
            self.value.zeroize();
            self.zeroize_calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn probe(value: &str) -> (ZeroizeProbe, Arc<AtomicUsize>) {
        let zeroize_calls = Arc::new(AtomicUsize::new(0));
        (
            ZeroizeProbe {
                value: value.to_owned(),
                zeroize_calls: Arc::clone(&zeroize_calls),
            },
            zeroize_calls,
        )
    }

    #[test]
    fn explicit_zeroize_forwards_to_the_inner_value() {
        let (inner, zeroize_calls) = probe(SECRET_VALUE);
        let mut secret = Secret::new(inner);

        secret.zeroize();

        assert_eq!(zeroize_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn drop_zeroizes_the_inner_value() {
        let (inner, zeroize_calls) = probe(SECRET_VALUE);

        drop(Secret::new(inner));

        assert_eq!(zeroize_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn clone_produces_an_independent_zeroizing_secret() {
        let (inner, zeroize_calls) = probe(SECRET_VALUE);
        let original = Secret::new(inner);
        let cloned = original.clone();

        assert_eq!(cloned.expose().value, SECRET_VALUE);

        drop(original);
        assert_eq!(zeroize_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            cloned.expose().value,
            SECRET_VALUE,
            "zeroizing the original must not erase the independent clone"
        );

        drop(cloned);
        assert_eq!(zeroize_calls.load(Ordering::SeqCst), 2);
    }
}
