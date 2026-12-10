use std::borrow::Cow;
use std::path::Path;

use crate::model::{Session, Subagent};

use super::matching::Field;

pub(super) struct Haystack<'a> {
    pub(super) field: Field,
    pub(super) text: Cow<'a, str>,
    /// Leading chars that the displayed form collapses into a single `~`.
    collapsed_home_chars: u32,
}

impl Haystack<'_> {
    pub(super) fn to_display_index(&self, char_index: u32) -> u32 {
        if self.collapsed_home_chars == 0 {
            return char_index;
        }
        (char_index + 1).saturating_sub(self.collapsed_home_chars)
    }
}

pub(super) fn session_haystacks<'a>(
    session: &'a Session,
    home: Option<&Path>,
) -> Vec<Haystack<'a>> {
    let mut haystacks = vec![plain_haystack(Field::Name, &session.name)];
    haystacks.extend(cwd_haystacks(&session.cwd, home));
    let optional_fields = [
        (Field::Nickname, &session.nickname),
        (Field::Title, &session.title),
        (Field::GitBranch, &session.git_branch),
        (Field::CurrentTask, &session.current_task),
        (Field::WaitingReason, &session.waiting_reason),
        (Field::FirstPrompt, &session.first_prompt),
        (Field::LastPrompt, &session.last_prompt),
    ];
    haystacks.extend(
        optional_fields
            .into_iter()
            .filter_map(|(field, text)| Some(plain_haystack(field, text.as_deref()?))),
    );
    haystacks
}

pub(super) fn subagent_haystacks(subagent: &Subagent) -> Vec<Haystack<'_>> {
    let mut haystacks = vec![plain_haystack(Field::AgentType, &subagent.agent_type)];
    if let Some(description) = &subagent.description {
        haystacks.push(plain_haystack(Field::AgentDescription, description));
    }
    haystacks
}

fn plain_haystack<'a>(field: Field, text: impl Into<Cow<'a, str>>) -> Haystack<'a> {
    Haystack {
        field,
        text: text.into(),
        collapsed_home_chars: 0,
    }
}

fn cwd_haystacks<'a>(cwd: &'a Path, home: Option<&Path>) -> Vec<Haystack<'a>> {
    let absolute = cwd.to_string_lossy();
    let displayed = display_cwd(cwd, home);
    if displayed == absolute {
        return vec![plain_haystack(Field::Cwd, displayed)];
    }
    let collapsed_home_chars = (absolute.chars().count() + 1 - displayed.chars().count()) as u32;
    vec![
        plain_haystack(Field::Cwd, displayed),
        Haystack {
            field: Field::Cwd,
            text: absolute,
            collapsed_home_chars,
        },
    ]
}

/// The working directory as the search highlights expect it: under `home`, shortened to `~`.
pub(crate) fn display_cwd(cwd: &Path, home: Option<&Path>) -> String {
    let Some(relative) = home.and_then(|home| cwd.strip_prefix(home).ok()) else {
        return cwd.display().to_string();
    };
    if relative.as_os_str().is_empty() {
        return "~".to_owned();
    }
    format!("~/{}", relative.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/dev";

    #[test]
    fn display_cwd_shortens_home_to_tilde() {
        let home = Path::new(HOME);

        assert_eq!(display_cwd(Path::new("/home/dev/git"), Some(home)), "~/git");
        assert_eq!(display_cwd(Path::new("/home/dev"), Some(home)), "~");
        assert_eq!(display_cwd(Path::new("/opt/git"), Some(home)), "/opt/git");
        assert_eq!(
            display_cwd(Path::new("/home/dev/git"), None),
            "/home/dev/git"
        );
    }
}
