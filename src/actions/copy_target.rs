use crate::model::Session;

/// A detail of the selected session the `y` menu copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyTarget {
    Path,
    Branch,
    PullRequestUrl,
    ChangeDirectoryCommand,
}

impl CopyTarget {
    pub const ALL: [Self; 4] = [
        Self::Path,
        Self::Branch,
        Self::PullRequestUrl,
        Self::ChangeDirectoryCommand,
    ];

    pub fn key(self) -> char {
        match self {
            Self::Path => 'p',
            Self::Branch => 'b',
            Self::PullRequestUrl => 'u',
            Self::ChangeDirectoryCommand => 'c',
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Path => "copy path",
            Self::Branch => "copy branch",
            Self::PullRequestUrl => "copy PR URL",
            Self::ChangeDirectoryCommand => "copy cd command",
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Branch => "branch",
            Self::PullRequestUrl => "PR URL",
            Self::ChangeDirectoryCommand => "cd command",
        }
    }

    pub fn from_key(key: char) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.key() == key)
    }

    /// `None` when the session has nothing of this kind, such as a branch outside git.
    pub fn text_for(self, session: &Session) -> Option<String> {
        match self {
            Self::Path => Some(session.cwd.display().to_string()),
            Self::Branch => session.git_branch.clone(),
            Self::PullRequestUrl => session.pr_url.clone(),
            Self::ChangeDirectoryCommand => Some(format!(
                "cd {}",
                shell_quote(&session.cwd.display().to_string())
            )),
        }
    }
}

fn shell_quote(text: &str) -> String {
    let is_safe = !text.is_empty()
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "/._-+=:@%,".contains(character));
    if is_safe {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn session_at(cwd: &str) -> Session {
        Session {
            cwd: PathBuf::from(cwd),
            ..Session::default()
        }
    }

    #[test]
    fn a_plain_path_is_not_quoted_in_the_cd_command() {
        let text = CopyTarget::ChangeDirectoryCommand.text_for(&session_at("/work/flock"));

        assert_eq!(text.as_deref(), Some("cd /work/flock"));
    }

    #[test]
    fn spaces_and_single_quotes_are_quoted_in_the_cd_command() {
        let text = CopyTarget::ChangeDirectoryCommand.text_for(&session_at("/work/it's mine"));

        assert_eq!(text.as_deref(), Some(r"cd '/work/it'\''s mine'"));
    }

    #[test]
    fn shell_syntax_in_the_path_is_neutralised_in_the_cd_command() {
        let text = CopyTarget::ChangeDirectoryCommand.text_for(&session_at("/tmp/$(id);x"));

        assert_eq!(text.as_deref(), Some("cd '/tmp/$(id);x'"));
    }

    #[test]
    fn the_path_is_copied_verbatim() {
        let text = CopyTarget::Path.text_for(&session_at("/work/my project"));

        assert_eq!(text.as_deref(), Some("/work/my project"));
    }

    #[test]
    fn a_session_without_a_branch_or_pull_request_has_nothing_to_copy_for_them() {
        let session = session_at("/work");

        assert_eq!(CopyTarget::Branch.text_for(&session), None);
        assert_eq!(CopyTarget::PullRequestUrl.text_for(&session), None);
    }

    #[test]
    fn each_target_is_found_by_its_key() {
        for target in CopyTarget::ALL {
            assert_eq!(CopyTarget::from_key(target.key()), Some(target));
        }
    }
}
