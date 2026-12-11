use crate::{
    reference_path::ReferencePath,
    schema_file::{SchemaFileError, load_schema},
};
use jsonschema::{Retrieve, Uri};
use serde_json::{Value, json};
use std::{
    error::Error as StdError,
    path::{Path, PathBuf},
    sync::Arc,
};
use thiserror::Error;

/// Failures raised while resolving a local `$ref` to an on-disk schema file.
///
/// These are typed internally; the [`Retrieve`] trait fixes a boxed `dyn Error` return, so they are
/// boxed once at that single boundary rather than threaded through the crate untyped.
#[derive(Debug, Error)]
pub enum RetrieverError {
    /// No file backed the referenced local schema.
    #[error("Local schema file missing: {}", path.display())]
    SchemaFileMissing {
        /// The path that was looked up and not found.
        path: PathBuf,
    },

    /// A local reference named a path that would leave every schema folder.
    #[error("Schema reference '{reference}' names no file inside the schema folders")]
    OutsideSchemaFolders {
        /// The refused reference.
        reference: Uri<String>,
    },

    /// The referenced schema file could not be loaded.
    #[error(transparent)]
    SchemaFile(#[from] SchemaFileError),
}

/// Resolves `$ref` URIs to local schema files during JSON Schema compilation.
///
/// References under `http://localhost/...` are resolved from local schema files. A reference to a
/// published host (`smart-data-models.github.io`, `raw.githubusercontent.com`, and the like) is also
/// resolved locally when the offline store holds the document its path names: downloaded Smart Data
/// Model schemas cross-reference one another by their absolute published URL, and the download-time
/// rewrite that would localise those URLs misses one whose casing differs from its rewrite entry. Any
/// other URI is answered with an empty schema `{}` to keep validation local and avoid network
/// requests; the referenced constraints are therefore not checked.
///
/// References resolve against an ordered list of root directories: each root is tried in turn, so a
/// custom schema's own directory can be searched first and the shared schemas folder used as a
/// fallback for common definitions.
///
/// A schema's content decides which path a reference names, so a reference only ever resolves to a
/// regular file inside a root: a path that would leave the roots is refused (see [`ReferencePath`]),
/// and the file is read under the size limit [`load_schema`] applies. A symbolic link inside a root is
/// followed, because the roots and what they hold are the operator's choice, not the schema's.
#[derive(Clone, Debug)]
pub struct FileRetriever {
    /// The directories local references are resolved against, tried in order.
    roots: Vec<Arc<Path>>,
}

impl FileRetriever {
    /// Builds a retriever that resolves references against the given directories, in order.
    #[must_use]
    pub const fn rooted(roots: Vec<Arc<Path>>) -> FileRetriever {
        FileRetriever { roots }
    }

    /// Resolves the on-disk file a local reference points at.
    ///
    /// Each root is tried in order. When a schema with a qualified `$id` references a shared schema by
    /// a bare filename, the JSON Schema library resolves it relative to the `$id`, producing a nested
    /// path. Shared schemas live at the root of a folder, so within each root a nested path that does
    /// not name a file falls back to the bare filename before the next root is tried.
    fn resolve_path(&self, reference: ReferencePath<'_>) -> Option<PathBuf> {
        self.roots.iter().find_map(|root| {
            let direct = root.join(reference.path());
            if direct.is_file() {
                return Some(direct);
            }

            let fallback = root.join(reference.file_name());
            fallback.is_file().then_some(fallback)
        })
    }

    /// The schema `uri` names.
    ///
    /// This carries the crate's typed [`RetrieverError`]; [`Retrieve::retrieve`] boxes it once.
    fn retrieve_schema(&self, uri: &Uri<String>) -> Result<Value, RetrieverError> {
        let is_localhost = uri.authority().map(|authority| authority.as_str()) == Some("localhost");

        // A published-host reference whose path would leave the roots can name no stored document,
        // so it is an unknown external reference like any other.
        let Some(reference) = ReferencePath::of(uri) else {
            return if is_localhost {
                // The error outlives the borrowed URI the retrieval was handed.
                Err(RetrieverError::OutsideSchemaFolders { reference: uri.clone() })
            } else {
                Ok(json!({}))
            };
        };

        // A localhost reference is always a local schema and must resolve; a published-host reference
        // is resolved locally only when the store actually holds the document its path names, so an
        // unknown external reference still falls back to a permissive empty schema.
        match self.resolve_path(reference) {
            Some(path) => Ok(load_schema(&path)?),
            None if is_localhost => Err(RetrieverError::SchemaFileMissing {
                path: self
                    .roots
                    .first()
                    .map_or_else(|| reference.path().to_path_buf(), |root| root.join(reference.path())),
            }),
            None => Ok(json!({})),
        }
    }
}

impl Retrieve for FileRetriever {
    // The error type is fixed by the `Retrieve` trait, so this one boundary boxes the crate's typed
    // `RetrieverError` rather than carrying it untyped through the rest of the stage.
    fn retrieve(&self, uri: &Uri<String>) -> Result<Value, Box<dyn StdError + Send + Sync>> {
        self.retrieve_schema(uri).map_err(|error| Box::new(error) as Box<dyn StdError + Send + Sync>)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        retriever::{FileRetriever, RetrieverError},
        schema_file::SchemaFileError,
    };
    use jsonschema::{Retrieve, Uri};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::{fs, sync::Arc};
    use tempfile::TempDir;

    fn uri(value: &str) -> Uri<String> {
        Uri::parse(value.to_string()).unwrap()
    }

    #[test]
    fn a_reference_resolves_against_the_nested_path_first() {
        let directory = TempDir::new().unwrap();
        fs::create_dir_all(directory.path().join("nested")).unwrap();
        fs::write(directory.path().join("nested/schema.json"), r#"{"title": "nested"}"#).unwrap();
        fs::write(directory.path().join("schema.json"), r#"{"title": "root"}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        let schema = retriever.retrieve_schema(&uri("http://localhost/nested/schema.json")).unwrap();

        assert_eq!(schema["title"], Value::String("nested".to_string()));
    }

    #[test]
    fn a_nested_reference_that_is_missing_falls_back_to_the_bare_filename() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("schema.json"), r#"{"title": "root"}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        let schema = retriever.retrieve_schema(&uri("http://localhost/some/where/schema.json")).unwrap();

        assert_eq!(schema["title"], Value::String("root".to_string()));
    }

    #[test]
    fn a_reference_tries_roots_in_order() {
        // A shared definition lives only in the second root; the schema's own first root does not
        // hold it, so resolution must fall through to the second root rather than stop at the first.
        let first = TempDir::new().unwrap();
        let second = TempDir::new().unwrap();
        fs::write(second.path().join("defs.json"), r#"{"title": "shared"}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(first.path()), Arc::from(second.path())]);

        let schema = retriever.retrieve_schema(&uri("http://localhost/defs.json")).unwrap();

        assert_eq!(schema["title"], Value::String("shared".to_string()));
    }

    #[test]
    fn an_earlier_root_wins_over_a_later_one() {
        // Both roots hold the reference; the first root in the list is the one that answers.
        let first = TempDir::new().unwrap();
        let second = TempDir::new().unwrap();
        fs::write(first.path().join("defs.json"), r#"{"title": "first"}"#).unwrap();
        fs::write(second.path().join("defs.json"), r#"{"title": "second"}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(first.path()), Arc::from(second.path())]);

        let schema = retriever.retrieve_schema(&uri("http://localhost/defs.json")).unwrap();

        assert_eq!(schema["title"], Value::String("first".to_string()));
    }

    #[test]
    fn a_published_host_reference_resolves_locally_when_the_store_holds_it() {
        let directory = TempDir::new().unwrap();
        fs::create_dir_all(directory.path().join("dataModel.Weather")).unwrap();
        fs::write(directory.path().join("dataModel.Weather/weather-schema.json"), r#"{"title": "weather"}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        let schema = retriever
            .retrieve(&uri("https://smart-data-models.github.io/dataModel.Weather/weather-schema.json"))
            .unwrap();

        assert_eq!(schema["title"], Value::String("weather".to_string()));
    }

    #[test]
    fn an_unknown_external_reference_falls_back_to_an_empty_schema() {
        let directory = TempDir::new().unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        assert_eq!(retriever.retrieve(&uri("https://example.org/whatever.json")).unwrap(), json!({}));
    }

    #[test]
    fn a_missing_reference_is_reported_as_missing() {
        let directory = TempDir::new().unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        let error = retriever.retrieve_schema(&uri("http://localhost/absent.json")).unwrap_err();

        assert!(matches!(error, RetrieverError::SchemaFileMissing { .. }));
    }

    #[test]
    fn a_null_local_schema_is_reported_as_null() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("null.json"), "null").unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        let error = retriever.retrieve_schema(&uri("http://localhost/null.json")).unwrap_err();

        assert!(matches!(error, RetrieverError::SchemaFile(SchemaFileError::Null { .. })));
    }

    #[test]
    fn a_localhost_reference_whose_path_leaves_the_roots_is_refused() {
        let directory = TempDir::new().unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(directory.path())]);

        let error = retriever.retrieve_schema(&uri("http://localhost//etc/example.json")).unwrap_err();

        assert!(matches!(error, RetrieverError::OutsideSchemaFolders { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn a_localhost_reference_to_a_file_outside_the_roots_does_not_read_it() {
        let root = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let secret = outside.path().join("secret.json");
        fs::write(&secret, r#"{"enum": ["LEAKED"]}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(root.path())]);

        let error = retriever.retrieve_schema(&uri(&format!("http://localhost/{}", secret.display()))).unwrap_err();

        assert!(matches!(error, RetrieverError::OutsideSchemaFolders { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn a_published_host_reference_to_a_file_outside_the_roots_does_not_read_it() {
        let root = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let secret = outside.path().join("secret.json");
        fs::write(&secret, r#"{"enum": ["LEAKED"]}"#).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(root.path())]);

        let schema = retriever
            .retrieve_schema(&uri(&format!("https://smart-data-models.github.io/{}", secret.display())))
            .unwrap();

        assert_eq!(schema, json!({}));
    }

    #[cfg(unix)]
    #[test]
    fn a_reference_to_a_link_to_a_device_does_not_read_the_device() {
        let root = TempDir::new().unwrap();
        symlink("/dev/zero", root.path().join("zero.json")).unwrap();
        let retriever = FileRetriever::rooted(vec![Arc::from(root.path())]);

        let error = retriever.retrieve_schema(&uri("http://localhost/zero.json")).unwrap_err();

        assert!(matches!(error, RetrieverError::SchemaFileMissing { .. }));
    }
}
