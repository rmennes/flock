use anyhow::bail;

use crate::command_line::CommandLine;

const FOUND: &str = "FOUND";

pub(super) fn focus(tty: &str) -> anyhow::Result<()> {
    let output = focus_command(tty).run_for_stdout()?;
    if output.trim() != FOUND {
        bail!("no iTerm2 session uses {tty}");
    }
    Ok(())
}

fn focus_command(tty: &str) -> CommandLine {
    CommandLine::new("osascript", ["-e".to_string(), focus_script(tty)])
}

fn focus_script(tty: &str) -> String {
    let tty = applescript_string(tty);
    format!(
        r#"if application "iTerm2" is running then
  tell application "iTerm2"
    repeat with w in windows
      repeat with t in tabs of w
        repeat with s in sessions of t
          if tty of s is {tty} then
            select s
            select t
            select w
            activate
            return "{FOUND}"
          end if
        end repeat
      end repeat
    end repeat
  end tell
end if
return "NOTFOUND""#
    )
}

pub(super) fn applescript_string(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_script_matches_the_session_by_tty() {
        let script = focus_script("/dev/ttys007");

        assert!(script.contains(r#"if tty of s is "/dev/ttys007" then"#));
        assert!(script.contains("activate"));
    }

    #[test]
    fn focus_command_runs_the_script_through_osascript() {
        let command = focus_command("/dev/ttys007");

        assert_eq!(command.program, "osascript");
        assert_eq!(command.args[0], "-e");
    }

    #[test]
    fn applescript_string_escapes_quotes_and_backslashes() {
        assert_eq!(applescript_string(r#"a\b"c"#), r#""a\\b\"c""#);
    }
}
