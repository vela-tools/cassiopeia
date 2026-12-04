use std::{collections::HashSet, hash::Hash};

/// The position of the first item of `items` that equals an item before it, if there is one.
///
/// The lists a read names, of service paths or of entity types, name each item once, and a refusal
/// takes the repeated item out of the list it was found in, rather than copying it.
pub(crate) fn first_repeat<T: Eq + Hash>(items: &[T]) -> Option<usize> {
    let mut seen = HashSet::new();
    items.iter().position(|item| !seen.insert(item))
}

#[cfg(test)]
mod tests {
    use crate::first_repeat::first_repeat;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_list_without_repeats_has_none() {
        assert_eq!(first_repeat::<&str>(&[]), None);
        assert_eq!(first_repeat(&["A", "B"]), None);
    }

    #[test]
    fn the_first_item_seen_before_is_found() {
        assert_eq!(first_repeat(&["A", "B", "C", "B", "A"]), Some(3));
    }
}
