use crate::downloaded_file::DownloadedFile;
use cassiopeia_common::masked_url::MaskedUrl;
use getset::Getters;
use mediatype::MediaTypeBuf;
use std::{io::Result as IoResult, path::Path};
use tempfile::NamedTempFile;

/// A resource a server served, read in full into `B`, with the URL it was served from and the media
/// type the server declared for it.
///
/// A body is held in memory unless it was downloaded, which writes it to a temporary file as it
/// arrives.
#[derive(Debug, Getters)]
pub struct FetchedBody<B = Vec<u8>> {
    /// The body, read whole.
    #[getset(skip)]
    body: B,
    /// The URL the body was served from, after every redirect, masked as the requested URL is.
    #[getset(get = "pub")]
    served_from: MaskedUrl,
    /// The `Content-Type` the server answered with, when it sent a parseable one.
    #[getset(get = "pub")]
    content_type: Option<MediaTypeBuf>,
}

impl<B> FetchedBody<B> {
    /// Pairs a body read whole with the URL it was served from and its declared media type.
    pub(crate) const fn new(body: B, served_from: MaskedUrl, content_type: Option<MediaTypeBuf>) -> FetchedBody<B> {
        FetchedBody {
            body,
            served_from,
            content_type,
        }
    }
}

impl FetchedBody {
    /// The body's bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.body
    }
}

impl FetchedBody<NamedTempFile> {
    /// Moves the temporary file the body was written to to `path`, replacing any file there, and
    /// returns the download that names it.
    ///
    /// # Errors
    ///
    /// Returns the failure to move the file, which is removed instead.
    pub(crate) fn persist(self, path: &Path) -> IoResult<DownloadedFile> {
        // The error hands the temporary file back, and dropping it with the error removes it.
        self.body.persist(path).map_err(|failure| failure.error)?;
        Ok(DownloadedFile::new(path.to_path_buf(), self.served_from, self.content_type))
    }
}
