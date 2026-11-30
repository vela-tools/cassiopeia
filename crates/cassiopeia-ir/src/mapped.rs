use cassiopeia_mapping::compiled::compiled_entity_template::CompiledEntityTemplate;
use std::sync::Arc;
use vec1::smallvec_v1::SmallVec1;

/// The entity templates that govern one payload.
///
/// A [`Record`](crate::record::Record) or [`Fragment`](crate::fragment::Fragment) always carries
/// exactly one; an extracted [`Entity`](crate::entity::Entity) may carry several, one per entity
/// template that contributed to the same entity id (the current-state join of, say, a static
/// geometry mapping and a temporal state mapping). The inline capacity of one keeps the common
/// single-template case off the heap, and the list holds at least one by its type.
pub type EntityTemplates = SmallVec1<[Arc<CompiledEntityTemplate>; 1]>;

/// A wrapper that pairs a data payload with the entity template(s) that produced or will consume
/// it. A [`Mapped`] always carries at least one entity template.
#[derive(Debug, Clone)]
pub struct Mapped<T> {
    /// The data payload (Record, Fragment, or Entity).
    inner: T,
    /// The entity template(s) associated with the data; never empty.
    templates: EntityTemplates,
}

impl<T> Mapped<T> {
    /// Pairs a data payload with the single entity template that governs it, the common case.
    pub fn new(inner: T, template: Arc<CompiledEntityTemplate>) -> Mapped<T> {
        Mapped {
            inner,
            templates: EntityTemplates::new(template),
        }
    }

    /// Pairs a data payload with several entity templates, for an entity assembled from more than
    /// one template under a shared id.
    pub const fn with_templates(inner: T, templates: EntityTemplates) -> Mapped<T> {
        Mapped { inner, templates }
    }

    /// The wrapped data payload.
    pub const fn inner(&self) -> &T {
        &self.inner
    }

    /// The first entity template governing the payload, for single-template consumers.
    pub fn template(&self) -> &Arc<CompiledEntityTemplate> {
        self.templates.first()
    }

    /// Every entity template governing the payload, in first-seen order.
    pub fn templates(&self) -> &[Arc<CompiledEntityTemplate>] {
        &self.templates
    }

    /// Consumes the wrapper and returns the inner data.
    pub fn into_inner(self) -> T {
        self.inner
    }

    /// Consumes the wrapper and returns the data with its first entity template, for
    /// single-template consumers such as fragment resolution.
    pub fn into_parts(self) -> (T, Arc<CompiledEntityTemplate>) {
        let (template, _) = self.templates.split_off_first();
        (self.inner, template)
    }

    /// Consumes the wrapper and returns the data with every entity template governing it.
    pub fn into_templates(self) -> (T, EntityTemplates) {
        (self.inner, self.templates)
    }

    /// Transforms the inner data while preserving the entity template(s).
    pub fn map<U, F>(self, f: F) -> Mapped<U>
    where
        F: FnOnce(T) -> U,
    {
        Mapped {
            inner: f(self.inner),
            templates: self.templates,
        }
    }
}

impl<T> AsRef<T> for Mapped<T> {
    fn as_ref(&self) -> &T {
        &self.inner
    }
}

#[cfg(test)]
mod tests {
    use crate::mapped::{EntityTemplates, Mapped};
    use cassiopeia_mapping::{compiled::compiled_entity_template::CompiledEntityTemplate, template::runner::TemplateRunner};
    use cassiopeia_mapping_v4::read::compile;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    const DOCUMENT: &str = r#"{
        version: "v4",
        dataModel: "AirQualityObserved",
        identity: { entityName: "Station-{{ id }}" },
        attributes: { temperature: { source: "{{ temperature }}" } },
    }"#;

    fn template() -> Arc<CompiledEntityTemplate> {
        let (mapping, _) = compile(DOCUMENT, Path::new("test.json5"), &mut TemplateRunner::new()).expect("valid mapping");
        Arc::clone(&mapping.entities()[0])
    }

    #[test]
    fn map_transforms_the_inner_value_and_keeps_the_same_template() {
        let mapped = Mapped::new(2_u32, template());
        let original = Arc::clone(mapped.template());
        let mapped = mapped.map(|value| value * 10);
        assert_eq!(*mapped.inner(), 20);
        assert!(Arc::ptr_eq(&original, mapped.template()));
    }

    #[test]
    fn into_parts_and_as_ref_expose_the_wrapped_data() {
        let mapped = Mapped::new("payload".to_string(), template());
        assert_eq!(AsRef::<String>::as_ref(&mapped), "payload");
        let (inner, _template) = mapped.into_parts();
        assert_eq!(inner, "payload");
    }

    #[test]
    fn into_parts_hands_back_the_first_of_several_templates() {
        let (first, second) = (template(), template());
        let mut templates = EntityTemplates::new(Arc::clone(&first));
        templates.extend([second]);

        let ((), carried) = Mapped::with_templates((), templates).into_parts();

        assert!(Arc::ptr_eq(&carried, &first));
    }

    #[test]
    fn with_templates_carries_every_template_and_names_the_first() {
        let mut templates = EntityTemplates::new(template());
        templates.extend([template()]);
        let mapped = Mapped::with_templates(0_u32, templates);
        assert_eq!(mapped.templates().len(), 2);
        let (inner, carried) = mapped.into_templates();
        assert_eq!(inner, 0);
        assert_eq!(carried.len(), 2);
    }
}
