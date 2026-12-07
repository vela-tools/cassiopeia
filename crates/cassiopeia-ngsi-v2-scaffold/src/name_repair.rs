use crate::error::ScaffoldError;
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use lazy_regex::{regex_is_match, regex_replace_all};

/// What a name an NGSI-v2 broker served became under the NGSI-LD name grammar: a letter followed by
/// letters, numbers and `_`, optionally after one `prefix:` of the same shape (ETSI GS CIM 009 v1.9.1
/// clause 4.6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepairedName {
    /// The served name is a legal name, kept as it is.
    Kept(NameBuf),
    /// The served name is not, and this is its repair.
    Repaired(NameBuf),
}

impl RepairedName {
    /// The name, kept or repaired.
    #[must_use]
    pub const fn name(&self) -> &NameBuf {
        match self {
            RepairedName::Kept(name) | RepairedName::Repaired(name) => name,
        }
    }
}

/// The NGSI-LD name the served name `served` is written under.
///
/// A legal name is kept. Any other is repaired: the first `:` is kept when what stands before it is a
/// legal prefix, every other character the grammar does not admit becomes `_`, and a name, or the
/// part after the prefix, that does not start with a letter gets `x_` in front, so `temperature-max`
/// becomes `temperature_max`, `2ndFloor` becomes `x_2ndFloor`, `a:b:c` becomes `a:b_c` and `@context`
/// becomes `x__context`.
///
/// # Errors
/// Returns [`ScaffoldError::Name`] when the repair is no legal name, which the repair never gives.
pub fn repaired_name(served: &str) -> Result<RepairedName, ScaffoldError> {
    if let Ok(name) = NameBuf::new(served) {
        return Ok(RepairedName::Kept(name));
    }
    let (prefix, rest) = match served.split_once(':') {
        Some((prefix, rest)) if regex_is_match!(r"^\p{L}[\p{L}\p{N}_]*$", prefix) => (Some(prefix), rest),
        Some(_) | None => (None, served),
    };
    let rest = lettered(&regex_replace_all!(r"[^\p{L}\p{N}_]", rest, "_"));
    let repaired = match prefix {
        Some(prefix) => format!("{prefix}:{rest}"),
        None => rest,
    };
    NameBuf::new(repaired)
        .map(RepairedName::Repaired)
        .map_err(|source| ScaffoldError::Name { served: served.into(), source })
}

/// `text`, with `x_` in front when it does not start with a letter.
fn lettered(text: &str) -> String {
    if regex_is_match!(r"^\p{L}", text) {
        text.to_owned()
    } else {
        format!("x_{text}")
    }
}

#[cfg(test)]
mod tests {
    use crate::name_repair::{RepairedName, repaired_name};
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_legal_name_is_kept() {
        for served in ["NO2", "ns:temp", "größe"] {
            assert!(
                matches!(repaired_name(served).unwrap(), RepairedName::Kept(name) if name.as_str() == served),
                "{served}"
            );
        }
    }

    #[test]
    fn an_illegal_name_is_repaired() {
        for (served, repaired) in [
            ("temperature-max", "temperature_max"),
            ("2ndFloor", "x_2ndFloor"),
            ("a.b", "a_b"),
            ("a:b:c", "a:b_c"),
            ("_x", "x__x"),
            ("@context", "x__context"),
            ("Room-1", "Room_1"),
            ("1a:b", "x_1a_b"),
            ("a:", "a:x_"),
            ("", "x_"),
        ] {
            assert_eq!(
                repaired_name(served).unwrap(),
                RepairedName::Repaired(NameBuf::new(repaired).unwrap()),
                "{served}"
            );
        }
    }
}
