//! Finds the text of a plan that `ExitPlanMode` hands over without carrying it. Recent
//! Claude Code versions write the plan to a file and call the tool with an empty input.

use std::io::Read;
use std::path::{Component, Path};

use super::capped_text::CappedText;
use super::request_capture::PLAN_MAX_BYTES;
use crate::pending_request::{PendingRequest, PendingRequests, RequestDetail};

/// Whether a path a tool wrote to looks like one of Claude Code's plan files. Only a hint for
/// remembering the latest plan path; reading is gated by [`read_plan_file`].
pub(super) fn looks_like_plan_file(path: &str) -> bool {
    let plans_directory = Path::new(path).parent();
    let config_directory = plans_directory.and_then(Path::parent);
    let file_name = |directory: Option<&Path>| {
        directory
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    file_name(plans_directory) == "plans" && file_name(config_directory).starts_with(".claude")
}

/// Fills in the text of every plan request that arrived without one, from `plan_path` as it
/// is on disk now.
pub(super) fn resolve_plan_requests(
    mut candidates: Vec<PendingRequest>,
    plan_path: Option<&str>,
    config_root: &Path,
) -> PendingRequests {
    for request in candidates.iter_mut().filter(|request| request.is_plan()) {
        if matches!(request.detail, RequestDetail::Plan { .. }) {
            continue;
        }
        match read_plan_file(plan_path, config_root) {
            Ok((text, is_truncated)) => {
                request.detail = RequestDetail::Plan { text };
                request.is_truncated = is_truncated;
            }
            Err(reason) => request.detail = RequestDetail::PlanUnavailable { reason },
        }
    }
    PendingRequests::from_candidates(candidates)
}

/// Reads only files directly inside `<config_root>/plans`, after resolving links, so a path
/// named in a transcript can never make flock read anything else.
fn read_plan_file(plan_path: Option<&str>, config_root: &Path) -> Result<(String, bool), String> {
    let Some(plan_path) = plan_path else {
        return Err("no plan file in the transcript".to_owned());
    };
    let path = Path::new(plan_path);
    if !is_plain_absolute(path) || path.parent() != Some(&config_root.join("plans")) {
        return Err(format!("not a plan file: {plan_path}"));
    }
    let unreadable = |_| format!("plan file can't be read: {plan_path}");
    let resolved = path.canonicalize().map_err(unreadable)?;
    let plans_directory = config_root
        .join("plans")
        .canonicalize()
        .map_err(unreadable)?;
    if resolved.parent() != Some(&plans_directory) {
        return Err(format!("not a plan file: {plan_path}"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&resolved)
        .and_then(|file| file.take(PLAN_MAX_BYTES as u64 + 4).read_to_end(&mut bytes))
        .map_err(unreadable)?;
    let mut capped = CappedText::new(PLAN_MAX_BYTES);
    capped.push_str(&String::from_utf8_lossy(&bytes));
    Ok((capped.as_str().to_owned(), capped.is_truncated()))
}

fn is_plain_absolute(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|component| !matches!(component, Component::ParentDir | Component::CurDir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_in_a_claude_plans_directory_look_like_plan_files() {
        assert!(looks_like_plan_file("/home/dev/.claude/plans/swan.md"));
        assert!(looks_like_plan_file("/home/dev/.claude-work/plans/swan.md"));
        assert!(!looks_like_plan_file(
            "/home/dev/project/docs/plans/swan.md"
        ));
        assert!(!looks_like_plan_file("/home/dev/.claude/settings.json"));
    }

    #[test]
    fn a_plan_over_the_cap_is_cut_and_flagged() {
        let root = tempfile::tempdir().expect("config root");
        std::fs::create_dir(root.path().join("plans")).expect("plans dir");
        let path = root.path().join("plans/big.md");
        std::fs::write(&path, "x".repeat(PLAN_MAX_BYTES * 2)).expect("write plan");

        let (text, is_truncated) =
            read_plan_file(path.to_str(), root.path()).expect("readable plan");

        assert!(text.len() <= PLAN_MAX_BYTES);
        assert!(is_truncated);
    }

    #[test]
    fn a_link_out_of_the_plans_directory_is_not_followed() {
        let root = tempfile::tempdir().expect("config root");
        std::fs::create_dir(root.path().join("plans")).expect("plans dir");
        let secret = root.path().join("secret.md");
        std::fs::write(&secret, "private").expect("write secret");
        let link = root.path().join("plans/link.md");
        std::os::unix::fs::symlink(&secret, &link).expect("symlink");

        let result = read_plan_file(link.to_str(), root.path());

        assert_eq!(result, Err(format!("not a plan file: {}", link.display())));
    }

    #[test]
    fn a_path_with_parent_components_is_not_a_plan_file() {
        let root = tempfile::tempdir().expect("config root");
        let sneaky = format!("{}/plans/../secret.md", root.path().display());

        assert_eq!(
            read_plan_file(Some(&sneaky), root.path()),
            Err(format!("not a plan file: {sneaky}"))
        );
    }

    #[test]
    fn no_path_in_the_transcript_is_reported() {
        let root = tempfile::tempdir().expect("config root");

        assert_eq!(
            read_plan_file(None, root.path()),
            Err("no plan file in the transcript".to_owned())
        );
    }
}
