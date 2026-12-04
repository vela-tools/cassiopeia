use cassiopeia_cursor_store::cursor_name::CursorName;
use cassiopeia_ngsi_v2::api_root::ApiRoot;
use getset::Getters;

/// The selection an incremental read of a broker asks for differs from the one its cursor recorded,
/// so the read ignored the position, started again at its initial point, or from nothing without
/// one, and replaces the position with what it reads.
///
/// A position is true only for the selection it was read with: read on from it, a changed selection
/// would never read an entity it adds that last changed before the mark.
#[derive(Debug, Clone, PartialEq, Eq, Getters)]
#[getset(get = "pub")]
pub struct CursorSelectionChanged {
    /// The API root the read was built on.
    root: ApiRoot,
    /// The cursor whose recorded selection differs.
    cursor: CursorName,
}

impl CursorSelectionChanged {
    /// The changed selection of the read of `root` through `cursor`.
    // Written by hand: the constructor `derive_more::Constructor` expands to for a struct with named
    // fields spells each field out twice, which clippy's `redundant_field_names` refuses.
    #[must_use]
    pub const fn new(root: ApiRoot, cursor: CursorName) -> CursorSelectionChanged {
        CursorSelectionChanged { root, cursor }
    }
}
