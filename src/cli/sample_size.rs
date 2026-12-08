use cassiopeia_ngsi_v2::settings::page_size::PageSize;
use thiserror::Error;

/// How many entities of each type `ngsi-v2 scaffold` samples from a broker when `--sample` is left
/// out.
pub const DEFAULT_SAMPLE: PageSize = PageSize::of::<100>();

/// Why a `--sample` is no number of entities a request asks for.
#[derive(Debug, Error)]
#[error("a sample is 1 to 1000 entities of each type")]
pub struct SampleError;

/// Reads a `--sample`: a number of entities one request asks for, 1 to 1000.
///
/// # Errors
///
/// Returns [`SampleError`] for a text that is no such number.
pub fn sample(text: &str) -> Result<PageSize, SampleError> {
    text.parse::<u64>().ok().and_then(|count| PageSize::try_from(count).ok()).ok_or(SampleError)
}

#[cfg(test)]
mod tests {
    use crate::cli::sample_size::{DEFAULT_SAMPLE, sample};
    use cassiopeia_ngsi_v2::settings::page_size::PageSize;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_sample_reads_the_ends_of_its_range_and_is_a_hundred_by_default() {
        assert_eq!(sample("1").map(PageSize::get).ok(), Some(1));
        assert_eq!(sample("1000").map(PageSize::get).ok(), Some(1000));
        assert_eq!(DEFAULT_SAMPLE.get(), 100);
    }
}
