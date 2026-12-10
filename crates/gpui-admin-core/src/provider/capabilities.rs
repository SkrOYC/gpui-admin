//! Capability declarations (CAP-602).

/// Static declaration of Backend cooperation. Absence of a capability
/// degrades richness only, never correctness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)]
pub struct Capabilities {
    /// Pagination physics (ADR-006).
    pub pagination: PaginationMode,
    /// Whether `GetListResult::total` is available.
    pub counting: bool,
    /// Whether free-text Search is supported (CAP-203).
    pub search: bool,
    /// Whether updates and deletes honor the `previous` precondition
    /// (CAP-307 / ADR-009).
    pub conditional_update: bool,
    /// Whether the Provider implements `SyncProvider` (CAP-605).
    pub change_feed: bool,
}

impl Capabilities {
    /// The minimal declaration: sequential cursors, nothing optional.
    #[must_use]
    pub const fn minimal() -> Self {
        Self {
            pagination: PaginationMode::SequentialCursor,
            counting: false,
            search: false,
            conditional_update: false,
            change_feed: false,
        }
    }
}

/// How a Provider pages through lists (ADR-006).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaginationMode {
    /// Absolute row ranges (`Window::Range`).
    RandomAccess,
    /// Opaque continuation cursors (`Window::Cursor`).
    SequentialCursor,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_and_counting_are_independently_readable() {
        let caps = Capabilities {
            counting: false,
            ..Capabilities::minimal()
        };
        assert_eq!(caps.pagination, PaginationMode::SequentialCursor);
        assert!(!caps.counting);

        let counted = Capabilities {
            counting: true,
            ..caps
        };
        assert_eq!(counted.pagination, PaginationMode::SequentialCursor);
        assert!(counted.counting);

        let random = Capabilities {
            pagination: PaginationMode::RandomAccess,
            ..caps
        };
        assert_eq!(random.pagination, PaginationMode::RandomAccess);
        assert!(!random.counting);
    }
}
