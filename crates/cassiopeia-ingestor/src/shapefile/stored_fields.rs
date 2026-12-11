use dbase::{FieldError, FieldIterator, ReadableRecord};
use derive_more::IntoIterator;
use serde::de::SeqAccess;
use serde_bytes::ByteBuf;
use std::{
    io::{Read, Seek},
    iter,
};

/// One `.dbf` record's fields as the file stores them: each field's bytes, padding included, in the
/// order the table declares its fields.
///
/// `dbase` parses a numeric (`N`) field into an `f64` and a float (`F`) field into an `f32` as it
/// reads a record, and keeps neither field's text, so a whole number past 2^53 has lost digits and a
/// stored `1` is no longer told apart from `1.0`. Read a second time as stored bytes, the record
/// keeps that text, which [`StoredField::text`] gives back. The
/// [`AttributeTable`](crate::shapefile::attribute_table::AttributeTable) reads both from the same
/// record.
#[derive(Debug, IntoIterator)]
pub struct StoredFields(Vec<StoredField>);

/// One field's bytes as the `.dbf` stores them.
#[derive(Debug)]
pub struct StoredField(ByteBuf);

impl StoredField {
    /// The text the field stores: its bytes before any NUL that ends them, without the spaces that pad
    /// them, which is the text `dbase` parses a numeric field from. `None` when those bytes are not
    /// UTF-8, which no numeric text is short of.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        let bytes = self.0.split(|byte| *byte == 0).next()?;
        str::from_utf8(bytes).ok().map(|text| text.trim_matches(' '))
    }
}

impl ReadableRecord for StoredFields {
    fn read_using<Source, MemoSource>(field_iterator: &mut FieldIterator<Source, MemoSource>) -> Result<StoredFields, FieldError>
    where
        Source: Read + Seek,
        MemoSource: Read + Seek,
    {
        // `dbase` hands over a field's bytes undecoded only when serde asks its field iterator for a
        // byte buffer.
        let mut fields = &mut *field_iterator;
        iter::from_fn(|| fields.next_element::<ByteBuf>().transpose())
            .map(|bytes| bytes.map(StoredField))
            .collect::<Result<_, _>>()
            .map(StoredFields)
    }
}

#[cfg(test)]
mod tests {
    use crate::shapefile::stored_fields::StoredField;
    use pretty_assertions::assert_eq;
    use serde_bytes::ByteBuf;

    fn stored(bytes: &[u8]) -> StoredField {
        StoredField(ByteBuf::from(bytes))
    }

    #[test]
    fn a_right_aligned_number_is_read_without_its_padding() {
        assert_eq!(stored(b"        -42").text(), Some("-42"));
    }

    #[test]
    fn a_number_ended_by_nul_bytes_is_read_up_to_the_first_of_them() {
        assert_eq!(stored(b"2.50\0\0 7").text(), Some("2.50"));
    }

    #[test]
    fn a_blank_field_is_empty_text() {
        assert_eq!(stored(b"         ").text(), Some(""));
    }

    #[test]
    fn bytes_that_are_not_utf_8_give_no_text() {
        assert_eq!(stored(b" \xff1").text(), None);
    }
}
