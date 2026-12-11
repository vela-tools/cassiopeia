use cassiopeia_common::collection::CollectionName;

/// A layer of a shapefile source without a `.prj`, whose coordinates were taken as EPSG:4326 and
/// emitted unchanged.
#[derive(Debug, PartialEq, Eq)]
pub struct UnprojectedLayer {
    /// The collection the layer's records carry: its basename in a bundle of several layers, and
    /// `None` for the lone layer of a source, which the source itself names.
    pub collection: Option<CollectionName>,
}
