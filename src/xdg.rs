use std::ffi::OsString;
use std::path::PathBuf;

/// `flock`'s directory under an XDG base directory. The environment value counts only when
/// absolute, as the XDG base directory spec requires; otherwise `default_under_home` applies.
pub(crate) fn flock_directory(
    xdg_home: Option<OsString>,
    home: Option<PathBuf>,
    default_under_home: &[&str],
) -> Option<PathBuf> {
    let base = xdg_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.map(|home| {
                default_under_home
                    .iter()
                    .fold(home, |dir, part| dir.join(part))
            })
        })?;
    Some(base.join("flock"))
}
