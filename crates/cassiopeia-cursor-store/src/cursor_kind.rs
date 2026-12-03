use derive_more::{Constructor, Display};

/// The kind of input a cursor store belongs to, and the store format this version of Cassiopeia
/// reads and writes for it: what a store records about itself when it is created, and is checked
/// against when it is opened.
///
/// Each kind numbers its formats its own way, so a format names nothing without its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorKind {
    /// The kind as a store records it.
    name: &'static str,
    /// The format a store of the kind is read and written in.
    format: StoreFormat,
    /// How a message names an input of the kind, article included, as a refusal of a store of
    /// another kind ends with it.
    input: &'static str,
}

/// The number of a store format of one kind of input, such as 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, Constructor)]
pub struct StoreFormat(u32);

impl CursorKind {
    /// The kind `name`, as a store records it, whose stores are read and written in `format`, and
    /// whose inputs a message names as `input`, article included.
    // Written by hand: the constructor `derive_more::Constructor` expands to for a struct with named
    // fields spells each field out twice, which clippy's `redundant_field_names` refuses.
    #[must_use]
    pub const fn new(name: &'static str, format: StoreFormat, input: &'static str) -> CursorKind {
        CursorKind { name, format, input }
    }

    /// The kind as a store records it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The format a store of the kind is read and written in.
    #[must_use]
    pub const fn format(&self) -> StoreFormat {
        self.format
    }

    /// How a message names an input of the kind.
    #[must_use]
    pub const fn input(&self) -> &'static str {
        self.input
    }
}

#[cfg(test)]
mod tests {
    use crate::cursor_kind::{CursorKind, StoreFormat};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_kind_states_its_name_its_format_and_how_its_inputs_are_named() {
        let kind = CursorKind::new("other", StoreFormat::new(3), "an input of the other kind");

        assert_eq!(
            (kind.name(), kind.format().to_string(), kind.input()),
            ("other", "3".to_owned(), "an input of the other kind")
        );
    }
}
