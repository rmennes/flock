use std::path::Path;
use std::{fs, process};

use anyhow::{Context, bail};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::fs_util::read_to_string_if_present;

pub(crate) trait Versioned {
    const FORMAT_VERSION: u32;

    fn version(&self) -> u32;
}

/// `None` when the file does not exist yet. A file that is unreadable, invalid or of another
/// format version is an error, so a damaged file is never overwritten unnoticed.
pub(crate) fn read_versioned_if_present<T: DeserializeOwned + Versioned>(
    path: &Path,
    description: &str,
) -> anyhow::Result<Option<T>> {
    let Some(text) = read_to_string_if_present(path)? else {
        return Ok(None);
    };
    let file: T = serde_json::from_str(&text)
        .with_context(|| format!("invalid {description} {}", path.display()))?;
    if file.version() != T::FORMAT_VERSION {
        bail!(
            "invalid {description} {}: unsupported version {}, expected {}",
            path.display(),
            file.version(),
            T::FORMAT_VERSION
        );
    }
    Ok(Some(file))
}

pub(crate) fn write_atomically(path: &Path, contents: &impl Serialize) -> anyhow::Result<()> {
    let directory = path.parent().context("path has no parent directory")?;
    fs::create_dir_all(directory).context("creating the state directory")?;
    let text = serde_json::to_string(contents)?;
    let temporary_path = path.with_extension(format!("json.{}.tmp", process::id()));
    fs::write(&temporary_path, text)
        .with_context(|| format!("writing {}", temporary_path.display()))?;
    fs::rename(&temporary_path, path).map_err(|rename_error| {
        let replace_error = anyhow::Error::new(rename_error).context("replacing the state file");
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

    #[derive(Serialize, serde::Deserialize)]
    struct Sample {
        version: u32,
    }

    impl Versioned for Sample {
        const FORMAT_VERSION: u32 = 2;

        fn version(&self) -> u32 {
            self.version
        }
    }

    #[test]
    fn write_atomically_creates_missing_directories_and_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("nested").join("state.json");

        write_atomically(&path, &Sample { version: 2 }).expect("writable");

        let loaded: Sample = read_versioned_if_present(&path, "state")
            .expect("readable")
            .expect("present");
        assert_eq!(loaded.version, 2);
        let entries = fs::read_dir(path.parent().expect("parent"))
            .expect("list")
            .count();
        assert_eq!(entries, 1);
    }

    #[test]
    fn write_atomically_to_a_path_without_a_parent_explains_why() {
        let error = write_atomically(Path::new("/"), &Sample { version: 2 })
            .expect_err("root has no parent");

        assert_eq!(error.to_string(), "path has no parent directory");
    }

    #[test]
    fn write_atomically_cleans_up_when_the_target_cannot_be_replaced() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("state.json");
        fs::create_dir(&path).expect("occupy the target with a directory");

        let error = write_atomically(&path, &Sample { version: 2 }).expect_err("cannot replace");

        assert!(format!("{error:#}").starts_with("replacing the state file"));
        let entries = fs::read_dir(directory.path()).expect("list").count();
        assert_eq!(entries, 1);
    }

    #[test]
    fn a_file_of_another_version_is_rejected() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("state.json");
        write_atomically(&path, &Sample { version: 1 }).expect("writable");

        let error = read_versioned_if_present::<Sample>(&path, "state").err();

        let message = error.expect("wrong version").to_string();
        assert!(message.contains("unsupported version 1, expected 2"));
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        let directory = tempfile::tempdir().expect("tempdir");

        let loaded = read_versioned_if_present::<Sample>(&directory.path().join("absent"), "state");

        assert!(loaded.expect("absent is fine").is_none());
    }
}
