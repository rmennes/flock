use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::EpochMillis;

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
    relative_to(path, dirs::home_dir().as_deref())
}

fn relative_to(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(inside_home) if inside_home.as_os_str().is_empty() => "~".to_owned(),
        Some(inside_home) => format!("~/{}", inside_home.display()),
        None => path.display().to_string(),
    }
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
    fn paths_under_home_start_with_a_tilde() {
        let home = Path::new("/Users/dev");

        assert_eq!(
            relative_to(Path::new("/Users/dev/git/flock"), Some(home)),
            "~/git/flock"
        );
        assert_eq!(relative_to(Path::new("/Users/dev"), Some(home)), "~");
        assert_eq!(relative_to(Path::new("/opt/work"), Some(home)), "/opt/work");
    }
}
