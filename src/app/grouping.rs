use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::jump;
use crate::model::Location;

/// A header in the project or host view; sessions with the same key share it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Unique across views, so fold state of a project never leaks into a host group.
    pub key: String,
    pub label: String,
}

/// The repository a working directory belongs to; outside any repository, the directory
/// itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// For a linked git worktree, the root of its main repository.
    pub root: PathBuf,
    pub name: String,
    pub is_worktree: bool,
}

/// Resolves each working directory to its repository once, since a refresh runs every second
/// and the repository of a directory practically never changes while lek runs.
#[derive(Debug, Default)]
pub(super) struct RepositoryResolver {
    repositories_by_cwd: HashMap<PathBuf, Repository>,
}

impl RepositoryResolver {
    pub(super) fn resolve(&mut self, cwd: &Path) -> &Repository {
        self.repositories_by_cwd
            .entry(cwd.to_path_buf())
            .or_insert_with(|| repository_at(cwd))
    }

    pub(super) fn resolved(&self, cwd: &Path) -> Option<&Repository> {
        self.repositories_by_cwd.get(cwd)
    }
}

pub(super) fn project_of(repository: &Repository) -> Group {
    Group {
        key: format!("project:{}", repository.root.display()),
        label: repository.name.clone(),
    }
}

fn repository_at(cwd: &Path) -> Repository {
    if !cwd.is_absolute() {
        return repository_rooted_at(cwd, false);
    }
    let Some(top_level) = cwd
        .ancestors()
        .find(|directory| directory.join(".git").exists())
    else {
        return repository_rooted_at(cwd, false);
    };
    match main_repository_of_worktree(top_level) {
        Some(main_root) => repository_rooted_at(&main_root, true),
        None => repository_rooted_at(top_level, false),
    }
}

fn repository_rooted_at(root: &Path, is_worktree: bool) -> Repository {
    let name = root.file_name().map_or_else(
        || root.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    Repository {
        root: root.to_path_buf(),
        name,
        is_worktree,
    }
}

/// A linked worktree's `.git` file points at its private git directory, whose `commondir`
/// file points at the main repository's `.git`. A submodule's `.git` file has no `commondir`
/// behind it, so a submodule stays its own repository.
fn main_repository_of_worktree(top_level: &Path) -> Option<PathBuf> {
    let dot_git = top_level.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let git_dir_line = fs::read_to_string(&dot_git).ok()?;
    let git_dir = top_level.join(git_dir_line.strip_prefix("gitdir:")?.trim());
    let common_dir_line = fs::read_to_string(git_dir.join("commondir")).ok()?;
    let common_dir = lexically_normalized(&git_dir.join(common_dir_line.trim()));
    common_dir.parent().map(Path::to_path_buf)
}

/// Resolves `.` and `..` without touching the filesystem, so the result keeps the same
/// spelling (symlinks and all) as the paths of sessions in the main repository.
fn lexically_normalized(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized
}

/// Rex and tmux sessions are grouped as a whole: neither a block nor a pane id names its
/// session without running the Rex or tmux CLI.
pub(super) fn host_of(location: &Location) -> Group {
    let (key, label) = match location {
        Location::Rex { .. } => ("rex".to_owned(), "Rex".to_owned()),
        Location::Cmux { workspace_id } => (
            format!("cmux:{workspace_id}"),
            format!("cmux {workspace_id}"),
        ),
        Location::Tmux { .. } => ("tmux".to_owned(), "tmux".to_owned()),
        Location::Zellij { session, .. } => {
            (format!("zellij:{session}"), format!("Zellij {session}"))
        }
        Location::JetBrains { bundle_id } => (format!("app:{bundle_id}"), bundle_id.clone()),
        Location::VsCode { bundle_id } => (
            format!("app:{bundle_id}"),
            jump::editor_name(bundle_id).to_owned(),
        ),
        Location::App { bundle_id, name } => (
            format!("app:{bundle_id}"),
            name.clone().unwrap_or_else(|| bundle_id.clone()),
        ),
        Location::ITerm { .. } => ("iterm".to_owned(), "iTerm".to_owned()),
        Location::Ghostty { .. } => ("ghostty".to_owned(), "Ghostty".to_owned()),
        Location::Kitty { .. } => ("kitty".to_owned(), "kitty".to_owned()),
        Location::WezTerm { .. } => ("wezterm".to_owned(), "WezTerm".to_owned()),
        Location::Ambiguous { .. } => ("ambiguous".to_owned(), "Unclear window".to_owned()),
        Location::Unknown => ("unknown".to_owned(), "Unknown".to_owned()),
    };
    Group {
        key: format!("host:{key}"),
        label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(cwd: &Path) -> Repository {
        RepositoryResolver::default().resolve(cwd).clone()
    }

    /// Lays out `<parent>/webapp` with a linked worktree at `<parent>/webapp-feature`.
    fn main_repository_with_worktree(parent: &Path, gitdir_line_for: impl Fn(&Path) -> String) {
        let main_root = parent.join("webapp");
        let worktree_git_dir = main_root.join(".git/worktrees/feature");
        fs::create_dir_all(&worktree_git_dir).expect("worktree git dir");
        fs::write(worktree_git_dir.join("commondir"), "../..\n").expect("commondir");
        let worktree = parent.join("webapp-feature");
        fs::create_dir_all(worktree.join("src")).expect("worktree dir");
        fs::write(worktree.join(".git"), gitdir_line_for(&worktree_git_dir)).expect("git file");
    }

    #[test]
    fn an_unknown_working_directory_is_not_resolved_against_the_process_directory() {
        let resolved = resolve(Path::new(""));

        assert!(!resolved.is_worktree);
        assert_eq!(resolved.root, PathBuf::new());
    }

    #[test]
    fn a_subdirectory_belongs_to_the_repository_above_it() {
        let repository = tempfile::tempdir().expect("temp dir");
        let root = repository.path().join("webapp");
        fs::create_dir_all(root.join(".git")).expect("git dir");
        fs::create_dir_all(root.join("src/ui")).expect("subdir");

        let resolved = resolve(&root.join("src/ui"));

        assert_eq!(resolved.name, "webapp");
        assert!(!resolved.is_worktree);
        assert_eq!(
            project_of(&resolved).key,
            format!("project:{}", root.display())
        );
    }

    #[test]
    fn a_linked_worktree_belongs_to_its_main_repository() {
        let parent = tempfile::tempdir().expect("temp dir");
        main_repository_with_worktree(parent.path(), |git_dir| {
            format!("gitdir: {}\n", git_dir.display())
        });

        let resolved = resolve(&parent.path().join("webapp-feature/src"));

        assert_eq!(resolved.name, "webapp");
        assert!(resolved.is_worktree);
        assert_eq!(
            project_of(&resolved),
            project_of(&resolve(&parent.path().join("webapp")))
        );
    }

    #[test]
    fn a_relative_worktree_gitdir_is_resolved_from_the_worktree() {
        let parent = tempfile::tempdir().expect("temp dir");
        main_repository_with_worktree(parent.path(), |_| {
            "gitdir: ../webapp/.git/worktrees/feature\n".to_owned()
        });

        let resolved = resolve(&parent.path().join("webapp-feature"));

        assert_eq!(resolved.root, parent.path().join("webapp"));
        assert!(resolved.is_worktree);
    }

    #[test]
    fn a_submodule_is_its_own_repository() {
        let parent = tempfile::tempdir().expect("temp dir");
        let superproject = parent.path().join("webapp");
        fs::create_dir_all(superproject.join(".git/modules/vendor")).expect("module git dir");
        let submodule = superproject.join("vendor");
        fs::create_dir_all(&submodule).expect("submodule dir");
        fs::write(submodule.join(".git"), "gitdir: ../.git/modules/vendor\n").expect("git file");

        let resolved = resolve(&submodule);

        assert_eq!(resolved.name, "vendor");
        assert!(!resolved.is_worktree);
    }

    #[test]
    fn a_directory_outside_any_repository_is_its_own_project() {
        let resolved = resolve(Path::new("/nonexistent/scratch"));

        assert_eq!(resolved.name, "scratch");
        assert!(!resolved.is_worktree);
    }

    #[test]
    fn the_repository_is_resolved_once_per_directory() {
        let repository = tempfile::tempdir().expect("temp dir");
        fs::create_dir(repository.path().join(".git")).expect("git dir");
        let mut resolver = RepositoryResolver::default();
        let first = resolver.resolve(repository.path()).clone();

        fs::remove_dir(repository.path().join(".git")).expect("remove git dir");

        assert_eq!(resolver.resolve(repository.path()), &first);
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

    #[test]
    fn host_of_an_editor_is_labelled_by_name_and_keyed_by_bundle_id() {
        let cursor = host_of(&Location::VsCode {
            bundle_id: "com.todesktop.230313mzl4w4u92".into(),
        });

        assert_eq!(cursor.label, "Cursor");
        assert_eq!(cursor.key, "host:app:com.todesktop.230313mzl4w4u92");
    }

    #[test]
    fn host_of_an_app_is_labelled_by_name_and_keyed_by_bundle_id() {
        let named = host_of(&Location::App {
            bundle_id: "com.example.ocra".into(),
            name: Some("Ocra".into()),
        });
        let unnamed = host_of(&Location::App {
            bundle_id: "com.example.ocra".into(),
            name: None,
        });

        assert_eq!(named.label, "Ocra");
        assert_eq!(unnamed.label, "com.example.ocra");
        assert_eq!(named.key, unnamed.key);
    }
}
