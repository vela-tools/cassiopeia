use crate::{
    editor::{
        EditorAttribute,
        conversion_error::ConversionError,
        document_building::printed_mapping,
        editor_role::EditorRole,
        node_shape::NodeShape,
        printed_mapping::PrintedMapping,
    },
    model_picker::ModelPicker,
    notification::Notification,
    schema_node_details::SchemaNodeDetails,
    schema_parser::parse_schema,
    screen::wizard::{
        attribute_editor::AttributeEditorState,
        editor_key::EditorKey,
        identity_state::IdentityState,
        model_choice::ModelChoice,
        node_path::NodePath,
        popup::WizardPopup,
        step::WizardStep,
    },
};
use cassiopeia_mapping_v5::entity_id::read_entity_id;
use cassiopeia_ngsi_ld::data_model::DataModel;
use indexmap::IndexMap;
use ratatui::{style::Color, widgets::ListState};
use serde_json::Value;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

/// Everything the mapping wizard keeps between frames: the model picker, the attribute tree being
/// edited, the sub-form states, and any transient popup or notification.
pub struct WizardState {
    /// Which wizard screen is showing.
    pub step: WizardStep,
    /// Set when the user asks to quit the wizard.
    pub should_quit: bool,

    /// The searchable list of model choices, including the create-new action.
    pub model_picker: ModelPicker<ModelChoice>,

    /// The model the mapping targets, set once a model is chosen or a new name is confirmed.
    pub target_model: Option<DataModel>,
    /// The attribute tree being edited, keyed by editing-tree key.
    pub root_attributes: IndexMap<EditorKey, EditorAttribute>,
    /// The path from the tree root to the map currently on screen.
    pub current_path: NodePath,
    /// The attribute names the schema marks required at the top level.
    pub required_fields: HashSet<String>,
    /// The per-node schema detail facts, keyed by path from the root.
    pub schema_details: HashMap<NodePath, SchemaNodeDetails>,

    /// The text entered on the new-model-name screen.
    pub new_model_input: String,
    /// The entity ID step's editing state.
    pub identity_form: IdentityState,
    /// The attribute editor's editing state.
    pub attribute_editor: AttributeEditorState,
    /// Which attribute-list row is highlighted.
    pub attr_list_state: ListState,

    /// The open validation-warning popup, if any.
    pub popup: Option<WizardPopup>,
    /// The transient notification banner, if any.
    pub notification: Option<Notification>,

    /// The mapping the save preview shows, or why it cannot be built, while the preview is open.
    pub preview: Option<Result<PrintedMapping, ConversionError>>,
}

impl WizardState {
    /// Starts the wizard on the model-selection screen, offering `models` plus a create-new action.
    #[must_use]
    pub fn new(models: Vec<DataModel>) -> WizardState {
        let mut choices = vec![ModelChoice::CreateNew];
        choices.extend(models.into_iter().map(ModelChoice::Existing));
        let mut model_picker = ModelPicker::new(choices);
        model_picker.select_first();

        let mut attr_list_state = ListState::default();
        attr_list_state.select(Some(0));

        WizardState {
            step: WizardStep::ModelSelection,
            should_quit: false,
            model_picker,
            target_model: None,
            root_attributes: IndexMap::new(),
            current_path: NodePath::new(),
            required_fields: HashSet::new(),
            schema_details: HashMap::new(),
            new_model_input: String::new(),
            identity_form: IdentityState::default(),
            attribute_editor: AttributeEditorState::adding(EditorRole::Attribute),
            attr_list_state,
            popup: None,
            notification: None,
            preview: None,
        }
    }

    /// Loads a dereferenced schema into the wizard's editing tree.
    pub fn load_schema(&mut self, json: &Value) {
        let parsed = parse_schema(json);
        self.root_attributes = parsed.attributes;
        self.required_fields = parsed.required;
        self.schema_details = parsed.details;
    }

    /// Targets `model` and opens the entity ID step, its `id` prefilled with the identifier of an
    /// entity of the model's type, `urn:ngsi-ld:<Type>:{{ id }}`.
    pub fn choose_model(&mut self, model: DataModel) {
        self.identity_form = IdentityState::prefilled(format!("urn:ngsi-ld:{}:{{{{ id }}}}", model.entity_type()));
        self.target_model = Some(model);
        self.step = WizardStep::IdentityForm;
    }

    /// Reads the typed `id` as the loader reads the `id` of an entity template: the attribute list
    /// opens once it loads, and the step keeps the loader's refusal otherwise.
    pub fn confirm_entity_id(&mut self) {
        match read_entity_id(&self.identity_form.entity_id_template) {
            Ok(_) => {
                self.identity_form.refusal = None;
                self.step = WizardStep::AttributeList;
            }
            Err(reason) => self.identity_form.refusal = Some(reason),
        }
    }

    /// The attribute map at the current navigation depth.
    #[must_use]
    pub fn get_current_map(&self) -> &IndexMap<EditorKey, EditorAttribute> {
        let mut current = &self.root_attributes;
        for segment in self.current_path.segments() {
            match current.get(segment) {
                Some(attribute) => current = &attribute.children,
                None => break,
            }
        }
        current
    }

    /// What the attributes at the current navigation depth are written as: members inside an
    /// object, and otherwise attributes of the entity. A `oneOf` option is written in the place of
    /// its choice, so it keeps the role of the choice.
    #[must_use]
    pub fn current_role(&self) -> EditorRole {
        let mut current = &self.root_attributes;
        let mut role = EditorRole::Attribute;
        for segment in self.current_path.segments() {
            let Some(attribute) = current.get(segment) else { break };
            match attribute.shape {
                NodeShape::Object => role = EditorRole::Member,
                NodeShape::Sourced | NodeShape::OneOf => {}
            }
            current = &attribute.children;
        }
        role
    }

    /// Runs `action` against the attribute map at the current navigation depth, mutably.
    ///
    /// A closure rather than a returned `&mut` keeps each borrow local while the map is descended by
    /// a runtime path.
    pub fn with_current_map_mut<R>(&mut self, action: impl FnOnce(&mut IndexMap<EditorKey, EditorAttribute>) -> R) -> R {
        fn descend<R>(
            map: &mut IndexMap<EditorKey, EditorAttribute>,
            path: &[EditorKey],
            action: impl FnOnce(&mut IndexMap<EditorKey, EditorAttribute>) -> R,
        ) -> R {
            match path.split_first() {
                None => action(map),
                Some((key, rest)) => match map.get_mut(key) {
                    Some(attribute) => descend(&mut attribute.children, rest, action),
                    // The navigation invariant keeps the path valid; a stray segment stops here.
                    None => action(map),
                },
            }
        }

        let path = self.current_path.clone();
        descend(&mut self.root_attributes, path.segments(), action)
    }

    /// The current map's keys, sorted required-first, then containers, then by display text.
    #[must_use]
    pub fn get_current_sorted_keys(&self) -> Vec<EditorKey> {
        let map = self.get_current_map();
        let mut keys: Vec<EditorKey> = map.keys().cloned().collect();
        keys.sort_by(|first, second| {
            let required_first = self.current_path.is_empty() && self.required_fields.contains(first.to_string().as_str());
            let required_second = self.current_path.is_empty() && self.required_fields.contains(second.to_string().as_str());
            let folder_first = map.get(first).is_some_and(EditorAttribute::is_container);
            let folder_second = map.get(second).is_some_and(EditorAttribute::is_container);

            match (required_first, required_second) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (true, true) | (false, false) => match (folder_first, folder_second) {
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (true, true) | (false, false) => first.to_string().cmp(&second.to_string()),
                },
            }
        });
        keys
    }

    /// Whether a `oneOf` option is locked because a sibling option is already mapped.
    #[must_use]
    pub fn is_attribute_disabled(&self, key: &EditorKey) -> bool {
        key.is_one_of_option() && self.check_oneof_sibling_mapped(key)
    }

    /// Whether any sibling `oneOf` option of `key` already carries a source.
    #[must_use]
    pub fn check_oneof_sibling_mapped(&self, key: &EditorKey) -> bool {
        if !key.is_one_of_option() {
            return false;
        }

        self.get_current_map()
            .iter()
            .any(|(sibling_key, sibling)| sibling_key.is_one_of_option() && sibling_key != key && !sibling.source.is_empty())
    }

    /// Descends into the selected container attribute.
    pub fn enter_folder(&mut self) {
        if let Some(index) = self.attr_list_state.selected() {
            let keys = self.get_current_sorted_keys();
            if let Some(key) = keys.get(index)
                && self.get_current_map().get(key).is_some_and(EditorAttribute::is_container)
            {
                self.current_path.push(key.clone());
                self.attr_list_state.select(Some(0));
            }
        }
    }

    /// Steps back out of a container, or back to the entity ID step at the top level.
    pub fn go_back(&mut self) {
        if self.current_path.is_empty() {
            self.step = WizardStep::IdentityForm;
        } else {
            self.current_path.pop();
            self.attr_list_state.select(Some(0));
        }
    }

    /// Opens the attribute editor on a brand-new attribute at the current depth.
    pub fn start_add_attribute(&mut self) {
        self.attribute_editor = AttributeEditorState::adding(self.current_role());
        self.step = WizardStep::AttributeEditor;
    }

    /// Opens the attribute editor pre-filled from the selected attribute.
    pub fn start_edit_attribute(&mut self) {
        let Some(index) = self.attr_list_state.selected() else { return };
        let keys = self.get_current_sorted_keys();
        let Some(key) = keys.get(index) else { return };
        let Some(attribute) = self.get_current_map().get(key) else { return };

        self.attribute_editor = AttributeEditorState::editing(key, attribute, self.current_role());
        self.step = WizardStep::AttributeEditor;
    }

    /// Writes the attribute editor's contents back into the tree, then returns to the list.
    pub fn save_attribute(&mut self) {
        let new_name = self.attribute_editor.name.clone();
        if new_name.trim().is_empty() {
            return;
        }
        // The editor's key is held apart from the editor while the tree is changed.
        let old_key = self.attribute_editor.original_key.clone();

        // A `oneOf` option keeps its typed identity only while its name is untouched; renaming it, or
        // any new attribute, becomes a plain schema field.
        let new_key = match &old_key {
            Some(key) if key.is_one_of_option() && new_name == key.to_string() => key.clone(),
            Some(_) | None => EditorKey::SchemaField(new_name.clone()),
        };

        let children = old_key
            .as_ref()
            .and_then(|old_key| self.with_current_map_mut(|map| map.shift_remove(old_key)))
            .map(|removed| removed.children)
            .unwrap_or_default();

        if let Some(old_key) = &old_key
            && *old_key != new_key
            && self.current_path.is_empty()
            && self.required_fields.remove(old_key.to_string().as_str())
        {
            self.required_fields.insert(new_name);
        }

        let attribute = self.attribute_editor.attribute(children);
        if new_key.is_one_of_option() && !attribute.source.is_empty() {
            self.clear_sibling_options(&new_key);
        }

        self.with_current_map_mut(|map| map.insert(new_key, attribute));
        self.step = WizardStep::AttributeList;
    }

    /// Clears the source of every sibling `oneOf` option, so only the just-saved one stays mapped.
    fn clear_sibling_options(&mut self, saved_key: &EditorKey) {
        self.with_current_map_mut(|map| {
            map.iter_mut()
                .filter(|(key, _)| key.is_one_of_option() && *key != saved_key)
                .for_each(|(_, sibling)| sibling.source.clear());
        });
    }

    /// Deletes the selected attribute, refusing to remove a schema-required top-level field.
    pub fn delete_selected_attribute(&mut self, theme_error: Color) {
        let Some(index) = self.attr_list_state.selected() else { return };
        let keys = self.get_current_sorted_keys();
        let Some(key_to_delete) = keys.get(index) else { return };

        if self.current_path.is_empty() && self.required_fields.contains(key_to_delete.to_string().as_str()) {
            self.notification = Some(Notification::new(
                "Error: Cannot delete a REQUIRED field defined by the Data Model.".to_string(),
                theme_error,
                30,
            ));
            return;
        }

        let is_empty = self.with_current_map_mut(|map| {
            map.shift_remove(key_to_delete);
            map.is_empty()
        });

        if index > 0 {
            self.attr_list_state.select(Some(index - 1));
        } else if is_empty {
            self.attr_list_state.select(None);
        } else {
            self.attr_list_state.select(Some(0));
        }
    }

    /// Opens the save preview on the mapping built from the current editing state, or on why it
    /// cannot be built.
    pub fn open_save_preview(&mut self) {
        self.preview = Some(self.build_mapping());
        self.step = WizardStep::SavePreview;
    }

    /// Builds the mapping from the current editing state, printed as mapping format v5 text and read
    /// back by the loader.
    ///
    /// # Errors
    /// Returns [`ConversionError::NoModel`] before a model is chosen, and the errors of
    /// [`printed_mapping`] otherwise.
    pub fn build_mapping(&self) -> Result<PrintedMapping, ConversionError> {
        let model = self.target_model.as_ref().ok_or(ConversionError::NoModel)?;
        printed_mapping(model, &self.identity_form.entity_id_template, &self.root_attributes)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{EditorAttribute, conversion_error::ConversionError, editor_reading::EditorReading, editor_role::EditorRole, node_shape::NodeShape},
        screen::wizard::{attribute_editor::AttributeEditorState, editor_key::EditorKey, state::WizardState, step::WizardStep},
    };
    use cassiopeia_geometry::geometry::GeometryKind;
    use cassiopeia_mapping::{
        conversion::reading_name::ReadingName,
        document::entity_label::EntityLabel,
        error::MappingError,
        refusal::{declaration_path::DeclarationPath, refusal_reason::RefusalReason},
        template::{TemplateSource, uri::uri_template_error::UriTemplateError},
    };
    use cassiopeia_mapping_v5::{print_error::UnprintableConstruct, read::read};
    use cassiopeia_ngsi_ld::{data_model::DataModel, entity::attribute::NgsiLdAttributeKind, value::types::TemporalValueType};
    use pretty_assertions::assert_eq;
    use std::{path::Path, str::FromStr};

    const WEATHER: &str = "dataModel.Weather/WeatherObserved";

    fn field(name: &str) -> EditorKey {
        EditorKey::SchemaField(name.to_string())
    }

    fn option(index: u32, title: &str) -> EditorKey {
        EditorKey::OneOfOption {
            index,
            title: title.to_string(),
        }
    }

    fn leaf(kind: NgsiLdAttributeKind, reading: EditorReading, parts: &[&str]) -> EditorAttribute {
        let mut attribute = EditorAttribute::new(kind, NodeShape::Sourced, reading);
        attribute.source = parts.iter().copied().map(TemplateSource::new).collect();
        attribute
    }

    fn property(parts: &[&str]) -> EditorAttribute {
        leaf(NgsiLdAttributeKind::Property, EditorReading::AsRead, parts)
    }

    fn targeting(mut attribute: EditorAttribute, target: &str) -> EditorAttribute {
        attribute.target_entity = Some(target.to_owned());
        attribute
    }

    /// The wizard with `model` chosen, its `id` left as prefilled, and `attributes` in its tree.
    fn mapping(model: &str, attributes: Vec<(EditorKey, EditorAttribute)>) -> WizardState {
        let mut state = WizardState::new(Vec::new());
        state.choose_model(DataModel::from_str(model).unwrap());
        state.root_attributes.extend(attributes);
        state
    }

    /// The text of a mapping for the catalog model `WeatherObserved` whose attributes are written
    /// as `lines`, each indented as the entity template's members are.
    fn weather(lines: &[&str]) -> String {
        let members: String = lines.iter().flat_map(|line| ["            ", line, "\n"]).collect();
        format!(
            "{{\n    version: \"v5\",\n    entities: {{\n        weatherObserved: {{\n            id: \"urn:ngsi-ld:WeatherObserved:{{{{ id }}}}\",\n            dataModel: \"{WEATHER}\",\n{members}        }},\n    }},\n}}\n"
        )
    }

    /// Asserts the wizard prints `expected`, written to `file_name`, which the loader loads.
    fn assert_printed(state: &WizardState, file_name: &str, expected: &str) {
        let printed = state.build_mapping().unwrap();

        assert_eq!(printed.text(), expected);
        assert_eq!(printed.file_name(), Path::new(file_name));
        assert!(read(printed.text(), Path::new(file_name)).is_ok());
    }

    fn refusal(state: &WizardState) -> ConversionError {
        state.build_mapping().unwrap_err()
    }

    fn display_keys(state: &WizardState) -> Vec<String> {
        state.get_current_sorted_keys().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn sorted_keys_put_required_then_folders_then_alphabetical() {
        let mut state = WizardState::new(Vec::new());
        state.root_attributes.insert(field("zebra"), property(&[]));
        state.root_attributes.insert(field("alpha"), property(&[]));
        state.root_attributes.insert(
            field("folder"),
            EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead),
        );
        state.root_attributes.insert(field("temperature"), property(&[]));
        state.required_fields.insert("temperature".to_string());

        assert_eq!(display_keys(&state), vec!["temperature", "folder", "alpha", "zebra"]);
    }

    #[test]
    fn sorted_option_keys_tie_break_on_the_display_string() {
        let mut state = WizardState::new(Vec::new());
        state.root_attributes.insert(option(2, "Alpha"), property(&[]));
        state.root_attributes.insert(option(1, "Zulu"), property(&[]));

        assert_eq!(display_keys(&state), vec!["Option 1 - Zulu", "Option 2 - Alpha"]);
    }

    #[test]
    fn an_unmapped_option_is_disabled_once_a_sibling_option_is_mapped() {
        let mut state = WizardState::new(Vec::new());
        state.root_attributes.insert(option(1, "Point"), property(&["{{ t }}"]));
        state.root_attributes.insert(option(2, "Address"), property(&[]));

        assert!(state.is_attribute_disabled(&option(2, "Address")));
        assert!(!state.is_attribute_disabled(&option(1, "Point")));
        assert!(!state.is_attribute_disabled(&field("plain")));
    }

    #[test]
    fn saving_a_mapped_option_clears_its_siblings_sources() {
        let mut state = WizardState::new(Vec::new());
        state.root_attributes.insert(option(1, "Point"), property(&["{{ a }}"]));
        state.root_attributes.insert(option(2, "Address"), property(&["{{ t }}"]));

        let key = option(2, "Address");
        let mut editor = AttributeEditorState::editing(&key, &property(&["{{ t }}"]), EditorRole::Attribute);
        editor.source_parts = vec!["{{ b }}".to_string()];
        state.attribute_editor = editor;
        state.save_attribute();

        assert_eq!(state.root_attributes[&option(1, "Point")].source, Vec::<TemplateSource>::new());
        assert_eq!(state.root_attributes[&option(2, "Address")].source, [TemplateSource::new("{{ b }}")]);
    }

    #[test]
    fn saving_a_container_keeps_its_children_and_reads_as_read() {
        let mut state = WizardState::new(Vec::new());
        let mut address = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead);
        address.children.insert(field("streetAddress"), property(&["{{ street }}"]));
        state.root_attributes.insert(field("address"), address);
        state.start_edit_attribute();
        state.attribute_editor.set_type(NgsiLdAttributeKind::JsonProperty);

        state.save_attribute();

        let saved = &state.root_attributes[&field("address")];
        assert_eq!(
            (saved.attribute_type, saved.shape, saved.reading),
            (NgsiLdAttributeKind::JsonProperty, NodeShape::Object, EditorReading::AsRead)
        );
        assert_eq!(saved.children.keys().map(ToString::to_string).collect::<Vec<_>>(), ["streetAddress"]);
    }

    #[test]
    fn the_attributes_of_an_object_are_its_members_and_a_choice_keeps_its_role() {
        let mut state = WizardState::new(Vec::new());
        let mut address = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead);
        address.children.insert(field("streetAddress"), property(&[]));
        let mut location = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::OneOf, EditorReading::AsRead);
        location.children.insert(option(1, "GeoJSON Point"), property(&[]));
        state.root_attributes.insert(field("address"), address);
        state.root_attributes.insert(field("location"), location);

        assert_eq!(state.current_role(), EditorRole::Attribute);
        state.current_path.push(field("address"));
        assert_eq!(state.current_role(), EditorRole::Member);
        state.current_path.pop();
        state.current_path.push(field("location"));
        assert_eq!(state.current_role(), EditorRole::Attribute);
    }

    #[test]
    fn choosing_a_model_prefills_the_id_of_an_entity_of_its_type() {
        for (model, id) in [
            (WEATHER, "urn:ngsi-ld:WeatherObserved:{{ id }}"),
            ("ExoPlanet", "urn:ngsi-ld:ExoPlanet:{{ id }}"),
        ] {
            let state = mapping(model, Vec::new());

            assert_eq!(state.identity_form.entity_id_template, id, "{model}");
            assert_eq!(state.step, WizardStep::IdentityForm);
            assert!(state.identity_form.refusal.is_none());
        }
    }

    #[test]
    fn a_catalog_model_writes_its_data_model_and_a_reading() {
        let state = mapping(
            WEATHER,
            vec![(
                field("temperature"),
                leaf(NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::Number), &["{{ t }}"]),
            )],
        );

        assert_printed(
            &state,
            "WeatherObserved.json5",
            "{\n    version: \"v5\",\n    entities: {\n        weatherObserved: {\n            id: \"urn:ngsi-ld:WeatherObserved:{{ id }}\",\n            dataModel: \"dataModel.Weather/WeatherObserved\",\n            temperature: { value: \"{{ t }}\", as: \"number\" },\n        },\n    },\n}\n",
        );
    }

    #[test]
    fn a_new_model_writes_its_type_and_no_data_model() {
        let state = mapping("ExoPlanet", vec![(field("name"), property(&["{{ name }}"]))]);

        assert_printed(
            &state,
            "ExoPlanet.json5",
            "{\n    version: \"v5\",\n    entities: {\n        exoPlanet: {\n            id: \"urn:ngsi-ld:ExoPlanet:{{ id }}\",\n            type: \"ExoPlanet\",\n            name: { value: \"{{ name }}\" },\n        },\n    },\n}\n",
        );
    }

    #[test]
    fn a_relationship_links_to_the_target_type_and_a_geo_property_builds_a_point() {
        let state = mapping(
            WEATHER,
            vec![
                (
                    field("refRoad"),
                    targeting(
                        leaf(NgsiLdAttributeKind::Relationship, EditorReading::AsRead, &["{{ road }}"]),
                        "dataModel.Transportation/Road",
                    ),
                ),
                (
                    field("location"),
                    leaf(NgsiLdAttributeKind::GeoProperty, EditorReading::AsRead, &["{{ lon }}", "{{ lat }}"]),
                ),
            ],
        );

        assert_printed(
            &state,
            "WeatherObserved.json5",
            &weather(&[
                r#"refRoad: { type: "Relationship", object: "urn:ngsi-ld:Road:{{ road }}", objectType: "Road" },"#,
                "location: {",
                r#"    type: "GeoProperty","#,
                "    value: {",
                r#"        type: "Point","#,
                r#"        coordinates: ["{{ lon }}", "{{ lat }}"],"#,
                "    },",
                "},",
            ]),
        );
    }

    #[test]
    fn a_time_reading_writes_its_value_type_and_no_as() {
        let state = mapping(
            WEATHER,
            vec![(
                field("departureTime"),
                leaf(NgsiLdAttributeKind::Property, EditorReading::Time(TemporalValueType::DateTime), &["{{ std }}"]),
            )],
        );

        assert_printed(
            &state,
            "WeatherObserved.json5",
            &weather(&[r#"departureTime: { value: "{{ std }}", valueType: "DateTime" },"#]),
        );
    }

    #[test]
    fn an_object_writes_its_members_each_through_the_filter_of_its_reading() {
        let mut address = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead);
        address.children.insert(field("streetAddress"), property(&["{{ street }}"]));
        address.children.insert(
            field("postalCode"),
            leaf(NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::Integer), &["{{ zip }}"]),
        );
        let state = mapping(WEATHER, vec![(field("address"), address)]);

        assert_printed(
            &state,
            "WeatherObserved.json5",
            &weather(&[
                "address: {",
                r#"    value: { streetAddress: "{{ street }}", postalCode: "{{ zip | as_integer }}" },"#,
                "},",
            ]),
        );
    }

    #[test]
    fn a_member_reading_a_template_that_is_no_one_expression_is_refused() {
        let mut address = EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Object, EditorReading::AsRead);
        address.children.insert(
            field("postalCode"),
            leaf(NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::Integer), &["No. {{ zip }}"]),
        );
        let state = mapping(WEATHER, vec![(field("address"), address)]);

        assert!(matches!(
            refusal(&state),
            ConversionError::MemberReading { ref member, reading: EditorReading::Named(ReadingName::Integer) } if member.as_str() == "postalCode"
        ));
    }

    #[test]
    fn three_templates_give_a_point_of_three_coordinates_and_four_are_refused() {
        let three = mapping(
            WEATHER,
            vec![(
                field("location"),
                leaf(NgsiLdAttributeKind::GeoProperty, EditorReading::AsRead, &["{{ x }}", "{{ y }}", "{{ z }}"]),
            )],
        );
        let four = mapping(
            WEATHER,
            vec![(
                field("location"),
                leaf(
                    NgsiLdAttributeKind::GeoProperty,
                    EditorReading::AsRead,
                    &["{{ a }}", "{{ b }}", "{{ c }}", "{{ d }}"],
                ),
            )],
        );

        assert!(
            three
                .build_mapping()
                .unwrap()
                .text()
                .contains(r#"coordinates: ["{{ x }}", "{{ y }}", "{{ z }}"],"#)
        );
        assert!(matches!(refusal(&four), ConversionError::PointCoordinates { parts: 4, .. }));
    }

    #[test]
    fn a_geo_property_read_whole_writes_its_geometry_type() {
        let mut location = leaf(NgsiLdAttributeKind::GeoProperty, EditorReading::AsRead, &["{{ geojson }}"]);
        location.geometry = Some(GeometryKind::Polygon);
        let state = mapping(WEATHER, vec![(field("location"), location)]);

        assert_printed(
            &state,
            "WeatherObserved.json5",
            &weather(&[
                "location: {",
                r#"    type: "GeoProperty","#,
                r#"    value: "{{ geojson }}","#,
                r#"    geometry: { type: "Polygon" },"#,
                "},",
            ]),
        );
    }

    #[test]
    fn several_templates_of_a_property_are_written_as_an_array() {
        let state = mapping(WEATHER, vec![(field("readings"), property(&["{{ a }}", "{{ b }}"]))]);

        assert_printed(
            &state,
            "WeatherObserved.json5",
            &weather(&["readings: {", r#"    value: ["{{ a }}", "{{ b }}"],"#, "},"]),
        );
    }

    #[test]
    fn a_property_read_as_a_geometry_writes_its_geometry_type() {
        let mut shape = leaf(NgsiLdAttributeKind::Property, EditorReading::Named(ReadingName::Geometry), &["{{ shape }}"]);
        shape.geometry = Some(GeometryKind::Point);
        let state = mapping(WEATHER, vec![(field("shape"), shape)]);

        assert_printed(
            &state,
            "WeatherObserved.json5",
            &weather(&[
                "shape: {",
                r#"    value: "{{ shape }}","#,
                r#"    as: "geometry","#,
                r#"    geometry: { type: "Point" },"#,
                "},",
            ]),
        );
    }

    #[test]
    fn a_language_property_is_read_whole_from_one_template() {
        let one = mapping(
            WEATHER,
            vec![(
                field("name"),
                leaf(NgsiLdAttributeKind::LanguageProperty, EditorReading::AsRead, &["{{ names }}"]),
            )],
        );
        let two = mapping(
            WEATHER,
            vec![(
                field("name"),
                leaf(NgsiLdAttributeKind::LanguageProperty, EditorReading::AsRead, &["{{ en }}", "{{ sl }}"]),
            )],
        );

        assert_printed(
            &one,
            "WeatherObserved.json5",
            &weather(&[r#"name: { type: "LanguageProperty", languageMap: "{{ names }}" },"#]),
        );
        assert!(matches!(refusal(&two), ConversionError::LanguageParts { ref attribute } if attribute.as_str() == "name"));
    }

    #[test]
    fn a_vocab_property_writes_a_literal_or_a_template_under_its_reading() {
        let literal = mapping(
            WEATHER,
            vec![(field("status"), leaf(NgsiLdAttributeKind::VocabProperty, EditorReading::AsRead, &["scheduled"]))],
        );
        let template = mapping(
            WEATHER,
            vec![(
                field("category"),
                leaf(NgsiLdAttributeKind::VocabProperty, EditorReading::Named(ReadingName::Iri), &["{{ category }}"]),
            )],
        );
        let refused = mapping(
            WEATHER,
            vec![(
                field("category"),
                leaf(NgsiLdAttributeKind::VocabProperty, EditorReading::Named(ReadingName::Iri), &["not an iri"]),
            )],
        );

        assert_printed(
            &literal,
            "WeatherObserved.json5",
            &weather(&[r#"status: { type: "VocabProperty", vocab: "scheduled" },"#]),
        );
        assert_printed(
            &template,
            "WeatherObserved.json5",
            &weather(&[r#"category: { type: "VocabProperty", vocab: "{{ category }}", as: "iri" },"#]),
        );
        assert!(matches!(refusal(&refused), ConversionError::VocabLiteral { .. }));
    }

    #[test]
    fn a_list_relationship_to_a_target_reads_one_list_or_one_object_per_template() {
        let list = mapping(
            WEATHER,
            vec![(
                field("refRoads"),
                targeting(
                    leaf(NgsiLdAttributeKind::ListRelationship, EditorReading::AsRead, &["{{ roads }}"]),
                    "dataModel.Transportation/Road",
                ),
            )],
        );
        let elements = mapping(
            WEATHER,
            vec![(
                field("refRoads"),
                targeting(
                    leaf(NgsiLdAttributeKind::ListRelationship, EditorReading::AsRead, &["{{ a }}", "{{ b }}"]),
                    "dataModel.Transportation/Road",
                ),
            )],
        );

        assert_printed(
            &list,
            "WeatherObserved.json5",
            &weather(&[
                "refRoads: {",
                r#"    type: "ListRelationship","#,
                r#"    objectList: { each: "{{ roads }}", object: "urn:ngsi-ld:Road:{{ item }}" },"#,
                r#"    objectType: "Road","#,
                "},",
            ]),
        );
        assert_printed(
            &elements,
            "WeatherObserved.json5",
            &weather(&[
                "refRoads: {",
                r#"    type: "ListRelationship","#,
                r#"    objectList: ["urn:ngsi-ld:Road:{{ a }}", "urn:ngsi-ld:Road:{{ b }}"],"#,
                r#"    objectType: "Road","#,
                "},",
            ]),
        );
    }

    #[test]
    fn a_relationship_without_a_target_writes_its_objects_as_typed() {
        let one = mapping(
            WEATHER,
            vec![(
                field("owner"),
                leaf(NgsiLdAttributeKind::Relationship, EditorReading::AsRead, &["{{ owner_uri }}"]),
            )],
        );
        let two = mapping(
            WEATHER,
            vec![(
                field("owner"),
                leaf(NgsiLdAttributeKind::Relationship, EditorReading::AsRead, &["{{ a }}", "{{ b }}"]),
            )],
        );

        assert_printed(
            &one,
            "WeatherObserved.json5",
            &weather(&[r#"owner: { type: "Relationship", object: "{{ owner_uri }}" },"#]),
        );
        assert_printed(
            &two,
            "WeatherObserved.json5",
            &weather(&["owner: {", r#"    type: "Relationship","#, r#"    object: ["{{ a }}", "{{ b }}"],"#, "},"]),
        );
    }

    #[test]
    fn an_object_that_can_never_render_a_uri_is_refused() {
        let state = mapping(
            WEATHER,
            vec![(
                field("refRoad"),
                targeting(
                    leaf(NgsiLdAttributeKind::Relationship, EditorReading::AsRead, &["my road {{ r }}"]),
                    "dataModel.Transportation/Road",
                ),
            )],
        );

        assert!(matches!(
            refusal(&state),
            ConversionError::Object {
                source: UriTemplateError::LiteralText { .. },
                ..
            }
        ));
    }

    #[test]
    fn an_invalid_attribute_name_or_target_model_is_refused() {
        let name = mapping(WEATHER, vec![(field("9bad"), property(&["{{ t }}"]))]);
        let target = mapping(
            WEATHER,
            vec![(
                field("refRoad"),
                targeting(leaf(NgsiLdAttributeKind::Relationship, EditorReading::AsRead, &["{{ road }}"]), "9Road"),
            )],
        );

        assert!(matches!(refusal(&name), ConversionError::AttributeName { ref name, .. } if name == "9bad"));
        assert!(matches!(refusal(&target), ConversionError::TargetEntity { ref entity, .. } if entity == "9Road"));
    }

    #[test]
    fn location_declared_as_no_geo_property_is_refused_by_the_printer() {
        let state = mapping(WEATHER, vec![(field("location"), property(&["{{ location }}"]))]);
        let path = DeclarationPath::document().label(&EntityLabel::new("weatherObserved").unwrap()).key("location");

        assert!(matches!(
            refusal(&state),
            ConversionError::Print(ref refusal) if refusal.path == path && refusal.construct == UnprintableConstruct::GeoPropertyName
        ));
    }

    #[test]
    fn a_name_the_core_context_reserves_is_refused_by_the_loader_naming_the_file() {
        let state = mapping(WEATHER, vec![(field("observedAt"), property(&["{{ at }}"]))]);
        let path = DeclarationPath::document()
            .label(&EntityLabel::new("weatherObserved").unwrap())
            .key("observedAt");

        let ConversionError::Mapping(MappingError::Refused(refused)) = refusal(&state) else {
            panic!("the loader refuses the printed text");
        };
        assert_eq!(refused.document, Path::new("WeatherObserved.json5"));
        assert_eq!(refused.declaration, path);
        assert!(matches!(refused.reason, RefusalReason::ReservedName { .. }));
    }

    #[test]
    fn no_model_builds_no_mapping() {
        assert!(matches!(WizardState::new(Vec::new()).build_mapping(), Err(ConversionError::NoModel)));
    }

    #[test]
    fn opening_the_save_preview_builds_the_mapping() {
        let mut state = mapping(WEATHER, vec![(field("temperature"), property(&["{{ t }}"]))]);

        state.open_save_preview();

        assert_eq!(state.step, WizardStep::SavePreview);
        assert!(matches!(&state.preview, Some(Ok(printed)) if printed.text().contains(r#"temperature: { value: "{{ t }}" },"#)));
    }
}
