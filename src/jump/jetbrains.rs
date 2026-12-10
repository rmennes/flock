use std::path::{Path, PathBuf};

use super::JumpOutcome;
use super::command;
use crate::command_line::CommandLine;

/// Opening a project that is already open brings its window forward. Opening a
/// subdirectory would start a new project window instead, so the jump targets the
/// directory holding `.idea`, and only activates the IDE when there is none.
pub(super) fn focus(bundle_id: &str, cwd: &Path) -> anyhow::Result<JumpOutcome> {
    let project_root = find_project_root(cwd);
    focus_command(bundle_id, project_root.as_deref()).run_and_wait()?;
    Ok(match project_root {
        Some(_) => JumpOutcome::Focused,
        None => JumpOutcome::AppActivated,
    })
}

fn find_project_root(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .find(|directory| directory.join(".idea").is_dir())
        .map(Path::to_path_buf)
}

fn focus_command(bundle_id: &str, project_root: Option<&Path>) -> CommandLine {
    match project_root {
        Some(project_root) => command::open_in_app(bundle_id, project_root),
        None => command::activate_app(bundle_id),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn find_project_root_climbs_to_the_directory_holding_idea() {
        let temp = tempfile::tempdir().expect("temp dir");
        let project = temp.path().join("project");
        let cwd = project.join("internal/service");
        fs::create_dir_all(project.join(".idea")).expect("create .idea");
        fs::create_dir_all(&cwd).expect("create cwd");

        assert_eq!(find_project_root(&cwd), Some(project));
    }

    #[test]
    fn find_project_root_prefers_the_nearest_project() {
        let temp = tempfile::tempdir().expect("temp dir");
        let inner = temp.path().join("outer/inner");
        fs::create_dir_all(temp.path().join("outer/.idea")).expect("create outer .idea");
        fs::create_dir_all(inner.join(".idea")).expect("create inner .idea");

        assert_eq!(find_project_root(&inner), Some(inner.clone()));
    }

    #[test]
    fn find_project_root_ignores_an_idea_file() {
        let temp = tempfile::tempdir().expect("temp dir");
        let cwd = temp.path().join("project");
        fs::create_dir_all(&cwd).expect("create cwd");
        fs::write(cwd.join(".idea"), "").expect("write .idea file");

        assert_eq!(find_project_root(&cwd), None);
    }

    #[test]
    fn focus_command_opens_the_project_root_in_the_ide() {
        let command = focus_command(
            "com.jetbrains.goland",
            Some(Path::new("/Users/me/git/my project")),
        );

        assert_eq!(
            command.args,
            ["-b", "com.jetbrains.goland", "/Users/me/git/my project"]
        );
    }

    #[test]
    fn focus_command_without_a_project_activates_the_ide() {
        assert_eq!(
            focus_command("com.jetbrains.goland", None).to_string(),
            "open -b com.jetbrains.goland"
        );
    }
}
