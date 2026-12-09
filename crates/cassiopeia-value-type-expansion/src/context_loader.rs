use crate::context_load_error::ContextLoadError;
use cassiopeia_common::user_agent::UserAgent;
use dashmap::DashMap;
use iri_rs::{Iri, IriBuf};
use jsonld::{LoadError, Loader, RemoteDocument};
use reqwest::{
    blocking::Client,
    header::{ACCEPT, HeaderValue},
};
use serde_json::Value as JsonValue;
use std::{future::ready, time::Duration};

/// How long one remote `@context` may take to load, from connecting to the end of its body.
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

/// The media types a `@context` is asked for in, JSON-LD first (JSON-LD 1.1 clause 9.1).
const ACCEPTED: HeaderValue = HeaderValue::from_static("application/ld+json, application/json;q=0.9, */*;q=0.1");

/// Loads the `@context` documents an expansion needs: the bundled ones from memory, and every other one
/// over HTTP, once per run.
///
/// A fetched document is read as JSON whatever media type it is served as. JSON-LD 1.1 expects
/// `application/ld+json` or another JSON type, but Smart Data Models publishes every data model's
/// `@context` from `raw.githubusercontent.com`, which serves it as `text/plain`, and those are the
/// contexts a run attaches by default.
pub struct ContextLoader {
    /// Every document loaded so far, keyed by the IRI it was asked for under, the bundled documents
    /// among them from the start, so a `@context` several mappings share is fetched once.
    ///
    /// A `@context` IRI compares as a string, as every IRI does in JSON-LD and RDF (RDF 1.1 Concepts
    /// clause 3.2), so two spellings of one IRI are two cache entries, as they are two documents to a
    /// JSON-LD processor.
    documents: DashMap<IriBuf, RemoteDocument>,
    /// The HTTP client every remote `@context` is fetched through.
    client: Client,
}

impl ContextLoader {
    /// Builds a loader serving each `bundled` document under the URL beside it, fetching every other
    /// `@context` under `user_agent`.
    ///
    /// # Errors
    /// Returns [`ContextLoadError::Client`] when the HTTP client cannot be built.
    pub fn new(user_agent: &UserAgent, bundled: impl IntoIterator<Item = (Iri<&'static str>, RemoteDocument)>) -> Result<ContextLoader, ContextLoadError> {
        let client = Client::builder()
            .user_agent(user_agent.as_str())
            .timeout(LOAD_TIMEOUT)
            .build()
            .map_err(ContextLoadError::Client)?;
        let documents = bundled.into_iter().map(|(url, document)| (IriBuf::from(url), document)).collect();

        Ok(ContextLoader { documents, client })
    }

    /// The document at `url`: the one loaded before, or else one fetched now and kept for later.
    fn cached_or_fetched(&self, url: Iri<&str>) -> Result<RemoteDocument, ContextLoadError> {
        if let Some(document) = self.documents.get(url.as_str()) {
            // The expansion takes the document by value, and the cache keeps its own copy for the
            // next mapping that names the same `@context`.
            return Ok(document.clone());
        }

        let document = self.fetch(url)?;
        // As above: the cache keeps a copy of what the expansion takes.
        self.documents.insert(IriBuf::from(url), document.clone());

        Ok(document)
    }

    /// Fetches one remote `@context` document.
    fn fetch(&self, url: Iri<&str>) -> Result<RemoteDocument, ContextLoadError> {
        let response = self
            .client
            .get(url.as_str())
            .header(ACCEPT, ACCEPTED)
            .send()
            .map_err(ContextLoadError::Request)?;
        let status = response.status();
        if !status.is_success() {
            return Err(ContextLoadError::Status { status });
        }
        // A document's URL is the one it was finally read from, after any redirect, and the relative
        // references inside it resolve against that URL (JSON-LD 1.1 API, RemoteDocument
        // `documentUrl`, and clause 4.1.2 step 5.2.6), not against the URL that named it.
        let document_url = IriBuf::new(response.url().as_str().to_owned()).map_err(|_| ContextLoadError::FinalUrl {
            // The response is consumed by reading its body below, so the error keeps its own copy.
            url: Box::new(response.url().clone()),
        })?;
        let document: JsonValue = response.json().map_err(ContextLoadError::Body)?;

        Ok(RemoteDocument::from_serde_json(Some(document_url), None, document))
    }
}

impl Loader for ContextLoader {
    type Error = ContextLoadError;

    // The fetch blocks rather than awaits, so the document is ready by the time the future is
    // returned: an expansion is driven to completion on the calling thread, which has nothing else to
    // run while it waits.
    fn load(&self, url: Iri<&str>) -> impl Future<Output = Result<RemoteDocument, LoadError<ContextLoadError>>> + Send {
        ready(self.cached_or_fetched(url).map_err(|source| LoadError::new(url.into(), source)))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        context_load_error::ContextLoadError,
        context_loader::ContextLoader,
        core_context::{CORE_CONTEXT, DATA_INTEGRITY_CONTEXT, core_context_documents},
    };
    use cassiopeia_common::user_agent::UserAgent;
    use futures_executor::block_on;
    use iri_rs::IriBuf;
    use jsonld::Loader;
    use pretty_assertions::assert_eq;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    fn loader() -> ContextLoader {
        ContextLoader::new(&UserAgent::from("test".to_owned()), core_context_documents().unwrap()).unwrap()
    }

    /// Serves one response, then stops listening, and returns the URL it is served at.
    fn serve_once(status_line: &'static str, content_type: &'static str, body: &'static str) -> IriBuf {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request).unwrap();
            let response = format!(
                "{status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        IriBuf::new(format!("http://{address}/context.jsonld")).unwrap()
    }

    /// Redirects the first request to `path` on the same server and answers the second with `body`,
    /// then stops listening. Returns the URL first asked for and the URL the redirect leads to.
    fn serve_redirected(path: &'static str, body: &'static str) -> (IriBuf, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let moved = format!("http://{address}{path}");
        // The server thread takes its own copy; the caller keeps `moved` to compare against.
        let location = moved.clone();
        thread::spawn(move || {
            let responses = [
                format!("HTTP/1.1 301 Moved Permanently\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/ld+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ),
            ];
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0_u8; 4096];
                let _ = stream.read(&mut request).unwrap();
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        (IriBuf::new(format!("http://{address}/context.jsonld")).unwrap(), moved)
    }

    #[test]
    fn the_bundled_contexts_are_served_without_a_request() {
        let loader = loader();

        for url in [CORE_CONTEXT, DATA_INTEGRITY_CONTEXT] {
            // Held from the start, so the load below is answered from memory and never reaches the
            // network.
            assert!(loader.documents.contains_key(url.as_str()));
            let document = block_on(loader.load(url)).unwrap();
            assert_eq!(document.url().map(IriBuf::as_str), Some(url.as_str()));
        }
    }

    #[test]
    fn a_context_served_as_plain_text_is_read_as_json_as_smart_data_models_serves_it() {
        let url = serve_once(
            "HTTP/1.1 200 OK",
            "text/plain; charset=utf-8",
            r#"{"@context": {"PostalAddress": "http://example.org/PostalAddress"}}"#,
        );

        let document = block_on(loader().load(url.as_ref())).unwrap().into_serde_json();

        assert_eq!(document.document()["@context"]["PostalAddress"], "http://example.org/PostalAddress");
    }

    #[test]
    fn a_redirected_context_carries_the_url_it_was_read_from_as_its_base() {
        let (url, moved) = serve_redirected("/moved/context.jsonld", r#"{"@context": {}}"#);

        let document = block_on(loader().load(url.as_ref())).unwrap();

        assert_eq!(document.url().map(IriBuf::as_str), Some(moved.as_str()));
    }

    #[test]
    fn a_redirect_to_a_url_that_is_no_iri_fails_naming_that_url() {
        let (url, moved) = serve_redirected("/a|b/context.jsonld", r#"{"@context": {}}"#);

        let error = block_on(loader().load(url.as_ref())).unwrap_err();

        assert!(matches!(&error.source, ContextLoadError::FinalUrl { url } if url.as_str() == moved));
    }

    #[test]
    fn a_context_loaded_once_is_served_again_without_a_second_request() {
        let url = serve_once("HTTP/1.1 200 OK", "application/ld+json", r#"{"@context": {}}"#);
        let loader = loader();

        assert!(block_on(loader.load(url.as_ref())).is_ok());
        // The server answered its one request and stopped listening, so this load reads the cache.
        assert!(block_on(loader.load(url.as_ref())).is_ok());
    }

    #[test]
    fn a_context_the_server_does_not_have_fails_naming_the_status_and_the_url() {
        let url = serve_once("HTTP/1.1 404 Not Found", "text/plain", "missing");

        let error = block_on(loader().load(url.as_ref())).unwrap_err();

        assert_eq!(error.target, url);
        assert!(matches!(error.source, ContextLoadError::Status { status } if status.as_u16() == 404));
    }

    #[test]
    fn a_context_that_is_not_json_fails_as_an_unreadable_body() {
        let url = serve_once("HTTP/1.1 200 OK", "application/ld+json", "not json");

        let error = block_on(loader().load(url.as_ref())).unwrap_err();

        assert!(matches!(error.source, ContextLoadError::Body(_)));
    }
}
