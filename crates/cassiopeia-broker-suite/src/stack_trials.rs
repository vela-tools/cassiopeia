//! The trials of one stack, and how many of them run at once.

use crate::broker_traits::{BrokerTraits, TraitName};
use libtest_mimic::{Arguments, Conclusion, Trial, run};

/// The trials of one stack, and how many of them run at once.
pub struct StackTrials {
    /// One trial per scenario that applies to the stack, or one that says why there are none.
    trials: Vec<Trial>,
    /// How many of them run at once.
    threads: TrialThreads,
}

impl StackTrials {
    /// `trials`, run with `threads`.
    pub(crate) const fn new(trials: Vec<Trial>, threads: TrialThreads) -> StackTrials {
        StackTrials { trials, threads }
    }

    /// Runs the trials as `arguments` ask, one at a time where the stack's broker allows no more.
    pub fn run(self, mut arguments: Arguments) -> Conclusion {
        self.threads.apply(&mut arguments);
        run(&arguments, self.trials)
    }
}

/// How many of a stack's trials run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrialThreads {
    /// As many as the test's arguments ask for.
    AsAsked,
    /// One at a time, whatever the arguments ask for, since the broker can serve one request's dates
    /// to another it answers at the same moment, and the trials of a stack share its broker.
    One,
}

impl TrialThreads {
    /// How many trials run at once against a broker with `traits`.
    pub(crate) fn of(traits: &BrokerTraits) -> TrialThreads {
        if traits.holds(TraitName::RacyDates) {
            TrialThreads::One
        } else {
            TrialThreads::AsAsked
        }
    }

    /// Sets the thread count of `arguments` as these threads say, and says why when it changes it.
    fn apply(self, arguments: &mut Arguments) {
        match self {
            TrialThreads::One if arguments.test_threads != Some(1) => {
                eprintln!(
                    "The trials run one at a time, whatever `--test-threads` says: this stack's Orion is older than 2.5.0 and can serve one request's dates to another it answers at the same moment (trait `{}`).",
                    TraitName::RacyDates
                );
                arguments.test_threads = Some(1);
            }
            TrialThreads::One | TrialThreads::AsAsked => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{broker_traits::BrokerTraits, stack::MongoDbVersion, stack_trials::TrialThreads};
    use libtest_mimic::Arguments;
    use pretty_assertions::assert_eq;
    use semver::Version;
    use std::str::FromStr;

    fn threads(release: &str, mongodb: &str) -> TrialThreads {
        TrialThreads::of(&BrokerTraits::of(&Version::parse(release).unwrap(), MongoDbVersion::from_str(mongodb).unwrap()))
    }

    fn asking(test_threads: Option<usize>) -> Arguments {
        Arguments {
            test_threads,
            ..Arguments::default()
        }
    }

    #[test]
    fn the_trials_of_an_orion_before_2_5_0_run_one_at_a_time() {
        assert_eq!(threads("2.4.0", "3.6"), TrialThreads::One);
        assert_eq!(threads("2.5.0", "3.6"), TrialThreads::AsAsked);
    }

    #[test]
    fn one_thread_overrides_whatever_the_arguments_ask_for() {
        let mut eight = asking(Some(8));
        let mut unset = asking(None);

        TrialThreads::One.apply(&mut eight);
        TrialThreads::One.apply(&mut unset);

        assert_eq!(eight.test_threads, Some(1));
        assert_eq!(unset.test_threads, Some(1));
    }

    #[test]
    fn as_asked_keeps_the_thread_count_the_arguments_ask_for() {
        let mut eight = asking(Some(8));

        TrialThreads::AsAsked.apply(&mut eight);

        assert_eq!(eight.test_threads, Some(8));
    }
}
