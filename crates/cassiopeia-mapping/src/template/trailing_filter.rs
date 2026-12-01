use crate::template::filter::{direct_filter::DirectFilter, time_filter::TimeFilter};
use derive_more::{Display, From};

/// A filter a rewrite of a template appends to its one expression (see
/// [`with_trailing_filter`](crate::template::source_rewrite::with_trailing_filter)): one Cassiopeia
/// applies itself after a plain reference, such as `as_number`, or one reading a time, such as
/// `as_datetime`, called without arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, From)]
pub enum TrailingFilter {
    /// A filter Cassiopeia applies itself after a plain reference.
    Direct(DirectFilter),
    /// A filter reading a time, called without arguments, so it reads every spelling its
    /// `valueType` reads.
    Time(TimeFilter),
}

#[cfg(test)]
mod tests {
    use crate::template::{
        filter::{direct_filter::DirectFilter, time_filter::TimeFilter},
        trailing_filter::TrailingFilter,
    };
    use pretty_assertions::assert_eq;

    #[test]
    fn a_trailing_filter_is_written_as_the_name_it_is_applied_by() {
        assert_eq!(TrailingFilter::from(DirectFilter::AsNumber).to_string(), "as_number");
        assert_eq!(TrailingFilter::from(TimeFilter::AsDatetime).to_string(), "as_datetime");
    }
}
