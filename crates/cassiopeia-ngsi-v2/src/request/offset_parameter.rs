/// The `offset` parameter of a request that skips `offset` items of a list, with the `&` that joins
/// it to the parameters before it, or nothing when the request skips none: a broker reads a request
/// without an offset as one that skips none, so the first page of a list is asked for without it.
pub(crate) fn offset_parameter(offset: u64) -> String {
    match offset {
        0 => String::new(),
        offset => format!("&offset={offset}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::request::offset_parameter::offset_parameter;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_offset_of_zero_is_left_out() {
        assert_eq!(offset_parameter(0), "");
    }

    #[test]
    fn any_other_offset_follows_the_parameters_before_it() {
        assert_eq!(offset_parameter(1000), "&offset=1000");
    }
}
