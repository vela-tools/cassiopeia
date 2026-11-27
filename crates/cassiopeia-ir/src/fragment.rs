use crate::{relationship_object::RelationshipObject, shared_record::SharedRecord, source_position::SourcePosition};
use cassiopeia_mapping::template::{record_bindings::RecordBindings, run_variables::RunVariables};
use cassiopeia_ngsi_ld::entity::{ngsi_ld_uri::NgsiLdUri, scope::NgsiLdScope};
use chrono::{DateTime, Utc};
use getset::Getters;
use typed_builder::TypedBuilder;

/// A partial intermediate representation of an entity, produced during early transformation.
#[derive(Debug, Clone, Getters, TypedBuilder)]
#[getset(get = "pub")]
pub struct Fragment {
    /// The source data used to derive this fragment, shared with every other fragment of its record.
    #[builder(setter(into))]
    source_data: SharedRecord,
    /// The pre-calculated identifier of the target entity.
    target_id: NgsiLdUri,
    /// Where the record the fragment was expanded from stands in the run's sources; every fragment
    /// of one record shares it.
    position: SourcePosition,
    /// The resolved scope of the entity.
    #[builder(default = None)]
    scope: Option<NgsiLdScope>,
    /// The resolved entity `expiresAt` (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    #[builder(default = None)]
    expires_at: Option<DateTime<Utc>>,
    /// The objects of the relationships the fragment's entity holds, in the order its record names
    /// them.
    #[builder(default)]
    objects: Vec<RelationshipObject>,
    /// The run variables of the input the source data came from, which every template of the
    /// fragment's mapping reads it with; none for an input that sets no variables.
    #[builder(default = RunVariables::none())]
    variables: RunVariables,
    /// What the record binds the templates of the fragment's entity that are resolved once its
    /// records are merged to read beside it: the identifiers of the record's entities and the item
    /// the entity is produced for.
    #[builder(default = RecordBindings::none())]
    bindings: RecordBindings,
}

/// The owned constituent parts of a [`Fragment`], produced by [`Fragment::into_parts`].
///
/// Each field is the [`Fragment`] field of the same name.
#[derive(Debug)]
pub struct FragmentParts {
    /// The source data used to derive the fragment.
    pub source_data: SharedRecord,
    /// The pre-calculated identifier of the target entity.
    pub target_id: NgsiLdUri,
    /// Where the fragment's record stands in the run's sources.
    pub position: SourcePosition,
    /// The resolved scope of the entity.
    pub scope: Option<NgsiLdScope>,
    /// The resolved entity `expiresAt` (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    pub expires_at: Option<DateTime<Utc>>,
    /// The objects of the relationships the fragment's entity holds.
    pub objects: Vec<RelationshipObject>,
    /// The run variables the source data is read with.
    pub variables: RunVariables,
    /// What the record binds the entity's templates to read beside it.
    pub bindings: RecordBindings,
}

impl Fragment {
    /// Deconstructs the fragment into its owned parts, consuming it.
    ///
    /// The resolver is the fragment's last owner: it hands the record, the scope, and the expiry
    /// straight to the entity store, so taking them by value here is what keeps the source record
    /// from being deep copied on its way in.
    #[must_use]
    pub fn into_parts(self) -> FragmentParts {
        FragmentParts {
            source_data: self.source_data,
            target_id: self.target_id,
            position: self.position,
            scope: self.scope,
            expires_at: self.expires_at,
            objects: self.objects,
            variables: self.variables,
            bindings: self.bindings,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        fragment::Fragment,
        relationship_key::RelationshipKey,
        relationship_object::RelationshipObject,
        relationship_path::RelationshipPath,
        source_position::SourcePosition,
    };
    use cassiopeia_mapping::template::run_variables::RunVariables;
    use cassiopeia_ngsi_ld::entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri};
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::{Map, json};

    fn urn(value: &str) -> NgsiLdUri {
        value.parse::<NgsiLdUri>().expect("valid urn")
    }

    #[test]
    fn accessors_expose_the_builder_inputs() {
        let object = RelationshipObject::new(
            RelationshipKey::Path(RelationshipPath::flat(NameBuf::new("refRoad").expect("valid"))),
            urn("urn:ngsi-ld:Road:1"),
        );
        let expires_at = Utc.with_ymd_and_hms(2026, 10, 25, 13, 0, 0).unwrap();
        let fragment = Fragment::builder()
            .source_data(json!({"t": 1}))
            .target_id(urn("urn:ngsi-ld:Station:1"))
            .position(SourcePosition::first_of(1).advanced(7))
            .expires_at(Some(expires_at))
            .objects(vec![object.clone()])
            .build();
        assert_eq!(**fragment.source_data(), json!({"t": 1}));
        assert_eq!(fragment.target_id(), &urn("urn:ngsi-ld:Station:1"));
        assert_eq!(fragment.position(), &SourcePosition::first_of(1).advanced(7));
        assert_eq!(fragment.scope(), &None);
        assert_eq!(fragment.expires_at(), &Some(expires_at));
        assert_eq!(fragment.objects(), &[object]);
        assert_eq!(fragment.variables(), &RunVariables::none());
    }

    #[test]
    fn a_fragment_carries_its_position_and_the_run_variables_of_its_input_into_its_parts() {
        let mut variables = Map::new();
        variables.insert("network".to_string(), json!("bikes"));
        let variables = RunVariables::new(variables);

        let parts = Fragment::builder()
            .source_data(json!({"id": 1}))
            .target_id(urn("urn:ngsi-ld:Station:bikes-1"))
            .position(SourcePosition::first_of(0).advanced(4))
            // The fragment takes its own handle on the shared map, while the test keeps one to compare.
            .variables(variables.clone())
            .build()
            .into_parts();

        assert_eq!(*parts.source_data, json!({"id": 1}));
        assert_eq!(parts.position, SourcePosition::first_of(0).advanced(4));
        assert_eq!(parts.variables.address(), variables.address());
    }
}
