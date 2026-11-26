use crate::template::{TemplateSource, filter::direct_filter::DirectFilter, source_rewrite::with_safe_expressions};
use std::fmt;
use vec1::Vec1;

/// A `{% filter <name> %}…{% endfilter %}` section of a composite URI template whose every
/// expression inserts its value raw: the section's text is joined from its body, the filter applied
/// to the whole of it, and the result inserted into the URI as it is.
///
/// This is how a value is cleaned as a whole before it becomes part of a URI, as in
/// `urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ x | safe }}{% endfilter %}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterSection {
    /// The filter applied to the section's text.
    filter: DirectFilter,
    /// The templates whose texts are joined into the section's text, each written without its
    /// `| safe`. The section's text is absent when any template that reads the record resolves to
    /// nothing, by the rule of
    /// [`resolve_joined`](crate::template::resolver::TemplateResolver::resolve_joined).
    body: Vec1<TemplateSource>,
}

impl FilterSection {
    /// The section applying `filter` to the text `body` joins into.
    #[must_use]
    pub const fn new(filter: DirectFilter, body: Vec1<TemplateSource>) -> FilterSection {
        FilterSection { filter, body }
    }

    /// The filter applied to the section's text.
    #[must_use]
    pub const fn filter(&self) -> DirectFilter {
        self.filter
    }

    /// The templates whose texts are joined into the section's text.
    #[must_use]
    pub const fn body(&self) -> &Vec1<TemplateSource> {
        &self.body
    }
}

// Manual because the section is written as the statements around its body, each expression of which
// is marked raw again, which no derive writes.
impl fmt::Display for FilterSection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{{% filter {} %}}", self.filter)?;
        self.body
            .iter()
            .try_for_each(|template| formatter.write_str(with_safe_expressions(template).as_str()))?;
        formatter.write_str("{% endfilter %}")
    }
}
