use std::env;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use anyhow::{Context, bail};

use crate::jump::CommandLine;

pub(super) fn copy(text: &str) -> anyhow::Result<()> {
    let tool = find_tool(&candidate_tools(), is_on_path)?;
    copy_with(&tool, text)
}

fn candidate_tools() -> Vec<CommandLine> {
    if cfg!(target_os = "macos") {
        return vec![CommandLine::new("pbcopy", Vec::<String>::new())];
    }
    vec![
        CommandLine::new("wl-copy", Vec::<String>::new()),
        CommandLine::new("xclip", ["-selection", "clipboard"]),
        CommandLine::new("xsel", ["--clipboard", "--input"]),
    ]
}

fn find_tool(
    candidates: &[CommandLine],
    is_installed: impl Fn(&str) -> bool,
) -> anyhow::Result<CommandLine> {
    if let Some(tool) = candidates
        .iter()
        .find(|candidate| is_installed(&candidate.program))
    {
        return Ok(tool.clone());
    }
    let names: Vec<&str> = candidates
        .iter()
        .map(|candidate| candidate.program.as_str())
        .collect();
    bail!(
        "no clipboard tool found, install one of: {}",
        names.join(", ")
    )
}

fn is_on_path(program: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|directory| directory.join(program).is_file())
}

/// Not `Command::output`: `xclip` and `wl-copy` leave a background process holding their
/// output pipes open to serve the selection, so waiting for the pipes to close would hang.
fn copy_with(tool: &CommandLine, text: &str) -> anyhow::Result<()> {
    let mut child = Command::new(&tool.program)
        .args(&tool.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("running {}", tool.program))?;
    let mut stdin = child
        .stdin
        .take()
        .context("opening the clipboard tool's input")?;
    let write_result = stdin.write_all(text.as_bytes());
    drop(stdin);
    let status = child
        .wait()
        .with_context(|| format!("waiting for {}", tool.program))?;
    if !status.success() {
        bail!(
            "{} failed ({status}): {}",
            program_name(tool),
            read_stderr(&mut child)
        );
    }
    write_result.with_context(|| format!("writing to {}", tool.program))
}

fn read_stderr(child: &mut Child) -> String {
    let Some(mut pipe) = child.stderr.take() else {
        return String::new();
    };
    let mut stderr = String::new();
    match pipe.read_to_string(&mut stderr) {
        Ok(_) => stderr.trim().to_owned(),
        Err(error) => format!("unreadable error output: {error}"),
    }
}

fn program_name(tool: &CommandLine) -> &str {
    Path::new(&tool.program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&tool.program)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(program: &str) -> CommandLine {
        CommandLine::new(program, Vec::<String>::new())
    }

    #[test]
    fn the_first_installed_candidate_is_chosen() {
        let candidates = [tool("wl-copy"), tool("xclip"), tool("xsel")];

        let chosen = find_tool(&candidates, |program| program != "wl-copy").expect("tool found");

        assert_eq!(chosen.program, "xclip");
    }

    #[test]
    fn no_installed_candidate_names_what_to_install() {
        let error =
            find_tool(&[tool("wl-copy"), tool("xclip")], |_| false).expect_err("nothing installed");

        assert_eq!(
            error.to_string(),
            "no clipboard tool found, install one of: wl-copy, xclip"
        );
    }

    #[test]
    fn the_text_reaches_the_tools_input() {
        let directory = tempfile::tempdir().expect("temp dir");
        let target = directory.path().join("clipboard");
        let script = format!("cat > '{}'", target.display());

        copy_with(&CommandLine::new("sh", ["-c", &script]), "cd /work").expect("copy succeeds");

        assert_eq!(std::fs::read_to_string(target).expect("read"), "cd /work");
    }

    #[test]
    fn a_failing_tool_reports_its_error_output() {
        let failing = CommandLine::new("sh", ["-c", "echo no display >&2; exit 2"]);

        let error = copy_with(&failing, "text").expect_err("tool fails");

        assert_eq!(error.to_string(), "sh failed (exit status: 2): no display");
    }

    #[test]
    fn a_missing_tool_reports_the_program() {
        let error =
            copy_with(&tool("/nonexistent/flock-test-clip"), "text").expect_err("tool is missing");

        assert_eq!(error.to_string(), "running /nonexistent/flock-test-clip");
    }

    #[test]
    fn a_program_in_a_path_directory_is_on_the_path() {
        assert!(is_on_path("sh"));
    }

    #[test]
    fn a_program_in_no_path_directory_is_not_on_the_path() {
        assert!(!is_on_path("flock-no-such-clipboard-tool"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_offers_only_pbcopy() {
        assert_eq!(candidate_tools(), [tool("pbcopy")]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_tries_wayland_before_the_x11_tools() {
        assert_eq!(
            candidate_tools(),
            [
                tool("wl-copy"),
                CommandLine::new("xclip", ["-selection", "clipboard"]),
                CommandLine::new("xsel", ["--clipboard", "--input"]),
            ]
        );
    }

    fn finished_child_writing_to_stderr(script: &str) -> Child {
        let mut child = Command::new("sh")
            .args(["-c", script])
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh starts");
        child.wait().expect("sh exits");
        child
    }

    #[test]
    fn the_error_output_is_returned_without_surrounding_whitespace() {
        let mut child = finished_child_writing_to_stderr("echo '  no display  ' >&2");

        assert_eq!(read_stderr(&mut child), "no display");
    }

    #[test]
    fn a_child_without_a_captured_error_output_has_an_empty_one() {
        let mut child = Command::new("true").spawn().expect("true starts");
        child.wait().expect("true exits");

        assert_eq!(read_stderr(&mut child), "");
    }
}
