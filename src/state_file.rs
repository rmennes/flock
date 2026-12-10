use std::path::Path;
use std::{fs, process};

use anyhow::Context;
use serde::Serialize;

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
