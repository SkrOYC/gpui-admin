//! View projections, list view configuration, and form layout composition.

use std::fmt;
use std::marker::PhantomData;

use crate::present::DisplayZone;
use crate::provider::{FieldSet, Resource, SortDir};

/// Ordered list of typed Fields for a View.
///
/// Implements `From<[R::Field; N]>` so call sites read as plain arrays, e.g.
/// `[UserField::Name, UserField::Email, UserField::Status]`.
pub struct Projection<R: Resource> {
    fields: Vec<R::Field>,
    zone: DisplayZone,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> Projection<R> {
    /// An empty projection in the machine display zone.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            fields: Vec::new(),
            zone: DisplayZone::Machine,
            _marker: PhantomData,
        }
    }

    /// Sets the display zone applied to every aware Field in this projection.
    ///
    /// The zone is presentation-only: [`Self::field_set`] deliberately ignores
    /// it so two projections over the same Fields share Replica data.
    #[must_use]
    pub fn in_zone(mut self, zone: DisplayZone) -> Self {
        self.zone = zone;
        self
    }

    /// Display zone declared for this projection. The default is
    /// [`DisplayZone::Machine`].
    #[must_use]
    pub const fn zone(&self) -> DisplayZone {
        self.zone
    }

    /// Ordered slice of projected Fields.
    #[must_use]
    pub fn fields(&self) -> &[R::Field] {
        &self.fields
    }

    /// Iterator over the projected Fields in declaration order.
    pub fn iter(&self) -> std::slice::Iter<'_, R::Field> {
        self.fields.iter()
    }

    /// The projected Fields collapsed into a [`FieldSet`].
    #[must_use]
    pub fn field_set(&self) -> FieldSet<R::Field> {
        self.fields.iter().copied().collect()
    }

    /// Number of entries in this projection.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Whether this projection has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

impl<R: Resource> Default for Projection<R> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<R: Resource> Clone for Projection<R> {
    fn clone(&self) -> Self {
        Self {
            fields: self.fields.clone(),
            zone: self.zone,
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> PartialEq for Projection<R> {
    fn eq(&self, other: &Self) -> bool {
        self.fields == other.fields && self.zone == other.zone
    }
}

impl<R: Resource> Eq for Projection<R> {}

impl<R: Resource> fmt::Debug for Projection<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Projection")
            .field("fields", &self.fields)
            .field("zone", &self.zone)
            .finish()
    }
}

impl<R: Resource, const N: usize> From<[R::Field; N]> for Projection<R> {
    fn from(fields: [R::Field; N]) -> Self {
        Self {
            fields: fields.into_iter().collect(),
            zone: DisplayZone::Machine,
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> From<Vec<R::Field>> for Projection<R> {
    fn from(fields: Vec<R::Field>) -> Self {
        Self {
            fields,
            zone: DisplayZone::Machine,
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> From<&[R::Field]> for Projection<R> {
    fn from(fields: &[R::Field]) -> Self {
        Self {
            fields: fields.to_vec(),
            zone: DisplayZone::Machine,
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> FromIterator<R::Field> for Projection<R> {
    fn from_iter<I: IntoIterator<Item = R::Field>>(iter: I) -> Self {
        Self {
            fields: iter.into_iter().collect(),
            zone: DisplayZone::Machine,
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> IntoIterator for Projection<R> {
    type Item = R::Field;
    type IntoIter = std::vec::IntoIter<R::Field>;

    fn into_iter(self) -> Self::IntoIter {
        self.fields.into_iter()
    }
}

impl<'a, R: Resource> IntoIterator for &'a Projection<R> {
    type Item = &'a R::Field;
    type IntoIter = std::slice::Iter<'a, R::Field>;

    fn into_iter(self) -> Self::IntoIter {
        self.fields.iter()
    }
}

/// Builder for a Resource's List view configuration.
pub struct ListBuilder<R: Resource> {
    projection: Option<Projection<R>>,
    default_sort: Option<(R::Field, SortDir)>,
    page_hint: Option<usize>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> ListBuilder<R> {
    pub(crate) fn new() -> Self {
        Self {
            projection: None,
            default_sort: None,
            page_hint: None,
            _marker: PhantomData,
        }
    }

    /// Sets the ordered columns shown in the List view.
    #[must_use]
    pub fn projection(mut self, fields: impl Into<Projection<R>>) -> Self {
        self.projection = Some(fields.into());
        self
    }

    /// Sets the initial sort order for the List view.
    #[must_use]
    pub fn default_sort(mut self, field: R::Field, dir: SortDir) -> Self {
        self.default_sort = Some((field, dir));
        self
    }

    /// Advisory page/window size hint in rows.
    #[must_use]
    pub fn page_hint(mut self, rows: usize) -> Self {
        self.page_hint = Some(rows);
        self
    }

    pub(crate) fn build(self) -> ListDecl<R> {
        ListDecl {
            projection: self.projection,
            default_sort: self.default_sort,
            page_hint: self.page_hint,
        }
    }
}

/// Built List view declaration.
pub struct ListDecl<R: Resource> {
    projection: Option<Projection<R>>,
    default_sort: Option<(R::Field, SortDir)>,
    page_hint: Option<usize>,
}

impl<R: Resource> ListDecl<R> {
    /// Declared column projection, when overridden.
    #[must_use]
    pub fn projection(&self) -> Option<&Projection<R>> {
        self.projection.as_ref()
    }

    /// Declared initial sort key and direction, when overridden.
    #[must_use]
    pub fn default_sort(&self) -> Option<(R::Field, SortDir)> {
        self.default_sort
    }

    /// Advisory row window size hint, when overridden.
    #[must_use]
    pub fn page_hint(&self) -> Option<usize> {
        self.page_hint
    }
}

impl<R: Resource> Clone for ListDecl<R> {
    fn clone(&self) -> Self {
        Self {
            projection: self.projection.clone(),
            default_sort: self.default_sort,
            page_hint: self.page_hint,
        }
    }
}

impl<R: Resource> PartialEq for ListDecl<R> {
    fn eq(&self, other: &Self) -> bool {
        self.projection == other.projection
            && self.default_sort == other.default_sort
            && self.page_hint == other.page_hint
    }
}

impl<R: Resource> Eq for ListDecl<R> {}

impl<R: Resource> fmt::Debug for ListDecl<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListDecl")
            .field("projection", &self.projection)
            .field("default_sort", &self.default_sort)
            .field("page_hint", &self.page_hint)
            .finish()
    }
}

/// Builder for a Resource's Create or Edit form layout and projection.
pub struct FormBuilder<R: Resource> {
    items: Vec<FormItem<R>>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> FormBuilder<R> {
    pub(crate) fn new() -> Self {
        Self {
            items: Vec::new(),
            _marker: PhantomData,
        }
    }

    /// Declaration-level layout primitive (Q10 ruling): named visual section.
    #[must_use]
    pub fn section(mut self, title: &'static str, cfg: impl FnOnce(Self) -> Self) -> Self {
        let nested = cfg(Self::new());
        self.items.push(FormItem::Section {
            title,
            items: nested.items,
        });
        self
    }

    /// Declaration-level layout primitive: column count for the enclosed scope.
    #[must_use]
    pub fn columns(mut self, count: usize, cfg: impl FnOnce(Self) -> Self) -> Self {
        let nested = cfg(Self::new());
        self.items.push(FormItem::Columns {
            count,
            items: nested.items,
        });
        self
    }

    /// Appends a typed Field projection at the current layout position.
    #[must_use]
    pub fn projection(mut self, fields: impl Into<Projection<R>>) -> Self {
        self.items.push(FormItem::Projection(fields.into()));
        self
    }

    pub(crate) fn build(self) -> FormDecl<R> {
        FormDecl { items: self.items }
    }
}

/// One node in a [`FormDecl`]'s layout tree.
pub enum FormItem<R: Resource> {
    /// Named visual section grouping nested form items.
    Section {
        /// Human-readable section heading.
        title: &'static str,
        /// Nested layout items inside the section.
        items: Vec<FormItem<R>>,
    },
    /// Multi-column layout scope wrapping nested form items.
    Columns {
        /// Number of columns (must be at least 1; verified at registration).
        count: usize,
        /// Nested layout items inside the column grid.
        items: Vec<FormItem<R>>,
    },
    /// Ordered sequence of Fields placed at this layout position.
    Projection(Projection<R>),
}

impl<R: Resource> FormItem<R> {
    fn collect_fields(&self, out: &mut Vec<R::Field>) {
        match self {
            Self::Section { items, .. } | Self::Columns { items, .. } => {
                for item in items {
                    item.collect_fields(out);
                }
            }
            Self::Projection(proj) => out.extend(proj.fields().iter().copied()),
        }
    }

    pub(crate) fn collect_display_zones(&self, out: &mut Vec<DisplayZone>) {
        match self {
            Self::Section { items, .. } | Self::Columns { items, .. } => {
                for item in items {
                    item.collect_display_zones(out);
                }
            }
            Self::Projection(proj) => out.push(proj.zone()),
        }
    }
}

impl<R: Resource> Clone for FormItem<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Section { title, items } => Self::Section {
                title,
                items: items.clone(),
            },
            Self::Columns { count, items } => Self::Columns {
                count: *count,
                items: items.clone(),
            },
            Self::Projection(proj) => Self::Projection(proj.clone()),
        }
    }
}

impl<R: Resource> PartialEq for FormItem<R> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Section {
                    title: t1,
                    items: i1,
                },
                Self::Section {
                    title: t2,
                    items: i2,
                },
            ) => t1 == t2 && i1 == i2,
            (
                Self::Columns {
                    count: c1,
                    items: i1,
                },
                Self::Columns {
                    count: c2,
                    items: i2,
                },
            ) => c1 == c2 && i1 == i2,
            (Self::Projection(p1), Self::Projection(p2)) => p1 == p2,
            _ => false,
        }
    }
}

impl<R: Resource> Eq for FormItem<R> {}

impl<R: Resource> fmt::Debug for FormItem<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Section { title, items } => f
                .debug_struct("Section")
                .field("title", title)
                .field("items", items)
                .finish(),
            Self::Columns { count, items } => f
                .debug_struct("Columns")
                .field("count", count)
                .field("items", items)
                .finish(),
            Self::Projection(proj) => f.debug_tuple("Projection").field(proj).finish(),
        }
    }
}

/// Built Create or Edit form declaration.
pub struct FormDecl<R: Resource> {
    items: Vec<FormItem<R>>,
}

impl<R: Resource> FormDecl<R> {
    /// Top-level layout items in declaration order.
    #[must_use]
    pub fn items(&self) -> &[FormItem<R>] {
        &self.items
    }

    /// Flattened list of every Field projected anywhere in this form, in
    /// declaration order.
    #[must_use]
    pub fn flattened_fields(&self) -> Vec<R::Field> {
        let mut out = Vec::new();
        for item in &self.items {
            item.collect_fields(&mut out);
        }
        out
    }

    /// Whether the form declares no layout items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn display_zones(&self) -> Vec<DisplayZone> {
        let mut out = Vec::new();
        for item in &self.items {
            item.collect_display_zones(&mut out);
        }
        out
    }
}

impl<R: Resource> Clone for FormDecl<R> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
        }
    }
}

impl<R: Resource> PartialEq for FormDecl<R> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl<R: Resource> Eq for FormDecl<R> {}

impl<R: Resource> fmt::Debug for FormDecl<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FormDecl")
            .field("items", &self.items)
            .finish()
    }
}
