use crate::template::filter::{date_subtract_seconds::DATE_SUBTRACT_SECONDS, json_decode::JSON_DECODE};
use strum::{EnumIter, IntoEnumIterator};

/// A filter only a mapping format v4 template may call: registered with the one engine every
/// template shares, and refused in a template of any other format, which writes its replacement.
///
/// Exists for mapping format v4 only, and is removed with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
pub enum V4Filter {
    /// `json_decode`, which `as_json` replaces.
    JsonDecode,
    /// `date_subtract_seconds`, which `date_shift` replaces.
    DateSubtractSeconds,
}

impl V4Filter {
    /// The name a template applies the filter by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            V4Filter::JsonDecode => JSON_DECODE,
            V4Filter::DateSubtractSeconds => DATE_SUBTRACT_SECONDS,
        }
    }

    /// What a template of another format writes in its place.
    #[must_use]
    pub const fn replacement(self) -> &'static str {
        match self {
            V4Filter::JsonDecode => "read JSON text with `as_json` instead",
            V4Filter::DateSubtractSeconds => "shift a time with `date_shift` instead, writing `seconds=N` as `seconds=-N`",
        }
    }

    /// The v4 filter a template applies by `name`, if `name` is one.
    pub(crate) fn named(name: &str) -> Option<V4Filter> {
        V4Filter::iter().find(|filter| filter.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use crate::template::v4_filter::V4Filter;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_v4_filter_is_found_by_its_name_and_no_other_filter_is() {
        assert_eq!(V4Filter::named("json_decode"), Some(V4Filter::JsonDecode));
        assert_eq!(V4Filter::named("date_subtract_seconds"), Some(V4Filter::DateSubtractSeconds));
        assert_eq!(V4Filter::named("date_shift"), None);
    }
}
