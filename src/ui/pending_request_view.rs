//! What a session waits on, for the detail panel and the footer.

use std::path::Path;

use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use super::format;
use crate::model::{Attention, EpochMillis, Session};
use crate::pending_request::{
    LineChanges, PendingRequest, PendingRequests, RequestDetail, RequestOrigin, tool_label,
};

const BODY_INDENT: &str = "  ";
const OPTION_MARKER: &str = "- ";
const UNREADABLE_NOTE: &str = "can't read request";
const PLAN_HINT: &str = "tab opens the whole plan";
const PLAN_BORDER_WIDTH: usize = 4;
const PLAN_TEXT_MISSING_NOTE: &str = "plan text unavailable";

enum Waiting<'a> {
    Request(&'a PendingRequest),
    Note(String),
}

/// A session needing an answer only shows a tool call that is a question; any other pending
/// call is not what its dialog asks, so the reason Claude Code reported stands alone.
fn waiting_on(session: &Session) -> Option<Waiting<'_>> {
    match session.attention {
        Attention::NeedsPermission if !session.agent.has_transcript() => {
            Some(Waiting::Note(unreadable_request_note(session)))
        }
        Attention::NeedsPermission => Some(match &session.pending_requests {
            PendingRequests::One(request) => Waiting::Request(request),
            PendingRequests::Several { count } => {
                Waiting::Note(format!("{count} pending, can't tell which needs approval"))
            }
            PendingRequests::None => Waiting::Note(UNREADABLE_NOTE.to_owned()),
        }),
        Attention::NeedsPlan => Some(
            match session
                .pending_requests
                .single()
                .filter(|request| request.is_plan())
            {
                Some(request) => Waiting::Request(request),
                None => Waiting::Note(UNREADABLE_NOTE.to_owned()),
            },
        ),
        Attention::NeedsAnswer => Some(
            match session
                .pending_requests
                .single()
                .filter(|request| matches!(request.detail, RequestDetail::Question { .. }))
            {
                Some(request) => Waiting::Request(request),
                None => Waiting::Note(
                    session
                        .waiting_reason
                        .clone()
                        .unwrap_or_else(|| UNREADABLE_NOTE.to_owned()),
                ),
            },
        ),
        _ => None,
    }
}

fn unreadable_request_note(session: &Session) -> String {
    let unavailable = "request detail is not available";
    match &session.waiting_reason {
        Some(reason) => format!("{reason} · {unavailable}"),
        None => unavailable.to_owned(),
    }
}

/// The block that leads the detail panel of a session waiting on the user. Each body is cut
/// to `max_body_lines`, so a long command cannot push the rest of the panel out of view.
pub(super) fn block_lines(
    session: &Session,
    now: EpochMillis,
    width: u16,
    max_body_lines: usize,
) -> Vec<Line<'static>> {
    let Some(waiting) = waiting_on(session) else {
        return Vec::new();
    };
    if let Waiting::Request(request) = &waiting
        && request.is_plan()
    {
        let title = format!("Plan · ready for review{}", age_suffix(session, now));
        let mut lines = plan_block(&title, &request.detail, width, max_body_lines);
        lines.push(Line::default());
        return lines;
    }
    let body_width = usize::from(width).saturating_sub(BODY_INDENT.len());
    let mut lines = vec![heading(session, now)];
    match waiting {
        Waiting::Request(request) => {
            lines.push(Line::from(vec![
                BODY_INDENT.into(),
                tool_label(&request.tool_name).bold(),
                format!(" · {}", origin_label(&request.origin)).dim(),
            ]));
            lines.extend(indented(
                request_body(&request.detail, body_width),
                max_body_lines,
            ));
        }
        Waiting::Note(note) => {
            let wrapped = hard_wrap(&note, body_width).into_iter().map(Line::from);
            lines.extend(indented(wrapped.collect(), max_body_lines));
        }
    }
    lines.push(Line::default());
    lines
}

/// One line for the footer while the detail panel is hidden.
pub(super) fn summary(session: &Session) -> Option<String> {
    let description = match waiting_on(session)? {
        Waiting::Request(request) => match &request.detail {
            RequestDetail::Plan { text } => {
                return Some(format!("plan: {}", flatten(plan_title(text))));
            }
            RequestDetail::PlanUnavailable { reason } => {
                return Some(format!("plan: {}", flatten(reason)));
            }
            _ if request.is_plan() => return Some(format!("plan: {PLAN_TEXT_MISSING_NOTE}")),
            _ => request_summary(request),
        },
        Waiting::Note(note) => note,
    };
    Some(format!("waiting: {}", flatten(&description)))
}

fn heading(session: &Session, now: EpochMillis) -> Line<'static> {
    let subject = match session.attention {
        Attention::NeedsPermission => "Waiting for approval",
        Attention::NeedsPlan => "Plan ready for review",
        _ => "Waiting for an answer",
    };
    Line::from(
        format!("{subject}{}", age_suffix(session, now))
            .yellow()
            .bold(),
    )
}

fn age_suffix(session: &Session, now: EpochMillis) -> String {
    session
        .status_updated_at
        .map(|at| format!(" · {}", format::age(at, now)))
        .unwrap_or_default()
}

fn origin_label(origin: &RequestOrigin) -> String {
    match origin {
        RequestOrigin::MainThread => "main thread".to_owned(),
        RequestOrigin::Subagent { name } => format!("from subagent \"{name}\""),
    }
}

fn request_body(detail: &RequestDetail, width: usize) -> Vec<Line<'static>> {
    match detail {
        RequestDetail::Command { text, cwd } => {
            let mut lines = plain_lines(text, width);
            if let Some(cwd) = cwd {
                let directory = format::home_relative(Path::new(cwd));
                lines.push(Line::from(format!("in {directory}").dim()));
            }
            lines
        }
        RequestDetail::Path { path, changes } => {
            let mut lines = plain_lines(path, width);
            if let Some(changes) = changes {
                lines.push(change_counts(*changes));
            }
            lines
        }
        RequestDetail::Url(text) | RequestDetail::Arguments(text) | RequestDetail::Raw(text) => {
            plain_lines(text, width)
        }
        RequestDetail::Plan { text } => plan_lines(text, width),
        RequestDetail::PlanUnavailable { reason } => plain_lines(reason, width),
        RequestDetail::Question { text, options } => {
            let mut lines = plain_lines(text, width);
            lines.extend(options.iter().flat_map(|option| {
                hard_wrap(option, width.saturating_sub(OPTION_MARKER.len()))
                    .into_iter()
                    .enumerate()
                    .map(|(index, text)| {
                        let marker = if index == 0 { OPTION_MARKER } else { "  " };
                        Line::from(format!("{marker}{text}").dim())
                    })
            }));
            lines
        }
    }
}

fn change_counts(changes: LineChanges) -> Line<'static> {
    Line::from(vec![
        format!("+{}", changes.added).green(),
        " ".into(),
        format!("-{}", changes.removed).red(),
    ])
}

fn plain_lines(text: &str, width: usize) -> Vec<Line<'static>> {
    hard_wrap(text, width).into_iter().map(Line::from).collect()
}

fn plan_lines(text: &str, width: usize) -> Vec<Line<'static>> {
    text.lines()
        .flat_map(|line| match heading_text(line) {
            Some(heading) => hard_wrap(heading, width)
                .into_iter()
                .map(|piece| Line::from(piece.bold()))
                .collect(),
            None => wrapped_plain_line(line, width),
        })
        .collect()
}

fn wrapped_plain_line(line: &str, width: usize) -> Vec<Line<'static>> {
    if line.is_empty() {
        return vec![Line::default()];
    }
    plain_lines(line, width)
}

fn heading_text(line: &str) -> Option<&str> {
    let text = line.trim_start_matches('#');
    let marker_length = line.len() - text.len();
    if marker_length == 0 || marker_length > 6 {
        return None;
    }
    text.strip_prefix(' ').map(str::trim)
}

fn plan_title(text: &str) -> &str {
    text.lines()
        .find_map(heading_text)
        .or_else(|| text.lines().map(str::trim).find(|line| !line.is_empty()))
        .unwrap_or_default()
}

fn cut_with_ellipsis(mut body: Vec<Line<'static>>, max_lines: usize) -> Vec<Line<'static>> {
    let is_cut = body.len() > max_lines;
    body.truncate(max_lines.saturating_sub(usize::from(is_cut)));
    if is_cut {
        body.push(Line::from("…".dim()));
    }
    body
}

fn plan_block(
    title: &str,
    detail: &RequestDetail,
    width: u16,
    max_body_lines: usize,
) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let content_width = width.saturating_sub(PLAN_BORDER_WIDTH).max(1);
    let plan = match detail {
        RequestDetail::Plan { text } => plan_lines(text, content_width),
        RequestDetail::PlanUnavailable { reason } => plain_lines(reason, content_width),
        _ => plain_lines(PLAN_TEXT_MISSING_NOTE, content_width),
    };
    let is_cut = plan.len() > max_body_lines;
    let mut body = cut_with_ellipsis(plan, max_body_lines);
    if is_cut {
        body.push(Line::from(PLAN_HINT.dim()));
    }
    let mut lines = vec![plan_top_border(title, width)];
    lines.extend(body.into_iter().map(|line| plan_row(line, content_width)));
    lines.push(Line::from(format!(
        "╰{}╯",
        "─".repeat(width.saturating_sub(2))
    )));
    lines
}

fn plan_top_border(title: &str, width: usize) -> Line<'static> {
    let fill = width.saturating_sub(title.chars().count() + PLAN_BORDER_WIDTH);
    Line::from(vec![
        "╭ ".into(),
        title.to_owned().yellow().bold(),
        format!(" {}╮", "─".repeat(fill)).into(),
    ])
}

fn plan_row(line: Line<'static>, content_width: usize) -> Line<'static> {
    let padding = " ".repeat(content_width.saturating_sub(line.width()));
    let mut spans: Vec<Span<'static>> = vec!["│ ".into()];
    spans.extend(line.spans);
    spans.push(format!("{padding} │").into());
    Line::from(spans)
}

fn indented(body: Vec<Line<'static>>, max_lines: usize) -> Vec<Line<'static>> {
    cut_with_ellipsis(body, max_lines)
        .into_iter()
        .map(|line| {
            let mut spans: Vec<Span<'static>> = vec![BODY_INDENT.into()];
            spans.extend(line.spans);
            Line::from(spans)
        })
        .collect()
}

/// Cuts at exactly `width` columns, never at word boundaries, so a command is not reflowed.
fn hard_wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    text.lines()
        .flat_map(|line| {
            let mut pieces = Vec::new();
            let mut piece = String::new();
            let mut piece_width = 0;
            for character in line.chars() {
                let character_width = character.width().unwrap_or(0);
                if piece_width + character_width > width {
                    pieces.push(std::mem::take(&mut piece));
                    piece_width = 0;
                }
                piece.push(character);
                piece_width += character_width;
            }
            pieces.push(piece);
            pieces
        })
        .collect()
}

fn request_summary(request: &PendingRequest) -> String {
    let what = match &request.detail {
        RequestDetail::Command { text, .. } => text.clone(),
        RequestDetail::Path { path, changes } => match changes {
            Some(changes) => format!("{path} +{} -{}", changes.added, changes.removed),
            None => path.clone(),
        },
        RequestDetail::Url(text) | RequestDetail::Arguments(text) | RequestDetail::Raw(text) => {
            text.clone()
        }
        RequestDetail::Plan { text } => plan_title(text).to_owned(),
        RequestDetail::PlanUnavailable { reason } => reason.clone(),
        RequestDetail::Question { text, .. } => text.clone(),
    };
    let tool = tool_label(&request.tool_name);
    match &request.origin {
        RequestOrigin::MainThread => format!("{tool} {what}"),
        origin @ RequestOrigin::Subagent { .. } => {
            format!("{tool} {what} · {}", origin_label(origin))
        }
    }
}

fn flatten(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pending_request::PendingRequest;

    const NOW: EpochMillis = EpochMillis(600_000);

    fn bash_request(origin: RequestOrigin) -> PendingRequest {
        PendingRequest {
            tool_use_id: "t1".into(),
            tool_name: "Bash".into(),
            origin,
            detail: RequestDetail::Command {
                text: "cargo test --all-features".into(),
                cwd: Some("/work/app".into()),
            },
            is_truncated: false,
        }
    }

    fn waiting_session(attention: Attention, pending_requests: PendingRequests) -> Session {
        Session {
            attention,
            pending_requests,
            status_updated_at: Some(EpochMillis(480_000)),
            ..Session::default()
        }
    }

    fn text_of(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn a_permission_request_leads_with_age_tool_origin_and_command() {
        let session = waiting_session(
            Attention::NeedsPermission,
            PendingRequests::One(bash_request(RequestOrigin::MainThread)),
        );

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(
            lines,
            [
                "Waiting for approval · 2m",
                "  Bash · main thread",
                "  cargo test --all-features",
                "  in /work/app",
                "",
            ]
        );
    }

    #[test]
    fn a_subagent_request_names_the_subagent() {
        let session = waiting_session(
            Attention::NeedsPermission,
            PendingRequests::One(bash_request(RequestOrigin::Subagent {
                name: "explorer".into(),
            })),
        );

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(lines[1], "  Bash · from subagent \"explorer\"");
    }

    #[test]
    fn several_candidates_are_reported_instead_of_guessed() {
        let session = waiting_session(
            Attention::NeedsPermission,
            PendingRequests::Several { count: 3 },
        );

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(lines[1], "  3 pending, can't tell which needs approval");
    }

    #[test]
    fn a_permission_prompt_without_a_readable_call_says_so() {
        let session = waiting_session(Attention::NeedsPermission, PendingRequests::None);

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(lines[1], "  can't read request");
    }

    #[test]
    fn an_answer_without_a_question_call_shows_the_reported_reason_verbatim() {
        let mut session = waiting_session(
            Attention::NeedsAnswer,
            PendingRequests::One(bash_request(RequestOrigin::MainThread)),
        );
        session.waiting_reason = Some("dialog open".into());
        session.last_answer = Some("Shall I proceed?".into());

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(lines[0], "Waiting for an answer · 2m");
        assert_eq!(lines[1], "  dialog open");
        assert!(!lines.iter().any(|line| line.contains("proceed")));
    }

    #[test]
    fn a_question_call_shows_the_question_and_its_options() {
        let question = PendingRequest {
            tool_name: "AskUserQuestion".into(),
            detail: RequestDetail::Question {
                text: "Which budget?".into(),
                options: vec!["Per request".into(), "Per run".into()],
            },
            ..bash_request(RequestOrigin::MainThread)
        };
        let session = waiting_session(Attention::NeedsAnswer, PendingRequests::One(question));

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(
            lines[1..5],
            [
                "  AskUserQuestion · main thread",
                "  Which budget?",
                "  - Per request",
                "  - Per run"
            ]
        );
    }

    #[test]
    fn edit_requests_show_the_path_and_change_counts() {
        let edit = PendingRequest {
            tool_name: "Edit".into(),
            detail: RequestDetail::Path {
                path: "src/main.rs".into(),
                changes: Some(LineChanges {
                    added: 12,
                    removed: 3,
                }),
            },
            ..bash_request(RequestOrigin::MainThread)
        };
        let session = waiting_session(Attention::NeedsPermission, PendingRequests::One(edit));

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(lines[2..4], ["  src/main.rs", "  +12 -3"]);
    }

    #[test]
    fn long_commands_wrap_to_the_width() {
        let long = PendingRequest {
            detail: RequestDetail::Command {
                text: "abcdefghij".into(),
                cwd: None,
            },
            ..bash_request(RequestOrigin::MainThread)
        };
        let session = waiting_session(Attention::NeedsPermission, PendingRequests::One(long));

        let lines = text_of(&block_lines(&session, NOW, 7, 8));

        assert_eq!(lines[2..4], ["  abcde", "  fghij"]);
    }

    #[test]
    fn long_commands_wrap_by_display_width() {
        let wide = PendingRequest {
            detail: RequestDetail::Command {
                text: "日本語日".into(),
                cwd: None,
            },
            ..bash_request(RequestOrigin::MainThread)
        };
        let session = waiting_session(Attention::NeedsPermission, PendingRequests::One(wide));

        let lines = text_of(&block_lines(&session, NOW, 6, 8));

        assert_eq!(lines[2..4], ["  日本", "  語日"]);
    }

    #[test]
    fn a_body_over_the_line_limit_is_cut_with_an_ellipsis() {
        let long = PendingRequest {
            detail: RequestDetail::Command {
                text: "a\nb\nc\nd".into(),
                cwd: None,
            },
            ..bash_request(RequestOrigin::MainThread)
        };
        let session = waiting_session(Attention::NeedsPermission, PendingRequests::One(long));

        let lines = text_of(&block_lines(&session, NOW, 60, 3));

        assert_eq!(lines[2..5], ["  a", "  b", "  …"]);
    }

    #[test]
    fn sessions_not_waiting_on_the_user_have_no_block() {
        let session = waiting_session(
            Attention::Working,
            PendingRequests::One(bash_request(RequestOrigin::MainThread)),
        );

        assert!(block_lines(&session, NOW, 60, 8).is_empty());
        assert_eq!(summary(&session), None);
    }

    #[test]
    fn the_summary_is_one_line() {
        let mut request = bash_request(RequestOrigin::Subagent {
            name: "explorer".into(),
        });
        request.detail = RequestDetail::Command {
            text: "cargo test\n  --all".into(),
            cwd: None,
        };
        let session = waiting_session(Attention::NeedsPermission, PendingRequests::One(request));

        assert_eq!(
            summary(&session).as_deref(),
            Some("waiting: Bash cargo test --all · from subagent \"explorer\"")
        );
    }

    fn plan_session(text: &str) -> Session {
        let plan = PendingRequest {
            tool_name: "ExitPlanMode".into(),
            detail: RequestDetail::Plan { text: text.into() },
            ..bash_request(RequestOrigin::MainThread)
        };
        waiting_session(Attention::NeedsPlan, PendingRequests::One(plan))
    }

    #[test]
    fn a_plan_is_a_titled_bordered_block_without_a_tool_line() {
        let session = plan_session("# Add limits\n\n- first step\n- second step");

        let lines = text_of(&block_lines(&session, NOW, 32, 8));

        assert_eq!(
            lines,
            [
                "╭ Plan · ready for review · 2m ╮",
                "│ Add limits                   │",
                "│                              │",
                "│ - first step                 │",
                "│ - second step                │",
                "╰──────────────────────────────╯",
                "",
            ]
        );
    }

    #[test]
    fn a_plan_cut_at_the_panel_limit_points_to_the_full_view() {
        let session = plan_session("a\nb\nc\nd");

        let lines = text_of(&block_lines(&session, NOW, 40, 3));

        assert_eq!(lines[1..5].concat().matches('│').count(), 8);
        assert!(lines[1].contains(" a "));
        assert!(lines[3].contains('…'));
        assert!(lines[4].contains("tab opens the whole plan"));
    }

    #[test]
    fn a_plan_that_fits_has_no_hint() {
        let session = plan_session("a\nb");

        let lines = text_of(&block_lines(&session, NOW, 40, 8));

        assert!(!lines.iter().any(|line| line.contains("tab opens")));
    }

    #[test]
    fn plan_headings_are_bold_and_bullets_are_not() {
        let session = plan_session("## Steps\n- one");

        let lines = block_lines(&session, NOW, 60, 8);

        let is_bold = |line: &Line| {
            line.spans.iter().any(|span| {
                span.style
                    .add_modifier
                    .contains(ratatui::style::Modifier::BOLD)
            })
        };
        assert!(is_bold(&lines[1]));
        assert!(!is_bold(&lines[2]));
    }

    #[test]
    fn a_hash_without_a_following_space_is_not_a_heading() {
        let session = plan_session("#hashtag");

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert!(lines[1].starts_with("│ #hashtag"), "{lines:?}");
    }

    #[test]
    fn a_plan_state_without_a_readable_plan_says_so() {
        let session = waiting_session(Attention::NeedsPlan, PendingRequests::None);

        let lines = text_of(&block_lines(&session, NOW, 60, 8));

        assert_eq!(lines[0], "Plan ready for review · 2m");
        assert_eq!(lines[1], "  can't read request");
    }

    #[test]
    fn the_plan_summary_names_the_first_heading() {
        let session = plan_session("Intro text\n\n## Rate limiting\n- step");

        assert_eq!(summary(&session).as_deref(), Some("plan: Rate limiting"));
    }

    #[test]
    fn the_plan_summary_falls_back_to_the_first_line() {
        let session = plan_session("\n  Just do it\nthen test");

        assert_eq!(summary(&session).as_deref(), Some("plan: Just do it"));
    }

    fn plan_session_with(detail: RequestDetail) -> Session {
        let plan = PendingRequest {
            tool_name: "ExitPlanMode".into(),
            detail,
            ..bash_request(RequestOrigin::MainThread)
        };
        waiting_session(Attention::NeedsPlan, PendingRequests::One(plan))
    }

    #[test]
    fn a_plan_whose_file_cannot_be_read_says_so_inside_the_block() {
        let session = plan_session_with(RequestDetail::PlanUnavailable {
            reason: "plan file can't be read: /p/swan.md".into(),
        });

        let lines = text_of(&block_lines(&session, NOW, 50, 8));

        assert_eq!(
            lines[1],
            "│ plan file can't be read: /p/swan.md            │"
        );
        assert_eq!(
            summary(&session).as_deref(),
            Some("plan: plan file can't be read: /p/swan.md")
        );
    }

    #[test]
    fn a_plan_call_with_no_captured_text_says_the_text_is_unavailable() {
        let session = plan_session_with(RequestDetail::Raw("{}".into()));

        let lines = text_of(&block_lines(&session, NOW, 40, 8));

        assert!(lines[1].starts_with("│ plan text unavailable"), "{lines:?}");
    }
}
