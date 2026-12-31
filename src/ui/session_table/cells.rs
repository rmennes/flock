use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Cell;

use super::super::attention::{attention_colour, state_label};
use super::super::format::{self, MISSING};
use super::super::{charts, theme};
use crate::app::{App, Column, Fold, SessionRow, ViewMode};
use crate::model::{EpochMillis, Session, Subagent, TokenUsage};
use crate::search::{self, Field, SessionMatch};

pub(super) const FOLDED_MARKER: &str = "▸ ";
pub(super) const EXPANDED_MARKER: &str = "▾ ";
/// Keeps leaf names aligned with the names after a fold marker.
pub(super) const NO_MARKER: &str = "  ";
pub(super) const PINNED_MARKER: &str = "★ ";
pub(super) const SUMMARY_SEPARATOR: &str = " · ";
pub(super) const SAME_MODEL_AS_SESSION: &str = "″";
pub(super) const WORKTREE_MARKER: &str = " [WT]";

/// ratatui's `Table` skips a `Cell::default()`, shifting the cells after it one column left.
pub(super) fn empty_cell() -> Cell<'static> {
    Cell::from("")
}

pub(super) fn aligned_cell(column: Column, line: Line<'static>) -> Cell<'static> {
    if column.is_numeric() {
        return Cell::from(line.right_aligned());
    }
    Cell::from(line)
}

pub(super) struct CellContext<'a> {
    pub(super) app: &'a App,
    pub(super) session: &'a Session,
    pub(super) session_row: &'a SessionRow,
    pub(super) session_match: &'a SessionMatch,
    pub(super) now: EpochMillis,
}

impl CellContext<'_> {
    pub(super) fn cell(&self, column: Column, width: u16) -> Cell<'static> {
        let session = self.session;
        match column {
            Column::State => state_cell(session),
            Column::Name => Cell::from(self.name_line()),
            Column::Agent => Cell::from(format::agent_tag(session.agent).dim()),
            Column::Repository => Cell::from(self.repository_line()),
            Column::Directory => Cell::from(self.directory_line(width)),
            Column::Branch => Cell::from(highlighted(
                session.git_branch.as_deref().unwrap_or_default(),
                self.session_match.highlights(Field::GitBranch),
            )),
            Column::Host => Cell::from(format::location_tag(&session.location, usize::from(width))),
            Column::Model => Cell::from(self.model_line()),
            Column::Compaction => aligned_cell(column, compaction_line(session)),
            Column::Context => aligned_cell(column, context_line(session)),
            Column::Tokens => aligned_cell(
                column,
                Line::from(format::tokens_or_missing(session.known_total_tokens())),
            ),
            Column::CacheHit => aligned_cell(column, cache_hit_line(session.tokens)),
            Column::Cost => aligned_cell(
                column,
                Line::from(format::cost_or_missing(session.estimated_cost_usd)),
            ),
            Column::Age => aligned_cell(
                column,
                Line::from(format::age_or_missing(session.status_updated_at, self.now)),
            ),
            Column::Task => Cell::from(self.task_line()),
        }
    }

    fn name_line(&self) -> Line<'static> {
        let session = self.session;
        let name = match (session.nickname.as_deref(), session.title.as_deref()) {
            (Some(nickname), _) => {
                highlighted(nickname, self.session_match.highlights(Field::Nickname))
            }
            (None, Some(title)) => highlighted(title, self.session_match.highlights(Field::Title)),
            (None, None) => highlighted(&session.name, self.session_match.highlights(Field::Name)),
        };
        let mut spans = vec![Span::raw(self.fold_marker())];
        if self.app.is_session_row_pinned(self.session_row) {
            spans.push(Span::styled(PINNED_MARKER, theme::pin_marker()));
        }
        if !session.problems.is_empty() {
            spans.push(Span::styled("! ", theme::error().bold()));
        }
        spans.extend(name.spans);
        Line::from(spans)
    }

    fn fold_marker(&self) -> &'static str {
        match self.session_row.fold {
            Fold::Folded => FOLDED_MARKER,
            Fold::Expanded => EXPANDED_MARKER,
            Fold::Leaf if self.app.view() == ViewMode::Tree => NO_MARKER,
            Fold::Leaf if self.session_row.group_row.is_some() => NO_MARKER,
            Fold::Leaf => "",
        }
    }

    fn repository_line(&self) -> Line<'static> {
        let Some(repository) = self.app.repository_of(self.session) else {
            return Line::default();
        };
        let mut spans = vec![Span::raw(repository.name.clone())];
        if repository.is_worktree {
            spans.push(WORKTREE_MARKER.dim());
        }
        Line::from(spans)
    }

    /// While a query is active, the directory is shown as the search matched it, `~/…`, cut
    /// from the left so the project name stays visible. Otherwise parents are abbreviated.
    fn directory_line(&self, column_width: u16) -> Line<'static> {
        let cwd = &self.session.cwd;
        if !self.app.is_filtering() {
            return Line::from(format::abbreviated_directory(cwd));
        }
        let directory = search::display_cwd(cwd, self.app.home());
        let (shown, highlights) = format::tail_truncate(
            &directory,
            self.session_match.highlights(Field::Cwd),
            column_width.into(),
        );
        highlighted(&shown, &highlights)
    }

    /// A folded session counts the subagents that run another model, which its tree would
    /// otherwise show.
    fn model_line(&self) -> Line<'static> {
        let session = self.session;
        let model = model_span(session.model.as_deref());
        if self.session_row.fold != Fold::Folded {
            return Line::from(model);
        }
        let other_model_count = session
            .subagents
            .iter()
            .filter(|subagent| subagent.model.is_some() && !shows_same_model(subagent, session))
            .count();
        if other_model_count == 0 {
            return Line::from(model);
        }
        Line::from(vec![model, format!(" +{other_model_count}").dim()])
    }

    fn task_line(&self) -> Line<'static> {
        let session = self.session;
        let (task_field, task_or_reason) = if session.attention.is_inbox() {
            (Field::WaitingReason, session.waiting_reason.as_deref())
        } else {
            (Field::CurrentTask, session.current_task.as_deref())
        };
        let task = highlighted(
            task_or_reason.unwrap_or_default(),
            self.session_match.highlights(task_field),
        );
        if self.session_row.fold != Fold::Folded {
            return task;
        }
        let mut spans = vec![format!("{}  ", subagent_summary(&session.subagents)).dim()];
        spans.extend(task.spans);
        Line::from(spans)
    }
}

/// `27 subagents · 2 running`.
fn subagent_summary(subagents: &[Subagent]) -> String {
    let running_count = subagents
        .iter()
        .filter(|subagent| subagent.is_running)
        .count();
    let mut summary = format::count_noun(subagents.len(), "subagent");
    if running_count > 0 {
        summary.push_str(&format!("{SUMMARY_SEPARATOR}{running_count} running"));
    }
    summary
}

/// Snapshot dates and the `[1m]` marker are not shown, so they do not count as a difference.
pub(super) fn shows_same_model(subagent: &Subagent, session: &Session) -> bool {
    let label = |model: &Option<String>| model.as_deref().map(format::model_label);
    label(&subagent.model) == label(&session.model)
}

pub(super) fn model_span(model: Option<&str>) -> Span<'static> {
    let Some(model) = model else {
        return Span::raw(MISSING);
    };
    let label = format::model_label(model);
    let style = model_style(&label);
    Span::styled(label, style)
}

/// Dimmed, so the family colours stay apart from the state colours.
fn model_style(label: &str) -> Style {
    let family = label.split_once(' ').map(|(family, _)| family);
    let colour = match family {
        Some("opus") => Color::Magenta,
        Some("sonnet") => Color::Cyan,
        Some("haiku") => Color::Green,
        _ => return Style::new(),
    };
    Style::new().fg(colour).add_modifier(Modifier::DIM)
}

pub(super) fn context_line(session: &Session) -> Line<'static> {
    let Some(context) = session.context else {
        return Line::from(MISSING);
    };
    let percent = context.percent();
    Line::from(format::percent(percent).fg(charts::context_colour(percent)))
}

pub(super) fn cache_hit_line(tokens: TokenUsage) -> Line<'static> {
    let Some(percent) = tokens.cache_hit_percent() else {
        return Line::from(MISSING);
    };
    Line::from(format::percent(percent).fg(cache_hit_colour(percent)))
}

/// Judges the rounded figure, so the colour never contradicts the number on screen.
fn cache_hit_colour(percent: f64) -> Color {
    let shown_percent = percent.round();
    if shown_percent < 70.0 {
        return Color::Red;
    }
    if shown_percent < 90.0 {
        return Color::Yellow;
    }
    Color::Green
}

pub(super) fn compaction_line(session: &Session) -> Line<'static> {
    let Some(context) = session.context else {
        return Line::from(MISSING);
    };
    let percent = context.auto_compact_percent();
    let estimate_marker = format::estimate_marker(context.auto_compact_window.source.is_estimate());
    Line::from(vec![
        estimate_marker.dim(),
        format::percent(percent).fg(charts::context_colour(percent)),
    ])
}

pub(super) fn highlighted(text: &str, char_indices: &[u32]) -> Line<'static> {
    let spans: Vec<Span> = search::highlight_spans(text, char_indices)
        .into_iter()
        .map(|span| {
            if span.is_match {
                Span::styled(span.text.to_owned(), theme::match_highlight())
            } else {
                Span::raw(span.text.to_owned())
            }
        })
        .collect();
    Line::from(spans)
}

pub(super) fn state_cell(session: &Session) -> Cell<'static> {
    let colour = attention_colour(session.attention);
    let style = if session.attention.is_inbox() {
        Style::new().fg(Color::Black).bg(colour)
    } else {
        Style::new().fg(colour)
    };
    Cell::from(Span::styled(state_label(session), style))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attention, AttentionSource};

    #[test]
    fn background_state_is_not_marked_as_a_guess() {
        let session = Session {
            attention: Attention::Background,
            attention_source: AttentionSource::Inferred,
            ..Session::default()
        };

        assert_eq!(state_label(&session), "background");
    }

    #[test]
    fn errored_state_is_not_marked_as_a_guess() {
        let session = Session {
            attention: Attention::Errored,
            attention_source: AttentionSource::Inferred,
            ..Session::default()
        };

        assert_eq!(state_label(&session), "error");
    }

    #[test]
    fn inferred_state_is_marked_with_a_question_mark() {
        let session = Session {
            attention: Attention::Idle,
            attention_source: AttentionSource::Inferred,
            ..Session::default()
        };

        let cell = state_cell(&session);

        assert_eq!(
            cell,
            Cell::from(Span::styled("idle?", Style::new().fg(Color::Blue)))
        );
    }

    fn unread_session(last_answer: &str) -> Session {
        Session {
            attention: Attention::Unread,
            attention_source: AttentionSource::Reported,
            last_answer: Some(last_answer.into()),
            ..Session::default()
        }
    }

    #[test]
    fn unread_state_is_cyan_without_a_background() {
        let cell = state_cell(&unread_session("Done."));

        assert_eq!(
            cell,
            Cell::from(Span::styled("unread", Style::new().fg(Color::Cyan)))
        );
    }

    #[test]
    fn an_unread_session_ending_in_a_question_shows_a_question_marker() {
        assert_eq!(state_label(&unread_session("Shall I proceed?")), "unread ?");
    }

    #[test]
    fn an_idle_session_ending_in_a_question_shows_no_marker() {
        let session = Session {
            attention: Attention::Idle,
            attention_source: AttentionSource::Reported,
            last_answer: Some("Shall I proceed?".into()),
            ..Session::default()
        };

        assert_eq!(state_label(&session), "idle");
    }

    #[test]
    fn inbox_state_is_drawn_on_a_coloured_background() {
        let session = Session {
            attention: Attention::NeedsPermission,
            attention_source: AttentionSource::Reported,
            ..Session::default()
        };

        let cell = state_cell(&session);

        assert_eq!(
            cell,
            Cell::from(Span::styled(
                "permission",
                Style::new().fg(Color::Black).bg(Color::Red)
            ))
        );
    }

    #[test]
    fn cache_hit_is_red_below_70_yellow_below_90_and_green_from_there() {
        assert_eq!(cache_hit_colour(69.4), Color::Red);
        assert_eq!(cache_hit_colour(70.0), Color::Yellow);
        assert_eq!(cache_hit_colour(89.4), Color::Yellow);
        assert_eq!(cache_hit_colour(89.6), Color::Green);
    }

    #[test]
    fn matched_chars_are_styled_as_matches() {
        let line = highlighted("lek", &[0, 1]);

        assert_eq!(
            line,
            Line::from(vec![
                Span::styled("le", theme::match_highlight()),
                Span::raw("k")
            ])
        );
    }
}
