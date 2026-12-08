use std::{borrow::Cow, collections::HashMap};

/// Whether a candidate's name may be numbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The name is kept as it is: no other candidate can take it, and it is never numbered.
    Kept,
    /// The name is numbered where a candidate before it, or a kept one, took it first.
    Numbered,
}

/// How two names are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameComparison {
    /// As written, as JSON-LD compares terms.
    Exact,
    /// Without regard to case, as a file system that does not tell `Device` from `device` compares
    /// file names.
    IgnoringCase,
}

impl NameComparison {
    /// The form of `name` two names are compared in.
    fn key(self, name: &str) -> Cow<'_, str> {
        match self {
            NameComparison::Exact => Cow::Borrowed(name),
            NameComparison::IgnoringCase => Cow::Owned(name.to_lowercase()),
        }
    }
}

/// The name one candidate asks to be written under, before names that ask for one name are told
/// apart, and what asks for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate<O> {
    /// The name it asks for.
    pub text: String,
    /// Whether that name may be numbered.
    pub standing: Standing,
    /// What asks for it, which a later candidate that collides with it names.
    pub owner: O,
}

/// The name one candidate is written under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allocated<O> {
    /// The name.
    pub text: String,
    /// What took the name asked for first, when this one had to be numbered.
    pub collided_with: Option<O>,
}

/// The names `candidates` are written under, in their order, told apart as `comparison` compares
/// them.
///
/// A kept name is never changed, since a name another candidate repairs to must not take a legal
/// name away from the one that has it. Every other candidate, in order, takes the name it asks for
/// when no name before it took it, and else that name followed by `_2`, `_3` and so on, the first
/// that is free.
#[must_use]
pub fn allocate<O: Copy>(candidates: Vec<Candidate<O>>, comparison: NameComparison) -> Vec<Allocated<O>> {
    let mut taken: HashMap<String, O> = candidates
        .iter()
        .filter(|candidate| candidate.standing == Standing::Kept)
        .map(|candidate| (comparison.key(&candidate.text).into_owned(), candidate.owner))
        .collect();
    candidates
        .into_iter()
        .map(|candidate| match candidate.standing {
            Standing::Kept => Allocated {
                text: candidate.text,
                collided_with: None,
            },
            Standing::Numbered => {
                let collided_with = taken.get(comparison.key(&candidate.text).as_ref()).copied();
                let text = match collided_with {
                    Some(_) => {
                        let mut ordinal = 2_u32;
                        loop {
                            let numbered = format!("{}_{ordinal}", candidate.text);
                            if !taken.contains_key(comparison.key(&numbered).as_ref()) {
                                break numbered;
                            }
                            ordinal += 1;
                        }
                    }
                    None => candidate.text,
                };
                taken.insert(comparison.key(&text).into_owned(), candidate.owner);
                Allocated { text, collided_with }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::name_allocation::{Allocated, Candidate, NameComparison, Standing, allocate};
    use pretty_assertions::assert_eq;

    fn candidate(text: &str, standing: Standing, owner: u8) -> Candidate<u8> {
        Candidate {
            text: text.to_owned(),
            standing,
            owner,
        }
    }

    fn allocated(text: &str, collided_with: Option<u8>) -> Allocated<u8> {
        Allocated {
            text: text.to_owned(),
            collided_with,
        }
    }

    #[test]
    fn names_that_ask_for_one_name_are_numbered_in_their_order() {
        assert_eq!(
            allocate(
                vec![
                    candidate("a_b", Standing::Numbered, 0),
                    candidate("a_b", Standing::Numbered, 1),
                    candidate("a_b", Standing::Numbered, 2)
                ],
                NameComparison::Exact
            ),
            [allocated("a_b", None), allocated("a_b_2", Some(0)), allocated("a_b_3", Some(0))]
        );
    }

    #[test]
    fn a_kept_name_keeps_its_name_whatever_asks_for_it_first() {
        assert_eq!(
            allocate(
                vec![
                    candidate("a_b", Standing::Numbered, 0),
                    candidate("a_b", Standing::Kept, 1),
                    candidate("a_b_2", Standing::Kept, 2)
                ],
                NameComparison::Exact
            ),
            [allocated("a_b_3", Some(1)), allocated("a_b", None), allocated("a_b_2", None)]
        );
    }

    #[test]
    fn names_of_another_case_are_one_name_only_when_case_is_ignored() {
        let candidates = || {
            vec![
                candidate("mappings", Standing::Kept, 0),
                candidate("Device", Standing::Numbered, 1),
                candidate("device", Standing::Numbered, 2),
                candidate("Mappings", Standing::Numbered, 3),
                candidate("device_2", Standing::Numbered, 4),
            ]
        };

        assert_eq!(
            allocate(candidates(), NameComparison::IgnoringCase),
            [
                allocated("mappings", None),
                allocated("Device", None),
                allocated("device_2", Some(1)),
                allocated("Mappings_2", Some(0)),
                allocated("device_2_2", Some(2)),
            ]
        );
        assert_eq!(
            allocate(candidates(), NameComparison::Exact)
                .into_iter()
                .map(|allocated| allocated.text)
                .collect::<Vec<_>>(),
            ["mappings", "Device", "device", "Mappings", "device_2"]
        );
    }
}
