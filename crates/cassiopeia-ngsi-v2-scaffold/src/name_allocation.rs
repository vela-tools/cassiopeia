use std::collections::HashMap;

/// The name one served name asks to be written under, before names that repair to one name are told
/// apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate<'s> {
    /// The name as served.
    pub(crate) served: &'s str,
    /// The name it asks to be written under.
    pub(crate) text: String,
    /// Whether that is the served name itself, which no other name can take from it.
    pub(crate) kept: bool,
}

/// The name one served name is written under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Allocated<'s> {
    /// The name.
    pub(crate) text: String,
    /// The served name that took the name asked for first, when this one had to be numbered.
    pub(crate) collided_with: Option<&'s str>,
}

/// The names `candidates` are written under, in their order.
///
/// A kept name is never changed, since a name another served name repairs to must not take a legal
/// name away from the attribute that has it. Every other candidate, in order, takes the name it asks
/// for when no name before it took it, and else that name followed by `_2`, `_3` and so on, the first
/// that is free.
pub(crate) fn allocate(candidates: Vec<Candidate<'_>>) -> Vec<Allocated<'_>> {
    // The map of names taken keeps each name beside the one the candidate is written under.
    let mut taken: HashMap<String, &str> = candidates
        .iter()
        .filter(|candidate| candidate.kept)
        .map(|candidate| (candidate.text.clone(), candidate.served))
        .collect();
    candidates
        .into_iter()
        .map(|candidate| {
            if candidate.kept {
                return Allocated {
                    text: candidate.text,
                    collided_with: None,
                };
            }
            let collided_with = taken.get(&candidate.text).copied();
            let text = if collided_with.is_some() {
                let mut ordinal = 2_u32;
                loop {
                    let numbered = format!("{}_{ordinal}", candidate.text);
                    if !taken.contains_key(&numbered) {
                        break numbered;
                    }
                    ordinal += 1;
                }
            } else {
                candidate.text
            };
            // The map of names taken keeps each name beside the one the candidate is written under.
            taken.insert(text.clone(), candidate.served);
            Allocated { text, collided_with }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::name_allocation::{Allocated, Candidate, allocate};
    use pretty_assertions::assert_eq;

    fn candidate<'s>(served: &'s str, text: &str) -> Candidate<'s> {
        Candidate {
            served,
            text: text.to_owned(),
            kept: served == text,
        }
    }

    fn allocated<'s>(text: &str, collided_with: Option<&'s str>) -> Allocated<'s> {
        Allocated {
            text: text.to_owned(),
            collided_with,
        }
    }

    #[test]
    fn names_that_repair_to_one_name_are_numbered_in_the_order_first_seen() {
        assert_eq!(
            allocate(vec![candidate("a-b", "a_b"), candidate("a.b", "a_b"), candidate("a b", "a_b")]),
            [allocated("a_b", None), allocated("a_b_2", Some("a-b")), allocated("a_b_3", Some("a-b"))]
        );
    }

    #[test]
    fn a_legal_name_keeps_its_name_whatever_repairs_to_it_first() {
        assert_eq!(
            allocate(vec![candidate("a-b", "a_b"), candidate("a_b", "a_b"), candidate("a_b_2", "a_b_2")]),
            [allocated("a_b_3", Some("a_b")), allocated("a_b", None), allocated("a_b_2", None)]
        );
    }
}
