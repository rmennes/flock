//! The checked-out branch of a directory, read from git's files because OpenCode does not
//! report it and running git on every refresh is too slow.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;

/// What Claude Code records for a detached head, so both agents read alike.
const DETACHED_HEAD: &str = "HEAD";

/// `None` when `directory` is not inside a git repository.
pub(super) fn branch_of(directory: &Path) -> anyhow::Result<Option<String>> {
    if !directory.is_absolute() {
        return Ok(None);
    }
    let Some(dot_git) = directory
        .ancestors()
        .map(|ancestor| ancestor.join(".git"))
        .find(|dot_git| dot_git.exists())
    else {
        return Ok(None);
    };
    let head_path = git_directory(dot_git)?.join("HEAD");
    let head = fs::read_to_string(&head_path)
        .with_context(|| format!("reading {}", head_path.display()))?;
    let branch = head.trim().strip_prefix("ref: refs/heads/");
    Ok(Some(branch.unwrap_or(DETACHED_HEAD).to_owned()))
}

/// In a linked worktree or submodule `.git` is a file naming the real git directory.
fn git_directory(dot_git: PathBuf) -> anyhow::Result<PathBuf> {
    if !dot_git.is_file() {
        return Ok(dot_git);
    }
    let pointer =
        fs::read_to_string(&dot_git).with_context(|| format!("reading {}", dot_git.display()))?;
    let target = pointer
        .strip_prefix("gitdir:")
        .with_context(|| format!("{} names no git directory", dot_git.display()))?;
    let top_level = dot_git.parent().unwrap_or(&dot_git);
    Ok(top_level.join(target.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().expect("has a parent")).expect("directories");
        fs::write(path, content).expect("file");
    }

    #[test]
    fn a_subdirectory_is_on_the_branch_of_its_repository() {
        let repository = tempfile::tempdir().expect("temp dir");
        write(
            &repository.path().join(".git/HEAD"),
            "ref: refs/heads/feat/login\n",
        );
        let subdirectory = repository.path().join("src");
        fs::create_dir(&subdirectory).expect("subdirectory");

        let branch = branch_of(&subdirectory).expect("readable");

        assert_eq!(branch.as_deref(), Some("feat/login"));
    }

    #[test]
    fn a_linked_worktree_has_its_own_branch() {
        let parent = tempfile::tempdir().expect("temp dir");
        write(
            &parent.path().join("main/.git/HEAD"),
            "ref: refs/heads/main\n",
        );
        write(
            &parent.path().join("main/.git/worktrees/fix/HEAD"),
            "ref: refs/heads/fix\n",
        );
        write(
            &parent.path().join("fix/.git"),
            "gitdir: ../main/.git/worktrees/fix\n",
        );

        let branch = branch_of(&parent.path().join("fix")).expect("readable");

        assert_eq!(branch.as_deref(), Some("fix"));
    }

    #[test]
    fn a_detached_head_reads_as_head() {
        let repository = tempfile::tempdir().expect("temp dir");
        write(&repository.path().join(".git/HEAD"), "0123abcd\n");

        let branch = branch_of(repository.path()).expect("readable");

        assert_eq!(branch.as_deref(), Some("HEAD"));
    }

    #[test]
    fn a_git_directory_without_a_head_is_an_error() {
        let repository = tempfile::tempdir().expect("temp dir");
        fs::create_dir(repository.path().join(".git")).expect("git dir");

        assert!(branch_of(repository.path()).is_err());
    }
}
