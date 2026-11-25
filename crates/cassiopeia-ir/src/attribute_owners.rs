use cassiopeia_mapping::compiled::compiled_entity_template::CompiledEntityTemplate;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::sync::Arc;

/// Where one attribute declaration sits among the entity templates an entity carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarriedDeclaration {
    /// The index of the declaring entity template among the entity's carried templates, in the
    /// order the entity carries them.
    pub template: usize,
    /// The index of the declaration among that template's attributes, in declaration order.
    pub declaration: usize,
}

/// Which declaration each attribute of an entity joined from several entity templates is taken
/// from.
///
/// Several templates that contribute to one entity may each declare an attribute of the same name,
/// and the attribute is taken whole from one of them: its value, its declaration, and its
/// sub-attributes. The record holds one flag per declaration of every carried template, so it names
/// the owning declaration by position and never copies an attribute name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributeOwners {
    /// Where each carried template's flags start in `owned`, in carried order, followed by the total,
    /// so the flags of template `i` are `starts[i]..starts[i + 1]`.
    starts: SmallVec<[usize; 3]>,
    /// Whether each declaration owns the attribute it names, carried template by carried template,
    /// each template's flags in declaration order.
    owned: Vec<bool>,
}

impl AttributeOwners {
    /// A record for an entity carrying `templates`, in which no declaration owns its attribute yet.
    #[must_use]
    pub fn new(templates: &[Arc<CompiledEntityTemplate>]) -> AttributeOwners {
        let mut starts = SmallVec::with_capacity(templates.len() + 1);
        let mut total = 0;
        starts.push(total);
        for template in templates {
            total += template.attributes().len();
            starts.push(total);
        }
        AttributeOwners {
            starts,
            owned: vec![false; total],
        }
    }

    /// Records that the declaration at `at` owns the attribute it names.
    pub fn claim(&mut self, at: CarriedDeclaration) {
        if let Some(owned) = self.position(at).and_then(|position| self.owned.get_mut(position)) {
            *owned = true;
        }
    }

    /// Whether the declaration at `at` owns the attribute it names.
    #[must_use]
    pub fn owns(&self, at: CarriedDeclaration) -> bool {
        self.position(at).and_then(|position| self.owned.get(position)).is_some_and(|owned| *owned)
    }

    /// The flag of the declaration at `at`, or `None` when the record carries no such declaration.
    fn position(&self, at: CarriedDeclaration) -> Option<usize> {
        let start = *self.starts.get(at.template)?;
        let end = *self.starts.get(at.template + 1)?;
        let position = start + at.declaration;
        (position < end).then_some(position)
    }
}

#[cfg(test)]
mod tests {
    use crate::attribute_owners::{AttributeOwners, CarriedDeclaration};
    use cassiopeia_mapping::{compiled::compiled_entity_template::CompiledEntityTemplate, template::runner::TemplateRunner};
    use cassiopeia_mapping_v4::read::compile;
    use pretty_assertions::assert_eq;
    use std::{path::Path, sync::Arc};

    /// An entity template declaring one attribute per name in `names`.
    fn template(names: &[&str]) -> Arc<CompiledEntityTemplate> {
        let attributes: Vec<String> = names.iter().map(|name| format!(r#"{name}: {{ source: "{{{{ {name} }}}}" }}"#)).collect();
        let document = format!(
            r#"{{ version: "v4", dataModel: "Sensor", identity: {{ entityName: "S-{{{{ id }}}}" }}, attributes: {{ {} }} }}"#,
            attributes.join(", ")
        );
        let (mapping, _) = compile(&document, Path::new("test.json5"), &mut TemplateRunner::new()).unwrap();
        Arc::clone(&mapping.entities()[0])
    }

    #[test]
    fn a_new_record_has_no_owner_for_any_declaration() {
        let owners = AttributeOwners::new(&[template(&["label", "count"]), template(&["label"])]);

        let owned: Vec<bool> = [(0, 0), (0, 1), (1, 0)]
            .into_iter()
            .map(|(template, declaration)| owners.owns(CarriedDeclaration { template, declaration }))
            .collect();
        assert_eq!(owned, [false, false, false]);
    }

    #[test]
    fn a_claimed_declaration_owns_its_attribute_and_no_other_declaration_does() {
        let mut owners = AttributeOwners::new(&[template(&["label", "count"]), template(&["label", "status"])]);

        owners.claim(CarriedDeclaration { template: 1, declaration: 0 });

        let owned: Vec<bool> = [(0, 0), (0, 1), (1, 0), (1, 1)]
            .into_iter()
            .map(|(template, declaration)| owners.owns(CarriedDeclaration { template, declaration }))
            .collect();
        assert_eq!(owned, [false, false, true, false]);
    }

    #[test]
    fn a_declaration_past_its_mapping_s_attributes_is_neither_claimed_nor_owned() {
        let mut owners = AttributeOwners::new(&[template(&["label"]), template(&["label"])]);

        owners.claim(CarriedDeclaration { template: 0, declaration: 1 });

        assert!(!owners.owns(CarriedDeclaration { template: 0, declaration: 1 }));
        assert!(!owners.owns(CarriedDeclaration { template: 1, declaration: 0 }));
        assert!(!owners.owns(CarriedDeclaration { template: 2, declaration: 0 }));
    }
}
