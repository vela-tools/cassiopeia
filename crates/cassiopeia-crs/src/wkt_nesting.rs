use crate::error::CrsError;

/// The deepest the brackets of a WKT definition may nest.
///
/// `proj4wkt` parses every bracket by recursion and takes several kilobytes of stack for each level,
/// so a definition nesting a few hundred brackets deep overflows the stack of the thread reading it.
/// The deepest definitions in use, such as a `BOUNDCRS` around a `COMPOUNDCRS`, nest about ten deep.
pub const MAX_WKT_DEPTH: usize = 32;

/// Refuses a WKT definition whose brackets nest deeper than [`MAX_WKT_DEPTH`].
///
/// Brackets inside quoted text are not counted. A double quote inside quoted text is written twice,
/// which leaves the quoted text and enters it again with nothing in between, so it needs no handling
/// of its own.
///
/// # Errors
///
/// Returns [`CrsError::WktNestedTooDeep`] when the brackets of `wkt` nest deeper than
/// [`MAX_WKT_DEPTH`].
pub fn check_nesting(wkt: &str) -> Result<(), CrsError> {
    let mut depth = 0_usize;
    let mut quoted = false;
    let too_deep = wkt.bytes().any(|byte| {
        match byte {
            b'"' => quoted = !quoted,
            b'[' if !quoted => depth += 1,
            b']' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth > MAX_WKT_DEPTH
    });
    if too_deep {
        Err(CrsError::WktNestedTooDeep { limit: MAX_WKT_DEPTH })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        error::CrsError,
        wkt_nesting::{MAX_WKT_DEPTH, check_nesting},
    };

    fn nested(depth: usize) -> String {
        format!("{}1{}", "A[".repeat(depth), "]".repeat(depth))
    }

    #[test]
    fn a_definition_nested_to_the_limit_passes() {
        assert!(check_nesting(&nested(MAX_WKT_DEPTH)).is_ok());
    }

    #[test]
    fn a_definition_nested_one_level_past_the_limit_is_refused() {
        assert!(matches!(
            check_nesting(&nested(MAX_WKT_DEPTH + 1)),
            Err(CrsError::WktNestedTooDeep { limit: MAX_WKT_DEPTH })
        ));
    }

    #[test]
    fn an_unclosed_definition_nested_past_the_limit_is_refused() {
        assert!(matches!(check_nesting(&"A[".repeat(100_000)), Err(CrsError::WktNestedTooDeep { .. })));
    }

    #[test]
    fn closed_brackets_do_not_count_towards_the_depth_of_the_next() {
        let siblings = format!("A[{}]", "B[1],".repeat(100));

        assert!(check_nesting(&siblings).is_ok());
    }

    #[test]
    fn brackets_inside_quoted_text_are_not_counted() {
        let wkt = format!(r#"A["{}",1]"#, "[".repeat(100));

        assert!(check_nesting(&wkt).is_ok());
    }

    #[test]
    fn brackets_after_a_doubled_quote_inside_quoted_text_are_not_counted() {
        let wkt = format!(r#"A["a""{}",1]"#, "[".repeat(100));

        assert!(check_nesting(&wkt).is_ok());
    }

    #[test]
    fn brackets_after_quoted_text_are_counted() {
        let wkt = format!(r#"A["]]]",{}"#, "B[".repeat(MAX_WKT_DEPTH));

        assert!(matches!(check_nesting(&wkt), Err(CrsError::WktNestedTooDeep { .. })));
    }
}
