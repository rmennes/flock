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
