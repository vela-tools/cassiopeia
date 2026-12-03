use crate::{
    document::entity_label::EntityLabel,
    template::namespace_reads::{BoundNamespace, NamespaceRead, namespace_reads},
};
use derive_more::Display;
use std::collections::BTreeSet;

/// The members of a namespace some template reads: the labels it reads through `ids`, or the
/// members of the item it reads through `item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamespaceReads<M> {
    /// Exactly these members; none, for a namespace no template reads.
    Members(BTreeSet<M>),
    /// Any member: a template reads the namespace whole, or by a key it computes.
    Whole,
}

impl<M: Ord> NamespaceReads<M> {
    /// No member at all.
    #[must_use]
    pub const fn nothing() -> NamespaceReads<M> {
        NamespaceReads::Members(BTreeSet::new())
    }

    /// Whether the member `member` is read.
    #[must_use]
    pub fn reads(&self, member: &M) -> bool {
        match self {
            NamespaceReads::Members(members) => members.contains(member),
            NamespaceReads::Whole => true,
        }
    }

    /// Whether no member is read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            NamespaceReads::Members(members) => members.is_empty(),
            NamespaceReads::Whole => false,
        }
    }

    /// Adds every member `other` reads.
    fn absorb(&mut self, other: NamespaceReads<M>) {
        match (&mut *self, other) {
            (NamespaceReads::Members(members), NamespaceReads::Members(more)) => members.extend(more),
            (NamespaceReads::Whole, NamespaceReads::Members(_) | NamespaceReads::Whole) => {}
            (NamespaceReads::Members(_), NamespaceReads::Whole) => *self = NamespaceReads::Whole,
        }
    }

    /// What the template `source` reads of `namespace`, each member it names read as `member` reads
    /// it; a member that names nothing `member` accepts reads nothing.
    fn of_source(source: &str, namespace: BoundNamespace, member: impl Fn(&str) -> Option<M>) -> NamespaceReads<M> {
        let mut reads = NamespaceReads::nothing();
        for read in namespace_reads(source, namespace) {
            match read {
                NamespaceRead::Member(name) => reads.absorb(NamespaceReads::Members(member(name).into_iter().collect())),
                NamespaceRead::Whole => reads.absorb(NamespaceReads::Whole),
            }
        }
        reads
    }
}

/// The name of one member of an item that is an object, as a template reads it through `item`,
/// such as `code` in `{{ item.code }}`: a key of the source's own object, kept as the source writes
/// it.
#[derive(Debug, Clone, Display, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[display("{_0}")]
pub struct ItemMember(Box<str>);

impl ItemMember {
    /// The member named `name`.
    #[must_use]
    pub fn new(name: &str) -> ItemMember {
        ItemMember(Box::from(name))
    }

    /// The member's name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the templates of an entity template that are resolved once its records are merged read
/// beside the record and the run variables: the labels they read through `ids`, and the members of
/// the item they read through `item`.
///
/// The entity's `id`, `each`, `scope` and `expiresAt`, and the objects of its relationships, are
/// rendered while the record is expanded, so what they read never travels with the record, but for
/// the object of a `Relationship` of one object: records that give one entity keep the first such
/// object, so what it reads travels with each record for a disagreement between them to be found.
/// Every other template, such as an attribute's value or a qualifier, is resolved after the
/// entity's records are merged, against what each record bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingReads {
    /// The labels read through `ids`.
    ids: NamespaceReads<EntityLabel>,
    /// The members of the item read through `item`.
    item: NamespaceReads<ItemMember>,
}

impl BindingReads {
    /// Nothing read, the starting point the reads of an entity's templates are added to.
    #[must_use]
    pub const fn nothing() -> BindingReads {
        BindingReads {
            ids: NamespaceReads::nothing(),
            item: NamespaceReads::nothing(),
        }
    }

    /// What the template `source`, compiled under namespaces that read `ids` and `item`, reads of
    /// them.
    #[must_use]
    pub fn of_source(source: &str) -> BindingReads {
        BindingReads {
            ids: NamespaceReads::of_source(source, BoundNamespace::Ids, |label| EntityLabel::new(label).ok()),
            item: NamespaceReads::of_source(source, BoundNamespace::Item, |member| Some(ItemMember::new(member))),
        }
    }

    /// What this reads of `ids` alone, for templates that read `item` as the item of their own
    /// declaration's `each`, which no record keeps, rather than the item of their entity.
    #[must_use]
    pub fn without_item(self) -> BindingReads {
        BindingReads {
            ids: self.ids,
            item: NamespaceReads::nothing(),
        }
    }

    /// Adds everything `other` reads.
    pub fn absorb(&mut self, other: BindingReads) {
        self.ids.absorb(other.ids);
        self.item.absorb(other.item);
    }

    /// The labels read through `ids`.
    #[must_use]
    pub const fn ids(&self) -> &NamespaceReads<EntityLabel> {
        &self.ids
    }

    /// The members of the item read through `item`.
    #[must_use]
    pub const fn item(&self) -> &NamespaceReads<ItemMember> {
        &self.item
    }

    /// Whether nothing beside the record and the run variables is read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.item.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        template::binding_reads::{BindingReads, ItemMember, NamespaceReads},
    };
    use pretty_assertions::assert_eq;

    fn labels(names: &[&str]) -> NamespaceReads<EntityLabel> {
        NamespaceReads::Members(names.iter().map(|name| EntityLabel::new(*name).unwrap()).collect())
    }

    fn members(names: &[&str]) -> NamespaceReads<ItemMember> {
        NamespaceReads::Members(names.iter().map(|name| ItemMember::new(name)).collect())
    }

    #[test]
    fn a_template_reads_the_labels_and_the_item_members_it_names() {
        let reads = BindingReads::of_source("{{ ids.owner }}-{{ item.code }}");
        assert_eq!(reads.ids(), &labels(&["owner"]));
        assert_eq!(reads.item(), &members(&["code"]));
        assert!(!reads.is_empty());
    }

    #[test]
    fn a_template_reading_neither_namespace_reads_nothing() {
        let reads = BindingReads::of_source("{{ code }}-{{ this.ids }}-{{ this['item'] }}");
        assert!(reads.is_empty());
        assert_eq!(reads, BindingReads::nothing());
    }

    #[test]
    fn the_reads_of_several_templates_add_up_and_a_whole_read_reads_every_member() {
        let mut reads = BindingReads::of_source("{{ ids.owner }}-{{ item.code }}");
        reads.absorb(BindingReads::of_source("{{ ids.models | first }}-{{ item['name'] }}"));
        assert_eq!(reads.ids(), &labels(&["models", "owner"]));
        assert_eq!(reads.item(), &members(&["code", "name"]));

        reads.absorb(BindingReads::of_source("{{ ids | length }}-{{ item }}"));
        assert_eq!(reads.ids(), &NamespaceReads::Whole);
        assert!(reads.ids().reads(&EntityLabel::new("anything").unwrap()));
        assert_eq!(reads.item(), &NamespaceReads::Whole);
        assert!(reads.item().reads(&ItemMember::new("anything")));
    }

    #[test]
    fn reads_without_the_item_keep_the_labels_alone() {
        let reads = BindingReads::of_source("{{ ids.owner }}-{{ item.code }}").without_item();

        assert_eq!(reads.ids(), &labels(&["owner"]));
        assert_eq!(reads.item(), &members(&[]));
    }

    #[test]
    fn a_label_no_entity_template_can_have_is_read_as_no_label() {
        assert_eq!(BindingReads::of_source("{{ ids['not a label'] }}").ids(), &labels(&[]));
    }

    #[test]
    fn an_item_member_reads_as_the_name_the_source_writes() {
        let member = ItemMember::new("station id");

        assert_eq!((member.as_str(), member.to_string()), ("station id", "station id".to_owned()));
    }
}
