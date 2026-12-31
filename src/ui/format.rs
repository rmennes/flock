use std::path::Path;

use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::SortDirection;
use crate::jump;
use crate::model::{Agent, EpochMillis, Location, Session};
use crate::provider::claude::base_model_id;
use crate::search;

const ELLIPSIS: char = '…';
const ELLIPSIS_WIDTH: usize = 1;
const TAB_AS_SPACES: &str = "    ";
const CLAUDE_MODEL_PREFIX: &str = "claude-";
/// Shown where a value is unknown or not recorded yet.
pub(super) const MISSING: &str = "-";
/// Costs are estimates at API list prices, never a bill.
pub(super) const COST_PREFIX: &str = "≈$";
/// Marks a value lek assumed because it cannot see the real one.
pub(super) const ESTIMATE_MARKER: &str = "~";

/// Token counts the way abtop prints them: `950`, `4.2k`, `340k`, `1.2M`.
pub(super) fn compact_count(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..10_000 => format!("{:.1}k", count as f64 / 1e3),
        10_000..1_000_000 => format!("{}k", count / 1_000),
        1_000_000..10_000_000 => format!("{:.1}M", count as f64 / 1e6),
        10_000_000..1_000_000_000 => format!("{}M", count / 1_000_000),
        _ => format!("{:.1}B", count as f64 / 1e9),
    }
}

/// Dollars with three significant digits at most, so the column stays narrow.
pub(super) fn cost_amount(usd: f64) -> String {
    if usd < 10.0 {
        return format!("{usd:.2}");
    }
    if usd < 100.0 {
        return format!("{usd:.1}");
    }
    format!("{usd:.0}")
}

pub(super) fn cost_or_missing(usd: Option<f64>) -> String {
    usd.map_or_else(|| MISSING.to_owned(), cost_amount)
}

pub(super) fn tokens_or_missing(tokens: Option<u64>) -> String {
    tokens.map_or_else(|| MISSING.to_owned(), compact_count)
}

pub(super) fn age_or_missing(since: Option<EpochMillis>, now: EpochMillis) -> String {
    since.map_or_else(|| MISSING.to_owned(), |since| age(since, now))
}

/// The sum of the costs that are known, or `None` when no session has one.
pub(super) fn total_known_cost(sessions: &[&Session]) -> Option<f64> {
    sessions
        .iter()
        .filter_map(|session| session.estimated_cost_usd)
        .reduce(|sum, cost| sum + cost)
}

/// `1 session`, `2 sessions`.
pub(super) fn count_noun(count: usize, singular_noun: &str) -> String {
    let plural_suffix = if count == 1 { "" } else { "s" };
    format!("{count} {singular_noun}{plural_suffix}")
}

pub(super) fn need_you_span(count: usize) -> Span<'static> {
    let text = format!("{count} need you");
    if count > 0 {
        text.bold().red()
    } else {
        text.dim()
    }
}

pub(super) fn estimate_marker(is_estimate: bool) -> &'static str {
    if is_estimate { ESTIMATE_MARKER } else { "" }
}

pub(super) fn percent(value: f64) -> String {
    format!("{value:.0}%")
}

pub(super) fn percent_or_missing(value: Option<f64>) -> String {
    value.map_or_else(|| MISSING.to_owned(), percent)
}

pub(super) fn sort_arrow(direction: SortDirection) -> char {
    match direction {
        SortDirection::Ascending => '▲',
        SortDirection::Descending => '▼',
    }
}

/// Word-wraps `text` to `width` columns, keeping its line breaks and each line's
/// indentation. Words wider than a line are split.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.replace('\t', TAB_AS_SPACES).lines() {
        wrap_paragraph(paragraph, width, &mut lines);
    }
    lines
}

/// Word-wraps `text` to `width` columns after `prefix`, indenting the continuation lines to
/// the prefix's width.
pub(super) fn hanging_indent_lines(
    prefix: Span<'static>,
    text: &str,
    width: usize,
) -> Vec<Line<'static>> {
    let hanging_indent = " ".repeat(prefix.width());
    let mut prefix = Some(prefix);
    wrap(text, width)
        .into_iter()
        .map(|line| {
            let lead = prefix
                .take()
                .unwrap_or_else(|| Span::raw(hanging_indent.clone()));
            Line::from(vec![lead, line.into()])
        })
        .collect()
}

/// Cuts `text` to `width` columns, ending in `…` when anything was left out.
pub(super) fn truncate_to_width(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut shortened = String::new();
    let mut used_width = 0;
    for character in text.chars() {
        let character_width = character.width().unwrap_or(0);
        if used_width + character_width + ELLIPSIS_WIDTH > width {
            break;
        }
        shortened.push(character);
        used_width += character_width;
    }
    shortened.truncate(shortened.trim_end().len());
    shortened.push(ELLIPSIS);
    shortened
}

fn wrap_paragraph(paragraph: &str, width: usize, lines: &mut Vec<String>) {
    let indent_length = paragraph.len() - paragraph.trim_start().len();
    let mut line = paragraph[..indent_length].to_owned();
    let mut has_words = false;
    for word in paragraph.split_whitespace() {
        let separator = if has_words { " " } else { "" };
        if line.width() + separator.len() + word.width() <= width {
            line.push_str(separator);
            line.push_str(word);
            has_words = true;
            continue;
        }
        if has_words {
            lines.push(std::mem::take(&mut line));
        }
        line = split_long_word(word, width, lines);
        has_words = true;
    }
    lines.push(line);
}

/// Pushes the full-width pieces of `word` and returns the rest to continue the line with.
fn split_long_word(word: &str, width: usize, lines: &mut Vec<String>) -> String {
    let mut piece = String::new();
    for character in word.chars() {
        if piece.width() + character.width().unwrap_or(0) > width {
            lines.push(std::mem::take(&mut piece));
        }
        piece.push(character);
    }
    piece
}

/// Compact elapsed time such as `42s`, `5m`, `3h` or `2d`.
pub(super) fn age(since: EpochMillis, now: EpochMillis) -> String {
    let seconds = now.0.saturating_sub(since.0) / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3_600 => format!("{}m", seconds / 60),
        3_600..86_400 => format!("{}h", seconds / 3_600),
        _ => format!("{}d", seconds / 86_400),
    }
}

pub(super) fn home_relative(path: &Path) -> String {
    search::display_cwd(path, dirs::home_dir().as_deref())
}

/// Home-relative path with every parent directory cut to its first character, the way fish
/// prompts do: `~/g/c/data-access-agent`. Keeps the project name visible in narrow columns.
pub(super) fn abbreviated_directory(path: &Path) -> String {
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
pub(super) fn tail_truncate(
    text: &str,
    char_indices: &[u32],
    max_chars: usize,
) -> (String, Vec<u32>) {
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

pub(super) fn agent_tag(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "cc",
        Agent::OpenCode => "oc",
    }
}

/// `None` when no session has recorded tokens, which is not the same as zero.
pub(super) fn total_known_tokens(sessions: &[&Session]) -> Option<u64> {
    sessions
        .iter()
        .filter_map(|session| session.known_total_tokens())
        .reduce(|sum, tokens| sum + tokens)
}

pub(super) fn location_tag(location: &Location, width: usize) -> String {
    match location {
        Location::Rex { .. } => "rex".to_owned(),
        Location::Cmux { .. } => "cmux".to_owned(),
        Location::Tmux { .. } => "tmux".to_owned(),
        Location::Zellij { .. } => "zj".to_owned(),
        Location::JetBrains { .. } => "jb".to_owned(),
        Location::VsCode { bundle_id } => truncate_to_width(jump::editor_name(bundle_id), width),
        Location::ITerm { .. } => "iTrm".to_owned(),
        Location::Ghostty { .. } => "ghst".to_owned(),
        Location::Kitty { .. } => "kitty".to_owned(),
        Location::WezTerm { .. } => "wez".to_owned(),
        Location::App {
            name: Some(name), ..
        } => truncate_to_width(name, width),
        Location::App { name: None, .. } => "app".to_owned(),
        Location::Ambiguous { .. } => "unclear".to_owned(),
        Location::Unknown => "-".to_owned(),
    }
}

/// `claude-opus-4-5-20251101` reads `opus 4.5`; an id of another shape only loses its
/// `claude-` prefix and snapshot date.
pub(super) fn model_label(model: &str) -> String {
    let base_id = base_model_id(model);
    let short_id = base_id.strip_prefix(CLAUDE_MODEL_PREFIX).unwrap_or(base_id);
    match short_id.split_once('-') {
        Some((family, version)) if is_dashed_version(version) => {
            format!("{family} {}", version.replace('-', "."))
        }
        _ => short_id.to_owned(),
    }
}

fn is_dashed_version(version: &str) -> bool {
    version
        .split('-')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

pub(super) fn location_description(location: &Location) -> String {
    match location {
        Location::Rex { block_id } => format!("Rex block {block_id}"),
        Location::Cmux { workspace_id } => format!("cmux workspace {workspace_id}"),
        Location::Tmux { pane } => format!("tmux pane {pane}"),
        Location::Zellij {
            session, pane_id, ..
        } => format!("Zellij session {session}, pane {pane_id}"),
        Location::JetBrains { bundle_id } => format!("JetBrains IDE {bundle_id}"),
        Location::VsCode { bundle_id } => {
            format!("{} ({bundle_id})", jump::editor_name(bundle_id))
        }
        Location::ITerm { tty } => format!("iTerm2 {tty}"),
        Location::Ghostty { tty } => format!("Ghostty {tty}"),
        Location::Kitty { window_id, .. } => format!("kitty window {window_id}"),
        Location::WezTerm { pane_id, .. } => format!("WezTerm pane {pane_id}"),
        Location::App {
            bundle_id,
            name: Some(name),
        } => format!("{name} ({bundle_id})"),
        Location::App {
            bundle_id,
            name: None,
        } => format!("app {bundle_id}"),
        Location::Ambiguous { window_count: 1 } => {
            "can't tell whether the window here runs this session, cannot jump".to_owned()
        }
        Location::Ambiguous { window_count } => {
            format!("can't tell which of {window_count} windows, cannot jump")
        }
        Location::Unknown => "unknown, cannot jump".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_locations_show_the_editor_name_instead_of_its_bundle_id() {
        let cases = [
            ("com.microsoft.VSCode", "VS Code"),
            ("com.microsoft.VSCodeInsiders", "VS Code Insiders"),
            ("com.todesktop.230313mzl4w4u92", "Cursor"),
        ];

        for (bundle_id, editor_name) in cases {
            let location = Location::VsCode {
                bundle_id: bundle_id.to_owned(),
            };

            assert_eq!(location_tag(&location, 20), editor_name);
            assert_eq!(
                location_description(&location),
                format!("{editor_name} ({bundle_id})")
            );
        }
    }

    #[test]
    fn an_editor_name_is_cut_to_the_host_column() {
        let location = Location::VsCode {
            bundle_id: "com.microsoft.VSCodeInsiders".into(),
        };

        assert_eq!(location_tag(&location, 8), "VS Code…");
    }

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
            ("~/git/acme/data-access-agent", "~/g/a/data-access-agent"),
            ("~/.config/rex", "~/.c/rex"),
            ("/opt/work", "/o/work"),
            ("~", "~"),
        ];

        for (path, expected) in cases {
            assert_eq!(abbreviate_parents(path), expected);
        }
    }

    #[test]
    fn model_ids_read_as_family_and_version() {
        let cases = [
            ("claude-opus-4-5-20251101", "opus 4.5"),
            ("claude-sonnet-4-5", "sonnet 4.5"),
            ("claude-haiku-4-5[1m]", "haiku 4.5"),
            ("claude-opus-5", "opus 5"),
        ];

        for (model, expected) in cases {
            assert_eq!(model_label(model), expected);
        }
    }

    #[test]
    fn unknown_model_ids_lose_only_the_prefix_and_date() {
        let cases = [
            ("claude-3-5-sonnet-20241022", "3-5-sonnet"),
            ("<synthetic>", "<synthetic>"),
            ("gpt-5-codex", "gpt-5-codex"),
        ];

        for (model, expected) in cases {
            assert_eq!(model_label(model), expected);
        }
    }

    #[test]
    fn age_from_the_future_is_zero() {
        assert_eq!(age(EpochMillis(5_000), EpochMillis(1_000)), "0s");
    }

    #[test]
    fn tail_truncate_keeps_the_end_and_shifts_highlights() {
        let (shown, highlights) = tail_truncate("~/git/rmennes/lek", &[0, 14, 15], 6);

        assert_eq!(shown, "…s/lek");
        assert_eq!(highlights, [3, 4]);
    }

    #[test]
    fn compact_count_keeps_about_two_significant_digits() {
        let cases = [
            (950, "950"),
            (4_210, "4.2k"),
            (340_123, "340k"),
            (1_213_000, "1.2M"),
            (12_870_000, "12M"),
            (2_500_000_000, "2.5B"),
        ];

        for (count, expected) in cases {
            assert_eq!(compact_count(count), expected);
        }
    }

    #[test]
    fn cost_amount_narrows_as_the_amount_grows() {
        assert_eq!(cost_amount(0.4219), "0.42");
        assert_eq!(cost_amount(12.34), "12.3");
        assert_eq!(cost_amount(431.7), "432");
    }

    #[test]
    fn wrap_breaks_between_words_and_keeps_line_breaks() {
        let lines = wrap("the quick brown fox\n\n  jumps over", 10);

        assert_eq!(lines, ["the quick", "brown fox", "", "  jumps", "over"]);
    }

    #[test]
    fn wrap_splits_words_longer_than_a_line() {
        let lines = wrap("see https://example.com/abc", 8);

        assert_eq!(lines, ["see", "https://", "example.", "com/abc"]);
    }

    fn app_location(name: Option<&str>) -> Location {
        Location::App {
            bundle_id: "com.example.ocra".into(),
            name: name.map(Into::into),
        }
    }

    #[test]
    fn location_tag_of_a_named_app_is_its_name() {
        assert_eq!(location_tag(&app_location(Some("Ocra")), 8), "Ocra");
    }

    #[test]
    fn location_tag_truncates_a_long_app_name() {
        assert_eq!(
            location_tag(&app_location(Some("Long Application")), 8),
            "Long Ap…"
        );
    }

    #[test]
    fn location_tag_of_an_unnamed_app_is_generic() {
        assert_eq!(location_tag(&app_location(None), 8), "app");
    }

    #[test]
    fn location_description_of_a_named_app_includes_the_bundle_id() {
        assert_eq!(
            location_description(&app_location(Some("Ocra"))),
            "Ocra (com.example.ocra)"
        );
    }

    #[test]
    fn truncate_to_width_marks_the_cut_with_an_ellipsis() {
        assert_eq!(truncate_to_width("one two three", 9), "one two…");
    }

    #[test]
    fn truncate_to_width_counts_wide_characters_as_two_columns() {
        assert_eq!(truncate_to_width("日本語のテキスト", 7), "日本語…");
    }

    #[test]
    fn truncate_to_width_leaves_fitting_text_alone() {
        assert_eq!(truncate_to_width("one two", 7), "one two");
    }

    #[test]
    fn tail_truncate_leaves_short_text_alone() {
        let (shown, highlights) = tail_truncate("~/lek", &[2], 7);

        assert_eq!(shown, "~/lek");
        assert_eq!(highlights, [2]);
    }
}
