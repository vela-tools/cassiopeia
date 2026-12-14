use std::{borrow::Cow, error::Error, str::from_utf8};

/// How completely a response body was captured.
///
/// A capture is bounded so a broker that answers with a multi-megabyte error page cannot be held in
/// memory whole, and the outcome is recorded rather than inferred: a diagnostic that echoes a body
/// has to be able to say the echo is partial.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum BodyCapture {
    /// Every byte the response carried was captured.
    Complete,
    /// The body exceeded the cap and was cut short.
    Truncated {
        /// How many bytes the response carried before the cut.
        total: usize,
    },
    /// The body went on past the bytes captured and the read stopped there, so how many bytes it
    /// carried is not known.
    Cut,
    /// The body could not be read off the wire at all.
    Unreadable {
        /// The rendered transport failure, kept as text because the capture outlives the reader.
        reason: Box<str>,
    },
}

/// A response body captured for diagnostics, together with how completely it was captured.
///
/// This lives in the foundation crate because both the broker writer (which reads bodies off the
/// wire) and the collector (which reads them off a schema download) need the identical value, and
/// because a diagnostic carries one as context. It holds bytes only, so the foundation crate gains
/// no HTTP dependency.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CapturedBody {
    /// The captured bytes, never longer than the cap the capture was taken under.
    bytes: Vec<u8>,
    /// How completely those bytes represent the response.
    capture: BodyCapture,
}

impl CapturedBody {
    /// Captures `bytes`, cutting the capture at `cap` bytes when the body is longer.
    ///
    /// A cut never splits a UTF-8 character, so echoing the capture cannot manufacture a replacement
    /// character that reads as corrupt output from the peer: a character the cut would split is left
    /// out, which discards at most three bytes. A body that is not UTF-8 before the cut is cut at
    /// the cap itself, for the lossy rendering to handle, because discarding good bytes would be
    /// worse.
    #[must_use]
    pub fn capped(bytes: Vec<u8>, cap: usize) -> CapturedBody {
        let total = bytes.len();
        CapturedBody::counted(bytes, total, cap)
    }

    /// Captures `head`, the first bytes of a body of `total` bytes, cutting the capture at `cap`
    /// bytes as [`CapturedBody::capped`] does.
    ///
    /// A body read off the wire need not be kept whole to be echoed: its first bytes are kept while
    /// its length is taken from what counted or declared it, so a body of any length is captured in
    /// bounded memory and still reports its true size. A head shorter than the body ends in a cut
    /// of its own, so a character split there is left out as at the cap.
    #[must_use]
    pub fn counted(head: Vec<u8>, total: usize, cap: usize) -> CapturedBody {
        let bytes = if head.len() < total { cut_short(head, cap) } else { within(head, cap) };
        let capture = if bytes.len() == total {
            BodyCapture::Complete
        } else {
            BodyCapture::Truncated { total }
        };
        CapturedBody { bytes, capture }
    }

    /// Captures `head`, the first bytes of a body whose read stopped before the body ended, cutting
    /// the capture at `cap` bytes as [`CapturedBody::capped`] does.
    ///
    /// A body that declared no length and is read no further than its head never says how long it
    /// is, so the capture says only that it went on. The head ends in a cut of its own, so a
    /// character split there is left out as at the cap.
    #[must_use]
    pub fn cut(head: Vec<u8>, cap: usize) -> CapturedBody {
        CapturedBody {
            bytes: cut_short(head, cap),
            capture: BodyCapture::Cut,
        }
    }

    /// Records that the body could not be read, naming the transport failure that stopped it.
    #[must_use]
    pub fn unreadable(reason: &dyn Error) -> CapturedBody {
        CapturedBody {
            bytes: Vec::new(),
            capture: BodyCapture::Unreadable {
                reason: reason.to_string().into_boxed_str(),
            },
        }
    }

    /// Re-cuts an already-captured body down to `cap` bytes for display.
    ///
    /// A body is captured generously so it can be deserialized and echoed narrowly so it can be
    /// read, and the original length survives the second cut: a capture that was already truncated
    /// keeps reporting the response's true size, not the size of the first cut.
    #[must_use]
    pub fn echo(&self, cap: usize) -> CapturedBody {
        if self.bytes.len() <= cap {
            return self.clone();
        }

        let capture = match &self.capture {
            BodyCapture::Truncated { total } => BodyCapture::Truncated { total: *total },
            BodyCapture::Cut => BodyCapture::Cut,
            BodyCapture::Complete | BodyCapture::Unreadable { .. } => BodyCapture::Truncated { total: self.bytes.len() },
        };
        CapturedBody {
            bytes: whole_characters(&self.bytes[..cap]).to_vec(),
            capture,
        }
    }

    /// The captured bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// How completely the body was captured.
    #[must_use]
    pub const fn capture(&self) -> &BodyCapture {
        &self.capture
    }

    /// Whether nothing was captured, either because the body was empty or because it was unreadable.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The capture rendered as text, replacing any byte sequence that is not valid UTF-8.
    #[must_use]
    pub fn text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.bytes)
    }
}

/// `bytes`, cut at `cap` when they are longer, without the character the cut splits.
fn within(bytes: Vec<u8>, cap: usize) -> Vec<u8> {
    if bytes.len() > cap { cut_short(bytes, cap) } else { bytes }
}

/// `bytes`, whose end is a cut, cut again at `cap` when they are longer, without the character
/// either cut splits.
fn cut_short(mut bytes: Vec<u8>, cap: usize) -> Vec<u8> {
    bytes.truncate(cap);
    let whole = whole_characters(&bytes).len();
    bytes.truncate(whole);
    bytes
}

/// `bytes` without the character a cut at their end split, if it split one.
///
/// Only an incomplete sequence at the very end is left out, never more than three bytes. Bytes that
/// are not UTF-8 before it are kept, cut included, for the lossy rendering to handle.
fn whole_characters(bytes: &[u8]) -> &[u8] {
    match from_utf8(bytes) {
        // No error length means the input ended inside a character.
        Err(error) if error.error_len().is_none() => &bytes[..error.valid_up_to()],
        Ok(_) | Err(_) => bytes,
    }
}

#[cfg(test)]
mod tests {
    use crate::captured_body::{BodyCapture, CapturedBody};
    use pretty_assertions::assert_eq;
    use std::io::Error;

    #[test]
    fn a_body_within_the_cap_is_captured_whole() {
        let body = CapturedBody::capped(b"{\"detail\":\"bad\"}".to_vec(), 64);

        assert_eq!(body.capture(), &BodyCapture::Complete);
        assert_eq!(body.text(), "{\"detail\":\"bad\"}");
    }

    #[test]
    fn a_body_past_the_cap_is_cut_and_reports_its_true_length() {
        let body = CapturedBody::capped(vec![b'x'; 100], 10);

        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 100 });
        assert_eq!(body.bytes().len(), 10);
    }

    #[test]
    fn the_head_of_a_longer_body_reports_the_length_counted() {
        let body = CapturedBody::counted(vec![b'x'; 8], 5000, 16);

        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5000 });
        assert_eq!(body.bytes().len(), 8);
    }

    #[test]
    fn a_head_longer_than_the_cap_is_cut_and_reports_the_length_counted() {
        let body = CapturedBody::counted(vec![b'x'; 100], 5000, 10);

        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5000 });
        assert_eq!(body.bytes().len(), 10);
    }

    #[test]
    fn a_head_that_is_the_whole_body_is_complete() {
        let body = CapturedBody::counted(b"short".to_vec(), 5, 16);

        assert_eq!(body.capture(), &BodyCapture::Complete);
        assert_eq!(body.text(), "short");
    }

    #[test]
    fn a_cut_lands_on_a_character_boundary() {
        // Each 'é' is two bytes, so a cap of 3 falls inside the second one and must walk back to 2.
        let body = CapturedBody::capped("éé".as_bytes().to_vec(), 3);

        assert_eq!(body.text(), "é");
        assert!(!body.text().contains('\u{fffd}'));
    }

    #[test]
    fn an_unreadable_body_carries_the_reason_and_no_bytes() {
        let body = CapturedBody::unreadable(&Error::other("connection reset"));

        assert!(body.is_empty());
        let BodyCapture::Unreadable { reason } = body.capture() else {
            panic!("expected an unreadable capture");
        };
        assert!(reason.contains("connection reset"));
    }

    #[test]
    fn an_echo_narrows_the_capture_while_keeping_the_original_length() {
        let body = CapturedBody::capped(vec![b'y'; 5000], 4096).echo(16);

        assert_eq!(body.bytes().len(), 16);
        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5000 });
    }

    #[test]
    fn a_head_whose_read_stopped_says_only_that_the_body_went_on() {
        let body = CapturedBody::cut(vec![b'x'; 8], 16);

        assert_eq!(body.capture(), &BodyCapture::Cut);
        assert_eq!(body.bytes().len(), 8);
    }

    #[test]
    fn a_head_whose_read_stopped_is_cut_at_the_cap_on_a_character_boundary() {
        let body = CapturedBody::cut("ééé".as_bytes().to_vec(), 3);

        assert_eq!(body.capture(), &BodyCapture::Cut);
        assert_eq!(body.text(), "é");
    }

    #[test]
    fn an_echo_of_a_body_whose_read_stopped_still_says_only_that_it_went_on() {
        let body = CapturedBody::cut(vec![b'y'; 2048], 2048).echo(16);

        assert_eq!(body.bytes().len(), 16);
        assert_eq!(body.capture(), &BodyCapture::Cut);
    }

    #[test]
    fn a_head_whose_read_stopped_inside_a_character_at_the_cap_leaves_that_character_out() {
        // The read kept exactly the cap, and the cap fell after the first byte of a two-byte 'é'.
        let body = CapturedBody::cut([vec![b'x'; 2047], vec![0xC3]].concat(), 2048);

        assert_eq!(body.capture(), &BodyCapture::Cut);
        assert_eq!(body.bytes(), vec![b'x'; 2047]);
        assert!(!body.text().contains('\u{fffd}'));
    }

    #[test]
    fn a_head_shorter_than_the_body_counted_leaves_out_the_character_its_end_splits() {
        // The first two of the three bytes of a '€'.
        let body = CapturedBody::counted([vec![b'x'; 2046], vec![0xE2, 0x82]].concat(), 5000, 2048);

        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5000 });
        assert_eq!(body.bytes(), vec![b'x'; 2046]);
    }

    #[test]
    fn a_whole_body_that_ends_inside_a_character_is_kept_as_it_was_sent() {
        assert_eq!(CapturedBody::counted(vec![b'x', 0xC3], 2, 16).bytes(), [b'x', 0xC3]);
        assert_eq!(CapturedBody::capped(vec![b'x', 0xC3], 16).bytes(), [b'x', 0xC3]);
    }

    #[test]
    fn a_head_that_is_not_utf_8_before_its_end_keeps_every_byte() {
        assert_eq!(CapturedBody::cut(vec![0xFF, b'x', 0xC3], 16).bytes(), [0xFF, b'x', 0xC3]);
    }

    #[test]
    fn a_cut_before_a_stray_continuation_byte_keeps_the_whole_character_ahead_of_it() {
        let body = CapturedBody::capped(vec![b'a', 0xC3, 0xA9, 0x80, b'b'], 3);

        assert_eq!(body.text(), "aé");
        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 5 });
    }

    #[test]
    fn an_echo_never_splits_a_character() {
        let body = CapturedBody::capped("€€".as_bytes().to_vec(), 64).echo(4);

        assert_eq!(body.text(), "€");
        assert_eq!(body.capture(), &BodyCapture::Truncated { total: 6 });
    }

    #[test]
    fn an_echo_of_a_short_body_changes_nothing() {
        let body = CapturedBody::capped(b"short".to_vec(), 4096);

        assert_eq!(body.echo(16), body);
    }
}
