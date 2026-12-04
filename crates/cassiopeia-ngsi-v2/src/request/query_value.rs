use cassiopeia_query_value::query_value::QUERY_VALUE;
use percent_encoding::AsciiSet;

/// The bytes an NGSI-v2 query value is percent-encoded in: the base set every query value is encoded
/// in, and `=` and `;`, which a `q` statement compares with and separates statements by. Every other
/// ASCII byte, `$ ( ) , / : ? @ ! * ~ - . _` among them, is kept, and every non-ASCII byte is encoded.
pub const NGSI_V2_QUERY_VALUE: &AsciiSet = &QUERY_VALUE.add(b'=').add(b';');

#[cfg(test)]
mod tests {
    use crate::request::query_value::NGSI_V2_QUERY_VALUE;
    use cassiopeia_query_value::query_value::{QUERY_VALUE, query_value};
    use pretty_assertions::assert_eq;

    #[test]
    fn query_values_are_percent_encoded() {
        let cases = [
            ("a b", "a%20b"),
            ("a+b&c#d", "a%2Bb%26c%23d"),
            ("x==1;y<2", "x%3D%3D1%3By%3C2"),
            ("name=='a b'", "name%3D%3D%27a%20b%27"),
            ("ñ", "%C3%B1"),
            ("a,b:c", "a,b:c"),
            ("dateCreated>=2026-11-02T08:00:01.000Z", "dateCreated%3E%3D2026-11-02T08:00:01.000Z"),
        ];

        for (text, encoded) in cases {
            assert_eq!(query_value(text, NGSI_V2_QUERY_VALUE).to_string(), encoded, "{text}");
        }
    }

    #[test]
    fn the_query_set_is_the_sensorthings_set_plus_equals_and_semicolon() {
        for byte in 0_u8..128 {
            let text = char::from(byte).to_string();
            let ngsi_v2 = query_value(&text, NGSI_V2_QUERY_VALUE).to_string();
            let sensorthings = query_value(&text, QUERY_VALUE).to_string();

            if byte == b'=' || byte == b';' {
                assert_eq!(sensorthings, text, "{byte}");
                assert_eq!(ngsi_v2, format!("%{byte:02X}"), "{byte}");
            } else {
                assert_eq!(ngsi_v2, sensorthings, "{byte}");
            }
        }
    }

    #[test]
    fn the_punctuation_a_query_keeps_is_kept() {
        assert_eq!(query_value("$(),/:?@!*~-._", NGSI_V2_QUERY_VALUE).to_string(), "$(),/:?@!*~-._");
    }
}
