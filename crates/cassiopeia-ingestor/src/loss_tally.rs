//! The first few of one kind of loss, kept to name, and how many there were in all, which every ingestor that counts its losses shares.

/// The first few of one kind of loss, kept to name, and how many there were in all, so a source that
/// loses something on every line costs no more memory than one that loses it once.
#[derive(Debug, PartialEq, Eq)]
pub struct LossTally<T> {
    /// The first losses, in snapshot order.
    named: Vec<T>,
    /// How many losses are kept to name.
    limit: usize,
    /// How many losses there were, the named ones included.
    total: u64,
}

impl<T> LossTally<T> {
    /// An empty tally that names up to `limit` losses.
    pub(crate) const fn new(limit: usize) -> LossTally<T> {
        LossTally {
            named: Vec::new(),
            limit,
            total: 0,
        }
    }

    /// Counts one more loss, keeping it to name while fewer than the limit are kept.
    pub(crate) fn record(&mut self, loss: T) {
        if self.named.len() < self.limit {
            self.named.push(loss);
        }
        self.total = self.total.saturating_add(1);
    }

    /// The first losses, in snapshot order.
    #[must_use]
    pub fn named(&self) -> &[T] {
        &self.named
    }

    /// How many losses there were in all.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }

    /// How many losses there were past the named ones, which a report counts rather than names.
    #[must_use]
    pub fn unnamed(&self) -> u64 {
        // A tally names at most its limit, which is small, so the named count fits a u64.
        self.total.saturating_sub(u64::try_from(self.named.len()).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use crate::loss_tally::LossTally;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_tally_names_its_first_losses_and_counts_every_one() {
        let mut tally = LossTally::new(3);
        (0..5).for_each(|loss| tally.record(loss));

        assert_eq!(tally.named(), [0, 1, 2]);
        assert_eq!(tally.total(), 5);
        assert_eq!(tally.unnamed(), 2);
    }
}
