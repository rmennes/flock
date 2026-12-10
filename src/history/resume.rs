use std::path::Path;

/// The shell command that reopens a session. Flock only offers it for copying; it never
/// runs it.
pub(super) fn resume_command(directory: &Path, session_id: &str) -> String {
    format!(
        "cd {} && claude --resume {}",
        shell_quote(&directory.to_string_lossy()),
        shell_quote(session_id)
    )
}

fn shell_quote(text: &str) -> String {
    let is_safe = !text.is_empty() && text.chars().all(is_unquoted_shell_character);
    if is_safe {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn is_unquoted_shell_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || "/._-+:@%,=".contains(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_directory_is_not_quoted() {
        let command = resume_command(Path::new("/work/webapp"), "0c1d-4e5f");

        assert_eq!(command, "cd /work/webapp && claude --resume 0c1d-4e5f");
    }

    #[test]
    fn a_directory_with_spaces_is_single_quoted() {
        let command = resume_command(Path::new("/work/my app"), "s1");

        assert_eq!(command, "cd '/work/my app' && claude --resume s1");
    }

    #[test]
    fn a_single_quote_in_the_directory_is_escaped() {
        let command = resume_command(Path::new("/work/it's"), "s1");

        assert_eq!(command, r"cd '/work/it'\''s' && claude --resume s1");
    }

    #[test]
    fn shell_metacharacters_in_the_directory_are_neutralised() {
        let command = resume_command(Path::new("/work/$(rm -rf ~);x"), "s1");

        assert_eq!(command, "cd '/work/$(rm -rf ~);x' && claude --resume s1");
    }
}
