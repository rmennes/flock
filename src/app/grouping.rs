use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::model::Location;

/// A header in the project or host view; sessions with the same key share it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Unique across views, so fold state of a project never leaks into a host group.
    pub key: String,
    pub label: String,
}

/// Resolves each working directory to its repository once, since a refresh runs every second
/// and the repository of a directory practically never changes while flock runs.
#[derive(Debug, Default)]
pub struct ProjectResolver {
    projects_by_cwd: HashMap<PathBuf, Group>,
}

impl ProjectResolver {
    pub fn project_of(&mut self, cwd: &Path) -> Group {
        self.projects_by_cwd
            .entry(cwd.to_path_buf())
            .or_insert_with(|| project_at(cwd))
            .clone()
    }
}

/// The git top-level of `cwd`, found by walking up to a `.git` directory or worktree file;
/// outside a repository, `cwd` itself.
fn project_at(cwd: &Path) -> Group {
    let root = cwd
        .ancestors()
        .find(|directory| directory.join(".git").exists())
        .unwrap_or(cwd);
    let label = root.file_name().map_or_else(
        || root.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    Group {
        key: format!("project:{}", root.display()),
        label,
    }
}

/// Rex and tmux sessions are grouped as a whole: neither a block nor a pane id names its
/// session without running the Rex or tmux CLI.
pub fn host_of(location: &Location) -> Group {
    let (key, label) = match location {
        Location::Rex { .. } => ("rex".to_owned(), "Rex".to_owned()),
        Location::Cmux { workspace_id } => (
            format!("cmux:{workspace_id}"),
            format!("cmux {workspace_id}"),
        ),
        Location::Tmux { .. } => ("tmux".to_owned(), "tmux".to_owned()),
        Location::JetBrains { bundle_id } | Location::App { bundle_id } => {
            (format!("app:{bundle_id}"), bundle_id.clone())
        }
        Location::ITerm { .. } => ("iterm".to_owned(), "iTerm".to_owned()),
        Location::Unknown => ("unknown".to_owned(), "Unknown".to_owned()),
    };
    Group {
        key: format!("host:{key}"),
        label,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_subdirectory_belongs_to_the_repository_above_it() {
        let repository = tempfile::tempdir().expect("temp dir");
        let root = repository.path().join("webapp");
        fs::create_dir_all(root.join(".git")).expect("git dir");
        fs::create_dir_all(root.join("src/ui")).expect("subdir");

        let project = ProjectResolver::default().project_of(&root.join("src/ui"));

        assert_eq!(project.label, "webapp");
        assert_eq!(project.key, format!("project:{}", root.display()));
    }

    #[test]
    fn a_git_worktree_file_marks_the_top_level() {
        let worktree = tempfile::tempdir().expect("temp dir");
        let root = worktree.path().join("feature");
        fs::create_dir_all(&root).expect("worktree dir");
        fs::write(root.join(".git"), "gitdir: /elsewhere").expect("git file");

        let project = ProjectResolver::default().project_of(&root);

        assert_eq!(project.label, "feature");
    }

    #[test]
    fn a_directory_outside_any_repository_is_its_own_project() {
        let project = ProjectResolver::default().project_of(Path::new("/nonexistent/scratch"));

        assert_eq!(project.label, "scratch");
    }

    #[test]
    fn the_repository_is_resolved_once_per_directory() {
        let repository = tempfile::tempdir().expect("temp dir");
        fs::create_dir(repository.path().join(".git")).expect("git dir");
        let mut resolver = ProjectResolver::default();
        let first = resolver.project_of(repository.path());

        fs::remove_dir(repository.path().join(".git")).expect("remove git dir");

        assert_eq!(resolver.project_of(repository.path()), first);
    }

    #[test]
    fn hosts_group_by_app_and_merge_every_rex_and_tmux_session() {
        let rex_a = host_of(&Location::Rex {
            block_id: "a".into(),
        });
        let rex_b = host_of(&Location::Rex {
            block_id: "b".into(),
        });
        let goland = host_of(&Location::JetBrains {
            bundle_id: "com.jetbrains.goland".into(),
        });

        assert_eq!(rex_a, rex_b);
        assert_eq!(goland.label, "com.jetbrains.goland");
        assert_eq!(
            host_of(&Location::Tmux { pane: "%1".into() }),
            host_of(&Location::Tmux { pane: "%2".into() })
        );
        assert_eq!(host_of(&Location::Unknown).label, "Unknown");
    }
}
