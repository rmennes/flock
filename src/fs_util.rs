use std::path::Path;
use std::{fs, io, process};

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

/// Writes through a temporary file in the same directory so a reader never sees half a file.
pub(crate) fn write_text_atomically(path: &Path, text: &str) -> anyhow::Result<()> {
    let directory = path.parent().context("path has no parent directory")?;
    let file_name = path.file_name().context("path has no file name")?;
    fs::create_dir_all(directory).with_context(|| format!("creating {}", directory.display()))?;
    let mut temporary_name = file_name.to_owned();
    temporary_name.push(format!(".{}.tmp", process::id()));
    let temporary_path = directory.join(temporary_name);
    fs::write(&temporary_path, text)
        .with_context(|| format!("writing {}", temporary_path.display()))?;
    fs::rename(&temporary_path, path).map_err(|rename_error| {
        let replace_error =
            anyhow::Error::new(rename_error).context(format!("replacing {}", path.display()));
        match fs::remove_file(&temporary_path) {
            Ok(()) => replace_error,
            Err(cleanup_error) => replace_error.context(format!(
                "also failed to remove {}: {cleanup_error}",
                temporary_path.display()
            )),
        }
    })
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
