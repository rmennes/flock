//! VS Code and its forks. Only the project window can be raised, not a terminal tab.

use std::path::{Path, PathBuf};

use super::JumpOutcome;
use super::command;
use super::locate::Environment;
use crate::command_line::CommandLine;

const TERM_PROGRAM: &str = "vscode";
const JETBRAINS_TERMINAL: &str = "JetBrains-JediTerm";
const GUESSED_FOLDER_HINT: &str = "its folder was guessed: a new window means it runs elsewhere";
const PROJECT_MARKERS_MISSING: &str =
    "no .git or .vscode folder found; add a .vscode folder to the project";

struct Editor {
    bundle_id: &'static str,
    name: &'static str,
    app_bundles: &'static [&'static str],
}

const EDITORS: [Editor; 3] = [
    Editor {
        bundle_id: "com.microsoft.VSCode",
        name: "VS Code",
        app_bundles: &["Visual Studio Code.app"],
    },
    Editor {
        bundle_id: "com.microsoft.VSCodeInsiders",
        name: "VS Code Insiders",
        app_bundles: &["Visual Studio Code - Insiders.app"],
    },
    Editor {
        bundle_id: "com.todesktop.230313mzl4w4u92",
        name: "Cursor",
        // Fresh installs of Cursor use its newer name and keep the bundle identifier.
        app_bundles: &["Cursor.app", "Grok Build.app"],
    },
];

fn editor_with_bundle_id(bundle_id: &str) -> Option<&'static Editor> {
    EDITORS.iter().find(|editor| editor.bundle_id == bundle_id)
}

pub(super) fn is_editor(bundle_id: &str) -> bool {
    editor_with_bundle_id(bundle_id).is_some()
}

pub(crate) fn editor_name(bundle_id: &str) -> &str {
    editor_with_bundle_id(bundle_id).map_or(bundle_id, |editor| editor.name)
}

/// The editor whose integrated terminal set this environment.
pub(super) fn terminal_bundle_id(environment: &Environment) -> Option<&str> {
    // A JetBrains terminal sets no TERM_PROGRAM, so an IDE started from the editor keeps it.
    if environment.get("TERM_PROGRAM") != Some(TERM_PROGRAM)
        || environment.get("TERMINAL_EMULATOR") == Some(JETBRAINS_TERMINAL)
    {
        return None;
    }
    // The `code` command passes its own terminal's environment on to the editor, so
    // `__CFBundleIdentifier` can name that terminal. The git extension sets this path anew.
    let from_askpass = environment
        .get("VSCODE_GIT_ASKPASS_NODE")
        .and_then(|node_path| {
            let app_bundle = node_path.split('/').find(|part| part.ends_with(".app"))?;
            EDITORS
                .iter()
                .find(|editor| editor.app_bundles.contains(&app_bundle))
                .map(|editor| editor.bundle_id)
        });
    from_askpass.or_else(|| {
        environment
            .get("__CFBundleIdentifier")
            .filter(|bundle_id| is_editor(bundle_id))
    })
}

pub(super) fn focus(bundle_id: &str, cwd: &Path) -> anyhow::Result<JumpOutcome> {
    let project_root = find_project_root(cwd, dirs::home_dir().as_deref());
    let (command, outcome) = focus_plan(bundle_id, project_root);
    command.run_and_wait()?;
    Ok(outcome)
}

/// The home directory is never a project: its `.vscode` holds the user's extensions.
fn find_project_root(cwd: &Path, home: Option<&Path>) -> Option<PathBuf> {
    cwd.ancestors()
        .take_while(|directory| Some(*directory) != home)
        .find(|directory| directory.join(".vscode").is_dir() || directory.join(".git").exists())
        .map(Path::to_path_buf)
}

fn focus_plan(bundle_id: &str, project_root: Option<PathBuf>) -> (CommandLine, JumpOutcome) {
    match project_root {
        Some(project_root) => (
            open_in_new_window(bundle_id, &project_root),
            JumpOutcome::FocusedWithHint(GUESSED_FOLDER_HINT),
        ),
        None => (
            command::activate_app(bundle_id),
            JumpOutcome::AppActivatedBecause(PROJECT_MARKERS_MISSING.to_owned()),
        ),
    }
}

/// A plain `open -b <id> <folder>` can replace the workspace of an open window, depending
/// on `window.openFoldersInNewWindow`. `--new-window` overrides that setting and still raises
/// the window that already has the folder. Arguments reach the running editor only through
/// a second instance (`-n`), which hands them over and quits.
fn open_in_new_window(bundle_id: &str, folder: &Path) -> CommandLine {
    CommandLine::new(
        "open",
        [
            "-n".to_string(),
            "-g".to_string(),
            "-b".to_string(),
            bundle_id.to_string(),
            "--args".to_string(),
            "--new-window".to_string(),
            folder.display().to_string(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::locate::classify;
    use super::*;
    use crate::model::Location;

    const VSCODE: &str = "com.microsoft.VSCode";
    const CURSOR: &str = "com.todesktop.230313mzl4w4u92";
    const CURSOR_ASKPASS: &str = "VSCODE_GIT_ASKPASS_NODE=/Applications/Cursor.app/Contents/Frameworks/Cursor Helper (Plugin).app/Contents/MacOS/Cursor Helper (Plugin)";

    fn classify_with_tty(entries: &[&str], tty: Option<&str>) -> Location {
        classify(&Environment::from_entries(entries), || {
            Ok(tty.map(str::to_owned))
        })
        .expect("classify succeeds")
    }

    fn classify_in_terminal(entries: &[&str]) -> Location {
        classify_with_tty(entries, Some("/dev/ttys003"))
    }

    fn vscode_location(bundle_id: &str) -> Location {
        Location::VsCode {
            bundle_id: bundle_id.to_owned(),
        }
    }

    #[test]
    fn classify_reads_the_integrated_terminal() {
        let location = classify_in_terminal(&[
            "TERM_PROGRAM=vscode",
            "__CFBundleIdentifier=com.microsoft.VSCode",
        ]);

        assert_eq!(location, vscode_location(VSCODE));
    }

    #[test]
    fn classify_places_extension_hosted_agents_in_the_editor_window() {
        let location =
            classify_with_tty(&["__CFBundleIdentifier=com.microsoft.VSCodeInsiders"], None);

        assert_eq!(location, vscode_location("com.microsoft.VSCodeInsiders"));
    }

    #[test]
    fn classify_trusts_the_askpass_path_over_the_launching_terminals_bundle_id() {
        let location = classify_in_terminal(&[
            "TERM_PROGRAM=vscode",
            "__CFBundleIdentifier=com.googlecode.iterm2",
            CURSOR_ASKPASS,
        ]);

        assert_eq!(location, vscode_location(CURSOR));
    }

    #[test]
    fn classify_recognises_cursor_installed_under_its_newer_name() {
        let location = classify_in_terminal(&[
            "TERM_PROGRAM=vscode",
            "VSCODE_GIT_ASKPASS_NODE=/Applications/Grok Build.app/Contents/MacOS/Cursor",
        ]);

        assert_eq!(location, vscode_location(CURSOR));
    }

    #[test]
    fn classify_leaves_an_unrecognised_fork_to_the_app_fallback() {
        let location = classify_in_terminal(&[
            "TERM_PROGRAM=vscode",
            "__CFBundleIdentifier=com.example.fork",
        ]);

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.example.fork".into(),
                name: None
            }
        );
    }

    #[test]
    fn classify_ignores_editor_markers_leaked_into_a_process_without_a_terminal() {
        let location = classify_with_tty(
            &[
                "TERM_PROGRAM=vscode",
                "__CFBundleIdentifier=com.anthropic.claudefordesktop",
                CURSOR_ASKPASS,
            ],
            None,
        );

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.anthropic.claudefordesktop".into(),
                name: None
            }
        );
    }

    #[test]
    fn classify_ignores_editor_markers_leaked_into_another_terminal() {
        let location = classify_in_terminal(&[
            "TERM_PROGRAM=iTerm.app",
            "__CFBundleIdentifier=com.googlecode.iterm2",
            CURSOR_ASKPASS,
        ]);

        assert!(matches!(location, Location::ITerm { .. }));
    }

    #[test]
    fn classify_prefers_the_editor_terminal_over_leaked_multiplexer_variables() {
        let leaked: [&[&str]; 3] = [
            &["TMUX=/tmp/tmux-501/default,1,0", "TMUX_PANE=%3"],
            &["REX_BLOCK=block:01a2"],
            &["CMUX_WORKSPACE_ID=ws-1"],
        ];
        for multiplexer_variables in leaked {
            let entries = [
                multiplexer_variables,
                &["TERM_PROGRAM=vscode", CURSOR_ASKPASS],
            ]
            .concat();

            assert_eq!(classify_in_terminal(&entries), vscode_location(CURSOR));
        }
    }

    #[test]
    fn classify_prefers_tmux_running_inside_the_editor_terminal() {
        let location = classify_in_terminal(&[
            "TMUX=/tmp/tmux-501/default,1,0",
            "TMUX_PANE=%3",
            "TERM_PROGRAM=tmux",
            "__CFBundleIdentifier=com.microsoft.VSCode",
            CURSOR_ASKPASS,
        ]);

        assert_eq!(location, Location::Tmux { pane: "%3".into() });
    }

    #[test]
    fn classify_keeps_the_multiplexer_when_there_is_no_terminal() {
        let location = classify_with_tty(
            &[
                "REX_BLOCK=block:01a2",
                "TERM_PROGRAM=vscode",
                CURSOR_ASKPASS,
            ],
            None,
        );

        assert!(matches!(location, Location::Rex { .. }));
    }

    #[test]
    fn classify_prefers_a_jetbrains_terminal_over_leaked_editor_markers() {
        let location = classify_in_terminal(&[
            "TERMINAL_EMULATOR=JetBrains-JediTerm",
            "__CFBundleIdentifier=com.jetbrains.goland",
            "TERM_PROGRAM=vscode",
            CURSOR_ASKPASS,
        ]);

        assert!(matches!(location, Location::JetBrains { .. }));
    }

    #[test]
    fn find_project_root_climbs_to_the_directory_holding_a_marker() {
        let temp = tempfile::tempdir().expect("temp dir");
        let project = temp.path().join("project");
        let cwd = project.join("src/service");
        fs::create_dir_all(project.join(".vscode")).expect("create .vscode");
        fs::create_dir_all(&cwd).expect("create cwd");

        assert_eq!(find_project_root(&cwd, None), Some(project));
    }

    #[test]
    fn find_project_root_accepts_the_git_file_of_a_linked_worktree() {
        let temp = tempfile::tempdir().expect("temp dir");
        let worktree = temp.path().join("outer/worktree");
        fs::create_dir_all(temp.path().join("outer/.git")).expect("create outer .git");
        fs::create_dir_all(&worktree).expect("create worktree");
        fs::write(worktree.join(".git"), "gitdir: elsewhere\n").expect("write .git");

        assert_eq!(find_project_root(&worktree, None), Some(worktree.clone()));
    }

    #[test]
    fn find_project_root_never_picks_the_home_directory() {
        let temp = tempfile::tempdir().expect("temp dir");
        let home = temp.path().join("home");
        let cwd = home.join("scratch");
        fs::create_dir_all(home.join(".vscode")).expect("create .vscode");
        fs::create_dir_all(home.join(".git")).expect("create .git");
        fs::create_dir_all(&cwd).expect("create cwd");

        assert_eq!(find_project_root(&cwd, Some(&home)), None);
        assert_eq!(find_project_root(&home, Some(&home)), None);
    }

    #[test]
    fn focus_plan_opens_the_project_without_replacing_a_window_and_flags_the_guess() {
        let (command, outcome) = focus_plan(CURSOR, Some("/Users/me/git/my project".into()));

        assert_eq!(
            command.args,
            [
                "-n",
                "-g",
                "-b",
                CURSOR,
                "--args",
                "--new-window",
                "/Users/me/git/my project"
            ]
        );
        assert_eq!(outcome, JumpOutcome::FocusedWithHint(GUESSED_FOLDER_HINT));
    }

    #[test]
    fn focus_plan_without_a_project_activates_the_editor_and_says_why() {
        let (command, outcome) = focus_plan(VSCODE, None);

        assert_eq!(command.args, ["-b", VSCODE]);
        assert_eq!(
            outcome,
            JumpOutcome::AppActivatedBecause(PROJECT_MARKERS_MISSING.to_owned())
        );
    }
}
