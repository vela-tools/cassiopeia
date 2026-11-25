use cassiopeia_diagnostic::code::mapping_code::MappingCode;
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use getset::{CopyGetters, Getters};

/// Something a mapping document declares that loading it found and kept loading past, such as a key
/// with no effect, to be reported once before any record is read.
///
/// Reading a document is the only place that knows what its format makes of a key, so the finding
/// carries what a report needs and nothing of the format: the code it is counted under, the
/// document's top-level attribute it is found beneath, and the sentence naming it.
#[derive(Debug, Clone, PartialEq, Eq, CopyGetters, Getters)]
pub struct MappingFinding {
    /// The code the finding is counted under.
    #[getset(get_copy = "pub")]
    code: MappingCode,
    /// The top-level attribute of the document the finding is found beneath.
    #[getset(get = "pub")]
    attribute: NameBuf,
    /// The sentence naming exactly what was found and what to do about it.
    #[getset(get = "pub")]
    cause: String,
}

impl MappingFinding {
    /// A finding counted under `code`, beneath the top-level attribute `attribute`, as `cause` says.
    #[must_use]
    pub const fn new(code: MappingCode, attribute: NameBuf, cause: String) -> MappingFinding {
        MappingFinding { code, attribute, cause }
    }
}
