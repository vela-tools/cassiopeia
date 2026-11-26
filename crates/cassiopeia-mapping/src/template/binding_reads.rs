use crate::{
    document::entity_label::EntityLabel,
    template::{
        field_path::ITEM,
        ids_reads::{IdsRead, ids_reads},
        top_level_names::top_level_names,
    },
};
use std::collections::BTreeSet;

/// The labels whose identifiers some template reads through `ids`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelReads {
    /// Exactly these labels.
    Labels(BTreeSet<EntityLabel>),
    /// Any label: a template reads the namespace whole, or by a key it computes.
    Every,
}

impl LabelReads {
    /// No label at all.
    #[must_use]
    pub const fn nothing() -> LabelReads {
        LabelReads::Labels(BTreeSet::new())
    }

    /// Whether the identifiers of the entity template labelled `label` are read.
    #[must_use]
    pub fn reads(&self, label: &EntityLabel) -> bool {
        match self {
            LabelReads::Labels(labels) => labels.contains(label),
            LabelReads::Every => true,
        }
    }

    /// Whether no label is read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            LabelReads::Labels(labels) => labels.is_empty(),
            LabelReads::Every => false,
        }
    }

    /// Adds every label `other` reads.
    fn absorb(&mut self, other: LabelReads) {
        match (&mut *self, other) {
            (LabelReads::Labels(labels), LabelReads::Labels(more)) => labels.extend(more),
            (LabelReads::Every, LabelReads::Labels(_) | LabelReads::Every) => {}
            (LabelReads::Labels(_), LabelReads::Every) => *self = LabelReads::Every,
        }
    }
}

/// Whether some template reads the `item` namespace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItemReads {
    /// No template reads it.
    #[default]
    Unread,
    /// Some template reads it.
    Read,
}

/// What the templates of an entity template that are resolved once its records are merged read
/// beside the record and the run variables: the labels they read through `ids`, and whether they
/// read `item`.
///
/// The entity's `id`, `each`, `scope` and `expiresAt`, and the objects of its relationships, are
/// rendered while the record is expanded, so what they read never travels with the record; every
/// other template, such as an attribute's value or a qualifier, is resolved after the entity's
/// records are merged, against what each record bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingReads {
    /// The labels read through `ids`.
    ids: LabelReads,
    /// Whether `item` is read.
    item: ItemReads,
}

impl BindingReads {
    /// Nothing read, the starting point the reads of an entity's templates are added to.
    #[must_use]
    pub const fn nothing() -> BindingReads {
        BindingReads {
            ids: LabelReads::nothing(),
            item: ItemReads::Unread,
        }
    }

    /// What the template `source`, compiled under namespaces that read `ids` and `item`, reads of
    /// them.
    #[must_use]
    pub fn of_source(source: &str) -> BindingReads {
        let mut ids = LabelReads::nothing();
        for read in ids_reads(source) {
            match read {
                IdsRead::Label(label) => ids.absorb(LabelReads::Labels(EntityLabel::new(label).into_iter().collect())),
                IdsRead::Whole => ids.absorb(LabelReads::Every),
            }
        }
        let item = if top_level_names(source).contains(&ITEM) {
            ItemReads::Read
        } else {
            ItemReads::Unread
        };
        BindingReads { ids, item }
    }

    /// Adds everything `other` reads.
    pub fn absorb(&mut self, other: BindingReads) {
        self.ids.absorb(other.ids);
        if other.item == ItemReads::Read {
            self.item = ItemReads::Read;
        }
    }

    /// The labels read through `ids`.
    #[must_use]
    pub const fn ids(&self) -> &LabelReads {
        &self.ids
    }

    /// Whether `item` is read.
    #[must_use]
    pub const fn item(&self) -> ItemReads {
        self.item
    }

    /// Whether nothing beside the record and the run variables is read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.item == ItemReads::Unread
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        template::binding_reads::{BindingReads, ItemReads, LabelReads},
    };
    use pretty_assertions::assert_eq;

    fn labels(names: &[&str]) -> LabelReads {
        LabelReads::Labels(names.iter().map(|name| EntityLabel::new(*name).unwrap()).collect())
    }

    #[test]
    fn a_template_reads_the_labels_it_names_and_the_item_when_it_reads_it() {
        let reads = BindingReads::of_source("{{ ids.owner }}-{{ item.code }}");
        assert_eq!(reads.ids(), &labels(&["owner"]));
        assert_eq!(reads.item(), ItemReads::Read);
        assert!(!reads.is_empty());
    }

    #[test]
    fn a_template_reading_neither_namespace_reads_nothing() {
        let reads = BindingReads::of_source("{{ code }}-{{ this.ids }}-{{ this['item'] }}");
        assert!(reads.is_empty());
        assert_eq!(reads, BindingReads::nothing());
    }

    #[test]
    fn the_reads_of_several_templates_add_up_and_a_whole_read_reads_every_label() {
        let mut reads = BindingReads::of_source("{{ ids.owner }}");
        reads.absorb(BindingReads::of_source("{{ ids.models | first }}"));
        assert_eq!(reads.ids(), &labels(&["models", "owner"]));
        assert_eq!(reads.item(), ItemReads::Unread);

        reads.absorb(BindingReads::of_source("{{ ids | length }}"));
        assert_eq!(reads.ids(), &LabelReads::Every);
        assert!(reads.ids().reads(&EntityLabel::new("anything").unwrap()));
    }
}
