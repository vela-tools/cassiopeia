//! What the command tests that read an NGSI-v2 broker share: the fixtures a local server answers
//! with, and the requests a broker is asked.

use cassiopeia_ngsi_v2::snapshot::reader::SnapshotReader;
use mockito::ServerGuard;
use serde_json::Value;
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};

/// The folder of the NGSI-v2 fixtures the pipeline's end-to-end tests read.
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/crates/cassiopeia-pipeline/tests/fixtures/ngsi-v2");

/// The path and query of the first request of a listing of the types with the default page size.
pub(crate) const TYPES_FIRST_PAGE: &str = "/v2/types?limit=1000";

/// The path of the NGSI-v2 fixture `name`.
pub(crate) fn fixture(name: &str) -> PathBuf {
    Path::new(FIXTURES).join(name)
}

/// The API root of the broker `server` serves.
pub(crate) fn api_root(server: &ServerGuard) -> String {
    format!("{}/v2", server.url())
}

/// The five entities of `madrid-air-current.jsonl`, each as the broker serves it, in the order
/// created.
pub(crate) fn madrid_air() -> Vec<Value> {
    let (_, lines) = SnapshotReader::open(BufReader::new(File::open(fixture("madrid-air-current.jsonl")).unwrap())).unwrap();
    lines.map(|line| Value::Object(line.unwrap().1.into_entity())).collect()
}

/// The path and query of the first request of a current read of up to `limit` entities whose
/// selection leads the query with `leading`, such as `type=Device&`, or nothing to read every type.
pub(crate) fn entities_request(leading: &str, limit: u16) -> String {
    format!(
        "/v2/entities?{leading}attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*&orderBy=dateCreated,id,type&limit={limit}&options=skipForwarding"
    )
}
