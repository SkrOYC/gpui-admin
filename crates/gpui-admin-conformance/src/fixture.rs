//! The conformance fixture Resource. A Provider under test must be able to
//! store `Widgets` Records; the suite seeds them through the public contract.

use gpui_admin_core::provider::{FieldIdent, Resource};

/// The fixture Resource the suite reads and writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Widgets;

/// Fields of [`Widgets`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetField {
    /// Provider-assigned identity (read-only).
    Id,
    /// Text; free-text Search matches it.
    Name,
    /// Integer sort and filter key; distinct across the seed set.
    Rank,
    /// Nullable text; free-text Search matches it.
    Note,
}

impl WidgetField {
    /// Every Field, in dense-index order.
    pub const ALL: [Self; 4] = [Self::Id, Self::Name, Self::Rank, Self::Note];
}

impl FieldIdent for WidgetField {
    const COUNT: usize = 4;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Name => "name",
            Self::Rank => "rank",
            Self::Note => "note",
        }
    }
}

/// A stored Widget: `(id, name, rank, note)`.
pub type WidgetRecord = (u64, String, i64, Option<String>);

/// A Widget to create: `(name, rank, note)`.
pub type NewWidget = (String, i64, Option<String>);

impl Resource for Widgets {
    const KEY: &'static str = "conformance_widgets";
    type Record = WidgetRecord;
    type Id = u64;
    type Field = WidgetField;
    type CreatePayload = NewWidget;
}

/// The seed set every obligation group starts from: seven Widgets with
/// distinct ranks; exactly two mention "alpha" (one in the name, one in the note).
#[must_use]
pub fn seed() -> Vec<NewWidget> {
    [
        ("alpha one", 5, Some("first")),
        ("beta", 3, None),
        ("gamma", 9, Some("has alpha inside")),
        ("delta", 1, None),
        ("epsilon", 7, Some("plain")),
        ("zeta", 2, None),
        ("eta", 8, Some("last")),
    ]
    .into_iter()
    .map(|(name, rank, note)| (name.to_owned(), rank, note.map(str::to_owned)))
    .collect()
}
