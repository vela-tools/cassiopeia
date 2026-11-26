use cassiopeia_diagnostic::cause::{Cause, causes_of};
use std::{error::Error, iter::once};

/// `error` and every cause in its `source()` chain, joined with `: `, as the wizard shows a refusal
/// in place.
#[must_use]
pub fn error_chain(error: &dyn Error) -> String {
    let causes = causes_of(error);
    once(error.to_string())
        .chain(causes.iter().map(Cause::as_str).map(str::to_owned))
        .collect::<Vec<String>>()
        .join(": ")
}

#[cfg(test)]
mod tests {
    use crate::error_chain::error_chain;
    use cassiopeia_mapping_v5::entity_id::read_entity_id;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_refusal_is_joined_with_every_cause_it_chains() {
        let refusal = read_entity_id("not a uri").unwrap_err();

        assert_eq!(
            error_chain(&refusal),
            "can never render a URI: The literal URI template `not a uri` is no URI: `not a uri` is not an absolute URI"
        );
    }
}
