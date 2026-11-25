use crate::entity::{
    dataset_id::DatasetId,
    ngsi_ld_uri::NgsiLdUri,
    representation::{SerializeRepr, concise, normalized, simplified},
    value_type::ValueType,
};
use cassiopeia_common::representation::NgsiLdRepresentation;
use cassiopeia_geometry::geometry::NgsiLdGeometry;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, Serializer};
use typed_builder::TypedBuilder;

/// An NGSI-LD `GeoProperty` attribute (ETSI GS CIM 009 v1.9.1, clause 4.7).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TypedBuilder)]
pub struct NgsiLdGeoProperty {
    /// The geometry, restricted to the six types clause 4.7 admits.
    pub value: NgsiLdGeometry,
    /// The datatype the mapping declared for the value (ETSI GS CIM 009 v1.9.1 table 5.2.7-1).
    #[serde(rename = "valueType", default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub value_type: Option<ValueType>,
    /// When the geometry was observed.
    #[serde(rename = "observedAt", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub observed_at: Option<DateTime<Utc>>,
    /// When the geometry ceases to hold (ETSI GS CIM 009 v1.9.1 clause 4.22).
    #[serde(rename = "expiresAt", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// The dataset this instance belongs to (ETSI GS CIM 009 v1.9.1 clause 4.5.5.1).
    #[serde(rename = "datasetId", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub dataset_id: Option<DatasetId>,
    /// The broker-assigned instance identifier (a URI).
    #[serde(rename = "instanceId", skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    pub instance_id: Option<NgsiLdUri>,
}

impl NgsiLdGeoProperty {
    /// Builds a geo property carrying `geometry` with no qualifiers.
    #[must_use]
    pub fn new(geometry: NgsiLdGeometry) -> NgsiLdGeoProperty {
        NgsiLdGeoProperty::builder().value(geometry).build()
    }
}

impl SerializeRepr for NgsiLdGeoProperty {
    fn serialize_repr<S: Serializer>(&self, serializer: S, representation: NgsiLdRepresentation) -> Result<S::Ok, S::Error> {
        match representation {
            NgsiLdRepresentation::Normalized => normalized::serialize_geo_property(self, serializer),
            NgsiLdRepresentation::Concise => concise::serialize_geo_property(self, serializer),
            NgsiLdRepresentation::Simplified => simplified::serialize_geo_property(self, serializer),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::attribute::geo_property::NgsiLdGeoProperty;
    use cassiopeia_geometry::geometry::NgsiLdGeometry;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_new_geo_property_holds_its_geometry_and_no_qualifiers() {
        let geo = NgsiLdGeoProperty::new(NgsiLdGeometry::Point {
            coordinates: [1.5, 2.5].into(),
        });

        assert_eq!(
            geo.value,
            NgsiLdGeometry::Point {
                coordinates: [1.5, 2.5].into(),
            }
        );
        assert_eq!(geo.observed_at, None);
        assert_eq!(geo.dataset_id, None);
    }
}
