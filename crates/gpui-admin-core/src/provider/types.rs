//! Resource identity, Field sets, and sparse update patches.

use std::fmt;
use std::marker::PhantomData;

use super::query::FilterValue;

/// Implemented by derivation output for every Resource. Never hand-written.
///
/// ```compile_fail
/// use gpui_admin_core::provider::{FieldIdent, Resource};
///
/// #[derive(Clone, serde::Serialize, serde::Deserialize)]
/// struct Row;
///
/// #[derive(Clone, Debug, PartialEq, Eq, Hash)]
/// struct NotSerdeId;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// enum RowField {
///     Id,
/// }
///
/// impl FieldIdent for RowField {
///     const COUNT: usize = 1;
///
///     fn index(self) -> usize {
///         self as usize
///     }
///
///     fn name(self) -> &'static str {
///         "id"
///     }
/// }
///
/// struct Rows;
///
/// impl Resource for Rows {
///     const KEY: &'static str = "rows";
///     type Record = Row;
///     type Id = NotSerdeId;
///     type Field = RowField;
///     type CreatePayload = ();
/// }
/// ```
pub trait Resource: 'static + Sized {
    /// Stable resource key used by the Routing airlock and Providers (e.g. "users").
    const KEY: &'static str;
    /// Record shape captured in the Schema Snapshot.
    type Record: Clone + Send + Sync + serde::de::DeserializeOwned + serde::Serialize + 'static;
    /// Record identity. Hash/Eq/Clone required by the record store; serde
    /// serialization gives Draft keys, Deep Links, and Provider codecs one id
    /// encoding.
    ///
    /// # Compatibility Policy §3 migration
    ///
    /// X1 tightens this associated type to require [`serde::Serialize`] and
    /// [`serde::de::DeserializeOwned`]. Adopters with a custom identity type
    /// must derive or implement both traits when upgrading; the scalar, UUID,
    /// and composite tuple identities already used in this workspace satisfy
    /// the bound unchanged.
    type Id: Clone
        + std::hash::Hash
        + Eq
        + Send
        + Sync
        + std::fmt::Debug
        + serde::Serialize
        + serde::de::DeserializeOwned
        + 'static;
    /// Typed field identity: the per-Resource generated field enum.
    type Field: FieldIdent;
    /// Payload for `create` — excludes server-owned Fields (Snapshot-classified).
    type CreatePayload: Send + Sync + serde::Serialize + 'static;
}

/// Generated per-Resource field enum contract: dense, indexable, bitset-friendly.
pub trait FieldIdent: Copy + Eq + std::hash::Hash + std::fmt::Debug + 'static {
    /// Total number of Fields in the Resource.
    const COUNT: usize;
    /// Dense index in `0..COUNT` (bitset position).
    fn index(self) -> usize;
    /// Snapshot-canonical field name (serialization key).
    fn name(self) -> &'static str;
}

/// Compile-time guard: a Resource's field enum must fit the fixed-width mask.
struct CapacityCheck<F>(PhantomData<F>);

impl<F: FieldIdent> CapacityCheck<F> {
    const OK: () = assert!(
        F::COUNT <= FieldSet::<F>::CAPACITY,
        "a Resource's field enum exceeds FieldSet::CAPACITY"
    );
}

/// Set of Fields over a Resource's field enum (dirty sets, filter/sort sets,
/// invalidation diffs). Backed by a fixed-width mask; intersection is one AND.
///
/// A field enum wider than [`FieldSet::CAPACITY`] is rejected at compile time
/// when a set over it is constructed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldSet<F: FieldIdent> {
    bits: u128,
    _marker: PhantomData<fn() -> F>,
}

impl<F: FieldIdent> FieldSet<F> {
    /// Maximum number of Fields a Resource may declare.
    pub const CAPACITY: usize = u128::BITS as usize;

    const fn from_bits_unchecked(bits: u128) -> Self {
        Self {
            bits,
            _marker: PhantomData,
        }
    }

    /// The empty set.
    #[must_use]
    pub const fn empty() -> Self {
        let () = CapacityCheck::<F>::OK;
        Self::from_bits_unchecked(0)
    }

    /// The set of every Field in `0..F::COUNT`.
    #[must_use]
    pub const fn all() -> Self {
        let () = CapacityCheck::<F>::OK;
        let bits = if F::COUNT == Self::CAPACITY {
            u128::MAX
        } else {
            (1u128 << F::COUNT) - 1
        };
        Self::from_bits_unchecked(bits)
    }

    /// Builds a set from a raw mask; bits at or above `F::COUNT` are dropped.
    #[must_use]
    pub const fn from_bits(bits: u128) -> Self {
        Self::from_bits_unchecked(bits & Self::all().bits)
    }

    /// The raw mask: bit `i` is set when the Field with index `i` is a member.
    #[must_use]
    pub const fn bits(self) -> u128 {
        self.bits
    }

    fn bit(field: F) -> u128 {
        let () = CapacityCheck::<F>::OK;
        1u128 << field.index()
    }

    /// Adds `field`; returns whether it was newly inserted.
    pub fn insert(&mut self, field: F) -> bool {
        let added = !self.contains(field);
        self.bits |= Self::bit(field);
        added
    }

    /// Removes `field`; returns whether it was present.
    pub fn remove(&mut self, field: F) -> bool {
        let present = self.contains(field);
        self.bits &= !Self::bit(field);
        present
    }

    /// Whether `field` is a member.
    #[must_use]
    pub fn contains(self, field: F) -> bool {
        self.bits & Self::bit(field) != 0
    }

    /// Fields in both sets: a single bitwise AND.
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self::from_bits_unchecked(self.bits & other.bits)
    }

    /// Fields in either set.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self::from_bits_unchecked(self.bits | other.bits)
    }

    /// Fields in `self` but not in `other`.
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self::from_bits_unchecked(self.bits & !other.bits)
    }

    /// Whether the set has no members.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }

    /// Number of members.
    #[must_use]
    pub const fn len(self) -> usize {
        self.bits.count_ones() as usize
    }

    /// Dense indices of the members, ascending.
    pub fn indices(self) -> impl Iterator<Item = usize> {
        let bits = self.bits;
        (0..Self::CAPACITY).filter(move |i| bits & (1u128 << i) != 0)
    }
}

impl<F: FieldIdent> Default for FieldSet<F> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<F: FieldIdent> fmt::Debug for FieldSet<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("FieldSet")
            .field(&format_args!("{:#b}", self.bits))
            .finish()
    }
}

impl<F: FieldIdent> std::ops::BitAnd for FieldSet<F> {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        self.intersection(rhs)
    }
}

impl<F: FieldIdent> std::ops::BitOr for FieldSet<F> {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl<F: FieldIdent> FromIterator<F> for FieldSet<F> {
    fn from_iter<I: IntoIterator<Item = F>>(iter: I) -> Self {
        let mut set = Self::empty();
        for field in iter {
            set.insert(field);
        }
        set
    }
}

impl<F: FieldIdent> Extend<F> for FieldSet<F> {
    fn extend<I: IntoIterator<Item = F>>(&mut self, iter: I) {
        for field in iter {
            self.insert(field);
        }
    }
}

/// One dirty Field of an [`UpdatePatch`] and its new value.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchEntry {
    index: usize,
    name: &'static str,
    value: FilterValue,
}

impl PatchEntry {
    /// Dense index of the Field (`FieldIdent::index`).
    #[must_use]
    pub fn index(&self) -> usize {
        self.index
    }

    /// Snapshot-canonical name of the Field (`FieldIdent::name`), the
    /// serialization key a dialect writes.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The new value.
    #[must_use]
    pub fn value(&self) -> &FilterValue {
        &self.value
    }
}

/// Sparse update: dirty Fields + their new values, serializable per Provider dialect.
/// Produced by form dirty-tracking (ADR-009).
///
/// Entries are kept in ascending Field-index order; setting a Field twice keeps
/// the last value. A PATCH dialect serializes [`UpdatePatch::entries`] only; a
/// PUT dialect overlays them on the `previous` Record.
pub struct UpdatePatch<R: Resource> {
    dirty: FieldSet<R::Field>,
    entries: Vec<PatchEntry>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> UpdatePatch<R> {
    /// An empty patch.
    #[must_use]
    pub fn new() -> Self {
        Self {
            dirty: FieldSet::empty(),
            entries: Vec::new(),
            _marker: PhantomData,
        }
    }

    /// Marks `field` dirty with `value`, replacing any earlier value.
    pub fn set(&mut self, field: R::Field, value: FilterValue) {
        let index = field.index();
        self.dirty.insert(field);
        let entry = PatchEntry {
            index,
            name: field.name(),
            value,
        };
        match self.entries.binary_search_by_key(&index, |e| e.index) {
            Ok(pos) => self.entries[pos] = entry,
            Err(pos) => self.entries.insert(pos, entry),
        }
    }

    /// Builder form of [`UpdatePatch::set`].
    #[must_use]
    pub fn with(mut self, field: R::Field, value: FilterValue) -> Self {
        self.set(field, value);
        self
    }

    /// The dirty set.
    #[must_use]
    pub fn dirty(&self) -> FieldSet<R::Field> {
        self.dirty
    }

    /// The new value of `field`, when dirty.
    #[must_use]
    pub fn get(&self, field: R::Field) -> Option<&FilterValue> {
        self.get_index(field.index())
    }

    /// The new value of the Field with dense index `index`, when dirty.
    #[must_use]
    pub fn get_index(&self, index: usize) -> Option<&FilterValue> {
        self.entries
            .binary_search_by_key(&index, |e| e.index)
            .ok()
            .map(|pos| &self.entries[pos].value)
    }

    /// Dirty entries in ascending Field-index order.
    #[must_use]
    pub fn entries(&self) -> &[PatchEntry] {
        &self.entries
    }

    /// Number of dirty Fields.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no Field is dirty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<R: Resource> Default for UpdatePatch<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R: Resource> Clone for UpdatePatch<R> {
    fn clone(&self) -> Self {
        Self {
            dirty: self.dirty,
            entries: self.entries.clone(),
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> fmt::Debug for UpdatePatch<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpdatePatch")
            .field("resource", &R::KEY)
            .field("dirty", &self.dirty)
            .field("entries", &self.entries)
            .finish()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// Hand-written test Resource with a 7-variant field enum.
    pub(crate) struct Contacts;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum ContactField {
        Id,
        Name,
        Email,
        Phone,
        City,
        Balance,
        CreatedAt,
    }

    pub(crate) const ALL_FIELDS: [ContactField; 7] = [
        ContactField::Id,
        ContactField::Name,
        ContactField::Email,
        ContactField::Phone,
        ContactField::City,
        ContactField::Balance,
        ContactField::CreatedAt,
    ];

    impl FieldIdent for ContactField {
        const COUNT: usize = 7;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Name => "name",
                Self::Email => "email",
                Self::Phone => "phone",
                Self::City => "city",
                Self::Balance => "balance",
                Self::CreatedAt => "created_at",
            }
        }
    }

    impl Resource for Contacts {
        const KEY: &'static str = "contacts";
        type Record = BTreeMap<String, String>;
        type Id = u64;
        type Field = ContactField;
        type CreatePayload = BTreeMap<String, String>;
    }

    #[test]
    fn field_set_intersection_is_one_mask_and_matches_set_semantics() {
        use ContactField::{City, Email, Name, Phone};
        let filter: FieldSet<ContactField> = [Name, Email, City].into_iter().collect();
        let dirty: FieldSet<ContactField> = [Email, Phone, City].into_iter().collect();

        let hit = filter & dirty;
        assert_eq!(hit.bits(), filter.bits() & dirty.bits());
        assert_eq!(hit, filter.intersection(dirty));

        let filter_set: BTreeSet<usize> = filter.indices().collect();
        let dirty_set: BTreeSet<usize> = dirty.indices().collect();
        let expected: BTreeSet<usize> = filter_set.intersection(&dirty_set).copied().collect();
        assert_eq!(hit.indices().collect::<BTreeSet<_>>(), expected);
        for field in ALL_FIELDS {
            assert_eq!(
                hit.contains(field),
                filter.contains(field) && dirty.contains(field)
            );
        }
        assert_eq!(hit.len(), 2);
    }

    #[test]
    fn field_set_all_covers_exactly_count_fields() {
        let all = FieldSet::<ContactField>::all();
        assert_eq!(all.len(), ContactField::COUNT);
        assert!(ALL_FIELDS.iter().all(|f| all.contains(*f)));
        assert_eq!(FieldSet::<ContactField>::from_bits(u128::MAX), all);
        assert!(FieldSet::<ContactField>::empty().is_empty());
        let mut set = FieldSet::<ContactField>::empty();
        assert!(set.insert(ContactField::Balance));
        assert!(!set.insert(ContactField::Balance));
        assert!(set.remove(ContactField::Balance));
        assert!(set.is_empty());
        assert_eq!(all.difference(all), FieldSet::empty());
    }

    /// A test dialect: a PATCH body keyed by Snapshot-canonical field names.
    fn patch_dialect<R: Resource>(patch: &UpdatePatch<R>) -> BTreeMap<&'static str, String> {
        patch
            .entries()
            .iter()
            .map(|e| (e.name(), format!("{:?}", e.value())))
            .collect()
    }

    #[test]
    fn update_patch_serializes_only_dirty_fields() {
        let patch = UpdatePatch::<Contacts>::new()
            .with(ContactField::Email, FilterValue::Text("a@b.c".into()))
            .with(ContactField::City, FilterValue::Text("Lima".into()));

        let payload = patch_dialect(&patch);
        assert_eq!(
            payload.keys().copied().collect::<Vec<_>>(),
            vec!["city", "email"]
        );
        assert_eq!(patch.len(), 2);
        assert_eq!(
            patch.dirty(),
            [ContactField::Email, ContactField::City]
                .into_iter()
                .collect()
        );
        assert!(patch.get(ContactField::Name).is_none());
    }

    #[test]
    fn update_patch_last_set_wins_and_keeps_index_order() {
        let mut patch = UpdatePatch::<Contacts>::new();
        patch.set(ContactField::City, FilterValue::Text("Lima".into()));
        patch.set(ContactField::Name, FilterValue::Text("Ana".into()));
        patch.set(ContactField::City, FilterValue::Text("Quito".into()));
        assert_eq!(patch.len(), 2);
        assert_eq!(
            patch.get(ContactField::City),
            Some(&FilterValue::Text("Quito".into()))
        );
        let order: Vec<_> = patch.entries().iter().map(PatchEntry::index).collect();
        assert_eq!(order, vec![1, 4]);
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn field_set_and_patch_are_send_and_sync_for_any_resource() {
        assert_send_sync::<FieldSet<ContactField>>();
        assert_send_sync::<UpdatePatch<Contacts>>();
    }
}
