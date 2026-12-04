use cassiopeia_ngsi_v2::snapshot::header::SnapshotHeader;
use serde_json::{Map, Value};

/// The record's `broker`: the API root the entities were read from as `url`, its host without the
/// port as `host`, and the tenant the read named as `tenant`, left out when it named none.
///
/// An entity line has no tenant of its own, so every record of a snapshot carries the header's.
pub(super) fn broker_member(header: &SnapshotHeader) -> Value {
    let mut broker = Map::new();
    broker.insert("url".to_owned(), Value::from(header.api_root().to_string()));
    if let Some(host) = header.api_root().host() {
        broker.insert("host".to_owned(), Value::from(host));
    }
    if let Some(tenant) = header.tenant() {
        broker.insert("tenant".to_owned(), Value::from(tenant.as_str()));
    }
    Value::Object(broker)
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::broker_member::broker_member;
    use cassiopeia_ngsi_v2::snapshot::header::SnapshotHeader;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn the_broker_member_names_root_host_and_tenant() {
        let tenanted = SnapshotHeader::from_line(
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example:1026/v2","tenant":"smartcity","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
        )
        .unwrap();
        let untenanted =
            SnapshotHeader::from_line(r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example:1026/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#)
                .unwrap();

        assert_eq!(
            broker_member(&tenanted),
            json!({"url": "https://h.example:1026/v2", "host": "h.example", "tenant": "smartcity"})
        );
        assert_eq!(broker_member(&untenanted), json!({"url": "https://h.example:1026/v2", "host": "h.example"}));
    }
}
