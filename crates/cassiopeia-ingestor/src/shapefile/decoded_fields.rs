use dbase::{FieldError, FieldIterator, FieldValue, NamedValue, ReadableRecord};
use derive_more::IntoIterator;
use std::io::{Read, Seek};

/// One `.dbf` record's fields as `dbase` decodes them: each field's name and value, in the order the
/// table declares its fields.
///
/// The declared order is the order [`StoredFields`](crate::shapefile::stored_fields::StoredFields)
/// holds the same record's stored bytes in, so the two pair up field by field.
#[derive(Debug, IntoIterator)]
pub struct DecodedFields(Vec<(String, FieldValue)>);

impl ReadableRecord for DecodedFields {
    fn read_using<Source, MemoSource>(field_iterator: &mut FieldIterator<Source, MemoSource>) -> Result<DecodedFields, FieldError>
    where
        Source: Read + Seek,
        MemoSource: Read + Seek,
    {
        field_iterator
            .map(|field| field.map(|NamedValue { name, value }| (name.to_owned(), value)))
            .collect::<Result<_, _>>()
            .map(DecodedFields)
    }
}
