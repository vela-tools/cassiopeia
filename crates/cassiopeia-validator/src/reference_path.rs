use jsonschema::Uri;
use std::{
    ffi::OsStr,
    path::{Component, Path},
};

/// The file a `$ref` URI names, as a path below a schema folder.
///
/// Built only from a URI path whose every component is a plain file or folder name, so joining it
/// onto a schema folder always names something inside that folder. A path that would leave the
/// folder is refused: one that is still absolute once its leading `/` is dropped (`//etc/passwd`),
/// one holding a `.` or `..` segment, and, on Windows, one that starts with a drive or UNC prefix.
/// Percent-encoding is not decoded, so `%2e%2e` is a plain name rather than a parent folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReferencePath<'a> {
    /// The path below the schema folder.
    path: &'a Path,
    /// Its last component.
    file_name: &'a OsStr,
}

impl<'a> ReferencePath<'a> {
    /// The path `uri` names below a schema folder, or `None` when it names no file or would name one
    /// outside the folder.
    ///
    /// The `/` that begins every URI path with an authority is dropped first, so
    /// `http://localhost/dataModel.Weather/WeatherObserved.json` names
    /// `dataModel.Weather/WeatherObserved.json`.
    #[must_use]
    pub fn of(uri: &'a Uri<String>) -> Option<ReferencePath<'a>> {
        let path = uri.path().as_str();
        let path = Path::new(path.strip_prefix('/').unwrap_or(path));
        let file_name = path.file_name()?;
        let contained = path.components().all(|component| match component {
            Component::Normal(_) => true,
            Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir => false,
        });

        contained.then_some(ReferencePath { path, file_name })
    }

    /// The path below the schema folder.
    #[must_use]
    pub const fn path(self) -> &'a Path {
        self.path
    }

    /// The last component of the path: the file name alone.
    #[must_use]
    pub const fn file_name(self) -> &'a OsStr {
        self.file_name
    }
}

#[cfg(test)]
mod tests {
    use crate::reference_path::ReferencePath;
    use jsonschema::Uri;
    use pretty_assertions::assert_eq;
    use std::{ffi::OsStr, path::Path};

    fn uri(value: &str) -> Uri<String> {
        Uri::parse(value.to_string()).unwrap()
    }

    #[test]
    fn a_localhost_reference_names_its_path_below_the_folder() {
        let uri = uri("http://localhost/dataModel.Weather/weather-schema.json");

        let reference = ReferencePath::of(&uri).unwrap();

        assert_eq!(reference.path(), Path::new("dataModel.Weather/weather-schema.json"));
        assert_eq!(reference.file_name(), OsStr::new("weather-schema.json"));
    }

    #[test]
    fn a_published_host_reference_names_its_path_below_the_folder() {
        let uri = uri("https://smart-data-models.github.io/dataModel.Weather/weather-schema.json");

        assert_eq!(ReferencePath::of(&uri).unwrap().path(), Path::new("dataModel.Weather/weather-schema.json"));
    }

    #[test]
    fn an_empty_segment_inside_the_path_stays_below_the_folder() {
        let uri = uri("http://localhost/nested//schema.json");

        assert_eq!(ReferencePath::of(&uri).unwrap().path(), Path::new("nested//schema.json"));
    }

    #[test]
    fn a_path_that_begins_with_two_slashes_is_refused() {
        assert_eq!(ReferencePath::of(&uri("http://localhost//etc/example.json")), None);
    }

    #[test]
    fn a_file_uri_whose_path_begins_with_two_slashes_is_refused() {
        assert_eq!(ReferencePath::of(&uri("file:////etc/example.json")), None);
    }

    #[test]
    fn a_published_host_path_that_begins_with_two_slashes_is_refused() {
        assert_eq!(ReferencePath::of(&uri("https://smart-data-models.github.io//dev/zero")), None);
    }

    #[test]
    fn a_parent_segment_is_refused() {
        assert_eq!(ReferencePath::of(&uri("http://localhost/nested/../../etc/example.json")), None);
    }

    #[test]
    fn a_current_segment_is_refused() {
        assert_eq!(ReferencePath::of(&uri("http://localhost/./schema.json")), None);
    }

    #[test]
    fn a_reference_naming_no_file_is_refused() {
        assert_eq!(ReferencePath::of(&uri("http://localhost/")), None);
    }

    #[test]
    fn a_percent_encoded_parent_segment_stays_a_plain_name() {
        let uri = uri("http://localhost/%2e%2e/schema.json");

        assert_eq!(ReferencePath::of(&uri).unwrap().path(), Path::new("%2e%2e/schema.json"));
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_prefix_is_refused() {
        assert_eq!(ReferencePath::of(&uri("http://localhost/C:/Windows/example.json")), None);
    }
}
