use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::{EpochMillis, Location};
use crate::search;

const ELLIPSIS: char = '…';

pub fn now() -> EpochMillis {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after 1970");
    EpochMillis(since_epoch.as_millis() as u64)
}

/// Compact elapsed time such as `42s`, `5m`, `3h` or `2d`.
pub fn age(since: EpochMillis, now: EpochMillis) -> String {
    let seconds = now.0.saturating_sub(since.0) / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3_600 => format!("{}m", seconds / 60),
        3_600..86_400 => format!("{}h", seconds / 3_600),
        _ => format!("{}d", seconds / 86_400),
    }
}

pub fn home_relative(path: &Path) -> String {
    search::display_cwd(path, dirs::home_dir().as_deref())
}

/// Home-relative path with every parent directory cut to its first character, the way fish
/// prompts do: `~/g/c/data-access-agent`. Keeps the project name visible in narrow columns.
pub fn abbreviated_directory(path: &Path) -> String {
    abbreviate_parents(&home_relative(path))
}

fn abbreviate_parents(path: &str) -> String {
    let Some((parents, last)) = path.rsplit_once('/') else {
        return path.to_owned();
    };
    let abbreviated_parents: Vec<String> = parents
        .split('/')
        .map(|parent| {
            let prefix_length = if parent.starts_with('.') { 2 } else { 1 };
            parent.chars().take(prefix_length).collect()
        })
        .collect();
    format!("{}/{last}", abbreviated_parents.join("/"))
}

/// Keeps the end of `text` within `max_chars`, marking the cut with a leading `…`, and
/// shifts the highlighted char positions to match.
pub fn tail_truncate(text: &str, char_indices: &[u32], max_chars: usize) -> (String, Vec<u32>) {
    let char_count = text.chars().count();
    if char_count <= max_chars {
        return (text.to_owned(), char_indices.to_vec());
    }
    if max_chars == 0 {
        return (String::new(), Vec::new());
    }
    let cut_chars = char_count - (max_chars - 1);
    let mut truncated = String::from(ELLIPSIS);
    truncated.extend(text.chars().skip(cut_chars));
    let shifted_indices = char_indices
        .iter()
        .filter(|&&index| index as usize >= cut_chars)
        .map(|&index| index - cut_chars as u32 + 1)
        .collect();
    (truncated, shifted_indices)
}

/// A table-cell tag for where the agent runs.
pub fn location_tag(location: &Location) -> &'static str {
    match location {
        Location::Rex { .. } => "rex",
        Location::Cmux { .. } => "cmux",
        Location::Tmux { .. } => "tmux",
        Location::JetBrains { .. } => "jb",
        Location::ITerm { .. } => "iTrm",
        Location::App { .. } => "app",
        Location::Unknown => "-",
    }
}

pub fn location_description(location: &Location) -> String {
    match location {
        Location::Rex { block_id } => format!("Rex block {block_id}"),
        Location::Cmux { workspace_id } => format!("cmux workspace {workspace_id}"),
        Location::Tmux { pane } => format!("tmux pane {pane}"),
        Location::JetBrains { bundle_id } => format!("JetBrains IDE {bundle_id}"),
        Location::ITerm { tty } => format!("iTerm2 {tty}"),
        Location::App { bundle_id } => format!("app {bundle_id}"),
        Location::Unknown => "unknown, cannot jump".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_uses_the_largest_whole_unit() {
        let cases = [
            (0, "0s"),
            (59_999, "59s"),
            (60_000, "1m"),
            (3_599_000, "59m"),
            (3_600_000, "1h"),
            (86_400_000, "1d"),
        ];

        for (elapsed_millis, expected) in cases {
            assert_eq!(
                age(EpochMillis(1_000), EpochMillis(1_000 + elapsed_millis)),
                expected
            );
        }
    }

    #[test]
    fn parent_directories_are_cut_to_their_first_character() {
        let cases = [
            (
                "~/git/collibra/data-access-agent",
                "~/g/c/data-access-agent",
            ),
            ("~/.config/rex", "~/.c/rex"),
            ("/opt/work", "/o/work"),
            ("~", "~"),
        ];

        for (path, expected) in cases {
            assert_eq!(abbreviate_parents(path), expected);
        }
    }

    #[test]
    fn age_from_the_future_is_zero() {
        assert_eq!(age(EpochMillis(5_000), EpochMillis(1_000)), "0s");
    }

    #[test]
    fn tail_truncate_keeps_the_end_and_shifts_highlights() {
        let (shown, highlights) = tail_truncate("~/git/rmennes/flock", &[0, 14, 15], 8);

        assert_eq!(shown, "…s/flock");
        assert_eq!(highlights, [3, 4]);
    }

    #[test]
    fn tail_truncate_leaves_short_text_alone() {
        let (shown, highlights) = tail_truncate("~/flock", &[2], 7);

        assert_eq!(shown, "~/flock");
        assert_eq!(highlights, [2]);
    }
}
