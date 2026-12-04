use std::ops::ControlFlow;

/// How many more items, such as Observations or entities, one cycle may write, counted up to the
/// collection limit `L` on them.
#[derive(Debug)]
pub(crate) struct CycleBudget<L> {
    /// The most items the cycle writes.
    limit: L,
    /// The items it wrote so far.
    written: u64,
}

impl<L: Copy + Into<u64>> CycleBudget<L> {
    /// The budget of a cycle that has written nothing, under `limit`.
    pub(crate) const fn new(limit: L) -> CycleBudget<L> {
        CycleBudget { limit, written: 0 }
    }

    /// Counts one more item as written, or breaks with the limit once the cycle has written as many
    /// as it allows, so the item in hand is the first one past it.
    pub(crate) fn spend(&mut self) -> ControlFlow<L> {
        self.check()?;
        self.written += 1;
        ControlFlow::Continue(())
    }

    /// Breaks with the limit once the cycle has written as many items as it allows, so a read stops
    /// before it asks for more.
    pub(crate) fn check(&self) -> ControlFlow<L> {
        if self.written == self.limit.into() {
            return ControlFlow::Break(self.limit);
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use crate::cycle_budget::CycleBudget;
    use cassiopeia_ngsi_v2::settings::entity_limit::EntityLimit;
    use cassiopeia_sensorthings::settings::collect_limits::ObservationLimit;
    use pretty_assertions::assert_eq;
    use std::ops::ControlFlow;

    #[test]
    fn the_budget_allows_as_many_items_as_its_limit_and_then_breaks() {
        let limit = ObservationLimit::try_from(2).unwrap();
        let mut budget = CycleBudget::new(limit);

        let spent: Vec<ControlFlow<ObservationLimit>> = (0..4).map(|_| budget.spend()).collect();

        assert_eq!(
            spent,
            [
                ControlFlow::Continue(()),
                ControlFlow::Continue(()),
                ControlFlow::Break(limit),
                ControlFlow::Break(limit),
            ]
        );
    }

    #[test]
    fn a_check_breaks_once_the_last_item_the_budget_allows_is_written() {
        let limit = EntityLimit::try_from(2).unwrap();
        let mut budget = CycleBudget::new(limit);

        let mut checked = Vec::new();
        for _ in 0..2 {
            checked.push(budget.check());
            assert_eq!(budget.spend(), ControlFlow::Continue(()));
        }
        checked.push(budget.check());

        assert_eq!(checked, [ControlFlow::Continue(()), ControlFlow::Continue(()), ControlFlow::Break(limit)]);
    }
}
