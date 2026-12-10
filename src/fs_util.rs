use std::path::Path;
use std::{fs, io};

use anyhow::Context;

/// `None` when the file does not exist; any other failure is an error naming the file.
pub(crate) fn read_to_string_if_present(path: &Path) -> anyhow::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// `None` when the directory does not exist; any other failure is an error naming it.
pub(crate) fn read_dir_if_present(directory: &Path) -> anyhow::Result<Option<fs::ReadDir>> {
    match fs::read_dir(directory) {
        Ok(entries) => Ok(Some(entries)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("listing {}", directory.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_to_string_if_present_is_none_for_a_missing_file() {
        let directory = tempfile::tempdir().expect("temp dir");

        let text = read_to_string_if_present(&directory.path().join("absent.json"));

        assert!(text.expect("a missing file is not an error").is_none());
    }

    #[test]
    fn read_to_string_if_present_reads_an_existing_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("present.json");
        fs::write(&path, "{}").expect("write");

        let text = read_to_string_if_present(&path).expect("readable");

        assert_eq!(text.as_deref(), Some("{}"));
    }

    #[test]
    fn read_to_string_if_present_names_the_file_when_it_is_a_directory() {
        let directory = tempfile::tempdir().expect("temp dir");

        let error = read_to_string_if_present(directory.path()).expect_err("a directory");

        assert!(format!("{error:#}").contains("reading"));
    }

    #[test]
    fn read_dir_if_present_is_none_for_a_missing_directory() {
        let directory = tempfile::tempdir().expect("temp dir");

        let entries = read_dir_if_present(&directory.path().join("absent"));

        assert!(
            entries
                .expect("a missing directory is not an error")
                .is_none()
        );
    }
}
