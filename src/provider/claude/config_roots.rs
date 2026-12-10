use std::io;
use std::path::{Path, PathBuf};

/// Every Claude Code config directory that may hold session files: `~/.claude`, any
/// `~/.claude-*` profile directory with a `sessions/` folder, and `$CLAUDE_CONFIG_DIR`.
pub(crate) fn discover_config_roots(
    home: Option<&Path>,
    config_dir_override: Option<&Path>,
) -> io::Result<Vec<PathBuf>> {
    let mut roots = Vec::new();
    if let Some(home) = home {
        roots.push(home.join(".claude"));
        roots.extend(profile_roots(home)?);
    }
    if let Some(override_root) = config_dir_override
        && !roots.iter().any(|root| root == override_root)
    {
        roots.push(override_root.to_path_buf());
    }
    Ok(roots)
}

fn profile_roots(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut profiles = Vec::new();
    for entry in std::fs::read_dir(home)? {
        let entry = entry?;
        let is_profile_name = entry.file_name().to_string_lossy().starts_with(".claude-");
        if is_profile_name && entry.path().join("sessions").is_dir() {
            profiles.push(entry.path());
        }
    }
    profiles.sort();
    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_default_root_profiles_with_sessions_and_the_override() {
        let home = tempfile::tempdir().expect("temp home");
        std::fs::create_dir_all(home.path().join(".claude-work/sessions")).expect("profile");
        std::fs::create_dir_all(home.path().join(".claude-empty")).expect("bare profile");
        let override_root = PathBuf::from("/opt/claude-config");

        let roots = discover_config_roots(Some(home.path()), Some(&override_root)).expect("roots");

        assert_eq!(
            roots,
            vec![
                home.path().join(".claude"),
                home.path().join(".claude-work"),
                override_root,
            ]
        );
    }

    #[test]
    fn override_equal_to_the_default_root_is_listed_once() {
        let home = tempfile::tempdir().expect("temp home");
        let default_root = home.path().join(".claude");

        let roots = discover_config_roots(Some(home.path()), Some(&default_root)).expect("roots");

        assert_eq!(roots, vec![default_root]);
    }
}
