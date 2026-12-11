use std::io;
use zip::result::ZipError;

/// Errors that can occur while parsing KML or KMZ input.
#[derive(Debug, thiserror::Error)]
pub enum KmlIngestError {
    /// The KML/KMZ ingestor was handed an in-memory byte payload; it needs a file.
    #[error("the KML ingestor requires a file, not bytes")]
    RequiresFile,

    /// The KMZ archive could not be opened, or its root document could not be located or opened.
    #[error(transparent)]
    Zip(#[from] ZipError),

    /// The KMZ archive holds no entry whose name ends in `.kml`, so it has no root document.
    #[error("the KMZ archive holds no .kml document")]
    NoRootDocument,

    /// The KMZ archive's root document declares more uncompressed bytes than the archive may inflate
    /// to, so it is refused before any of it is read.
    #[error("the KMZ archive's root document declares {declared} bytes, more than the {limit} bytes the archive may inflate to")]
    InflatesPastLimit { declared: u64, limit: u64 },

    /// The document nests its elements deeper than the parser may follow, so it is refused before
    /// it is parsed.
    #[error("the KML document nests its elements more than {limit} deep")]
    NestedTooDeep { limit: usize },

    /// The thread that parses the document could not be started.
    #[error("failed to start the thread that parses the KML document")]
    ParseThread(#[source] io::Error),

    /// The input could not be parsed as KML.
    #[error(transparent)]
    Read(#[from] ::kml::Error),
}
