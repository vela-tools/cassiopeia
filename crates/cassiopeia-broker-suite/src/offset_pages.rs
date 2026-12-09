//! Reading a collection that pages by `limit` and `offset`, as Orion's entities and Andromeda's do,
//! to its end.

use serde_json::Value;

/// The most items one page holds: the most Orion and Andromeda serve.
pub(crate) const PAGE: usize = 1000;

/// Every item of a collection, page after page: `page` reads the page at an offset, of at most
/// [`PAGE`] items, and a page shorter than that ends the collection.
pub(crate) fn every_page<E>(mut page: impl FnMut(usize) -> Result<Vec<Value>, E>) -> Result<Vec<Value>, E> {
    let mut items = Vec::new();
    for offset in (0_usize..).step_by(PAGE) {
        let found = page(offset)?;
        let full = found.len() == PAGE;
        items.extend(found);
        if !full {
            break;
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use crate::offset_pages::{PAGE, every_page};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::convert::Infallible;

    #[test]
    fn pages_are_read_until_one_is_short() {
        let mut offsets = Vec::new();
        let items = every_page(|offset| {
            offsets.push(offset);
            let count = if offset == 0 { PAGE } else { 3 };
            Ok::<_, Infallible>(vec![json!(1); count])
        })
        .unwrap();

        assert_eq!((items.len(), offsets), (PAGE + 3, vec![0, PAGE]));
        assert_eq!(every_page(|_| Ok::<Vec<Value>, Infallible>(Vec::new())).unwrap(), Vec::<Value>::new());
    }
}
