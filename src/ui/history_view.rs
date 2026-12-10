use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};

use super::format::{self, MISSING};
use super::{FOOTER_ROWS, HEADER_ROWS, detail, footer, panel, search_bar};
use crate::app::{App, Viewport};
use crate::history::{EndedSession, Ending, HistoryRow, HistoryScreen, RowState};
use crate::model::EpochMillis;

const BORDER_COLOUR: Color = Color::Blue;
const DETAIL_BORDER_COLOUR: Color = Color::Gray;
const DETAIL_ROWS: u16 = 12;
const FIRST_PROMPT_MAX_LINES: usize = 3;
const LAST_ANSWER_MAX_LINES: usize = 5;
const COLUMN_SPACING: u16 = 1;
const PROJECT_WIDTH: u16 = 16;
const BRANCH_WIDTH: u16 = 18;
const DURATION_WIDTH: u16 = 8;
const ENDING_WIDTH: u16 = 16;
const AGE_WIDTH: u16 = 5;
const WIDTH_FOR_PROJECT_AND_BRANCH: u16 = 80;
const TABLE_HEADER_ROWS: u16 = 1;
const TABLE_TITLE: &str = " ended sessions ";
const LOADING: &str = "loading…";
const INFERRED_NOTE: &str = "inferred from the transcript's last entry";

pub(super) fn viewport(frame_area: Rect) -> Viewport {
    let [_, table_area, ..] = split_screen(frame_area, 0);
    let inner = panel(TABLE_TITLE, BORDER_COLOUR).inner(table_area);
    Viewport {
        page_height: inner.height.saturating_sub(TABLE_HEADER_ROWS),
        max_scroll_offset: 0,
    }
}

fn split_screen(area: Rect, query_bar_height: u16) -> [Rect; 5] {
    Layout::vertical([
        Constraint::Length(HEADER_ROWS),
        Constraint::Fill(1),
        Constraint::Length(DETAIL_ROWS),
        Constraint::Length(query_bar_height),
        Constraint::Length(FOOTER_ROWS),
    ])
    .areas(area)
}

pub(super) fn render(frame: &mut Frame, app: &App) {
    let Some(screen) = app.history() else {
        return;
    };
    let query_bar_height = u16::from(screen.is_query_bar_shown());
    let [
        title_area,
        table_area,
        detail_area,
        query_bar_area,
        footer_area,
    ] = split_screen(frame.area(), query_bar_height);
    frame.render_widget(title_line(screen), title_area);
    render_table(frame, table_area, screen);
    render_detail(frame, detail_area, screen);
    if screen.is_query_bar_shown() {
        let match_count = (screen.visible_count(), screen.rows().len());
        search_bar::render(frame, query_bar_area, screen.query(), match_count);
    }
    footer::render(frame, footer_area, app);
}

fn title_line(screen: &HistoryScreen) -> Line<'static> {
    let count = if screen.is_filtered() {
        format!("{}/{}", screen.visible_count(), screen.rows().len())
    } else {
        screen.rows().len().to_string()
    };
    Line::from(vec![
        " history ".bold(),
        format!("· {count} ended sessions").dim(),
    ])
}

fn render_table(frame: &mut Frame, area: Rect, screen: &HistoryScreen) {
    let block = panel(TABLE_TITLE, BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if screen.rows().is_empty() {
        frame.render_widget(
            Paragraph::new("No ended sessions in this window").dim(),
            inner,
        );
        return;
    }
    if screen.visible_count() == 0 {
        frame.render_widget(
            Paragraph::new("No ended sessions match the search").dim(),
            inner,
        );
        return;
    }
    let has_project_and_branch = inner.width >= WIDTH_FOR_PROJECT_AND_BRANCH;
    let now = EpochMillis::now();
    let rows = screen
        .visible_rows()
        .map(|row| table_row(row, has_project_and_branch, now));
    let table = Table::new(rows, column_widths(has_project_and_branch))
        .header(header_row(has_project_and_branch).bold())
        .column_spacing(COLUMN_SPACING)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::new().with_selected(screen.selected_index());
    frame.render_stateful_widget(table, inner, &mut state);
}

fn column_widths(has_project_and_branch: bool) -> Vec<Constraint> {
    let mut widths = vec![Constraint::Fill(1)];
    if has_project_and_branch {
        widths.push(Constraint::Length(PROJECT_WIDTH));
        widths.push(Constraint::Length(BRANCH_WIDTH));
    }
    widths.extend([
        Constraint::Length(DURATION_WIDTH),
        Constraint::Length(ENDING_WIDTH),
        Constraint::Length(AGE_WIDTH),
    ]);
    widths
}

fn header_row(has_project_and_branch: bool) -> Row<'static> {
    let mut titles = vec!["TITLE"];
    if has_project_and_branch {
        titles.extend(["PROJECT", "BRANCH"]);
    }
    titles.extend(["TIME", "ENDED (INFERRED)", "AGE"]);
    Row::new(titles)
}

fn table_row(row: &HistoryRow, has_project_and_branch: bool, now: EpochMillis) -> Row<'static> {
    let age = format::age(row.file.modified_at, now);
    let mut cells = Vec::new();
    match &row.state {
        RowState::Loading => {
            cells.push(Cell::from(row.file.session_id.clone().dim()));
            if has_project_and_branch {
                cells.push(Cell::from(LOADING.dim()));
                cells.push(Cell::from(""));
            }
            cells.extend([Cell::from(""), Cell::from(""), Cell::from(age)]);
        }
        RowState::Unreadable(error) => {
            cells.push(Cell::from(format!("unreadable: {error}").red()));
            if has_project_and_branch {
                cells.extend([Cell::from(""), Cell::from("")]);
            }
            cells.extend([Cell::from(""), Cell::from(""), Cell::from(age)]);
        }
        RowState::Loaded(session) => {
            cells.push(Cell::from(display_title(session)));
            if has_project_and_branch {
                cells.push(Cell::from(project_name(session)));
                cells.push(Cell::from(
                    session.branch.clone().unwrap_or_else(|| MISSING.to_owned()),
                ));
            }
            cells.extend([
                Cell::from(duration_label(session)),
                Cell::from(ending_span(session.ending)),
                Cell::from(age),
            ]);
        }
    }
    Row::new(cells)
}

fn display_title(session: &EndedSession) -> String {
    session
        .title
        .clone()
        .or_else(|| session.first_prompt.clone())
        .unwrap_or_else(|| MISSING.to_owned())
}

fn project_name(session: &EndedSession) -> String {
    session
        .directory
        .as_deref()
        .and_then(Path::file_name)
        .map_or_else(
            || MISSING.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
}

fn duration_label(session: &EndedSession) -> String {
    let Some(millis) = session.duration_millis() else {
        return MISSING.to_owned();
    };
    let minutes = millis / 60_000;
    match minutes {
        0 => format!("{}s", millis / 1_000),
        1..60 => format!("{minutes}m"),
        _ => format!("{}h{:02}m", minutes / 60, minutes % 60),
    }
}

fn ending_span(ending: Option<Ending>) -> Span<'static> {
    match ending {
        Some(Ending::Finished) => Ending::Finished.label().green(),
        Some(Ending::Errored) => Ending::Errored.label().red(),
        Some(Ending::Interrupted) => Ending::Interrupted.label().yellow(),
        None => MISSING.dim(),
    }
}

fn render_detail(frame: &mut Frame, area: Rect, screen: &HistoryScreen) {
    let block = panel(" details ", DETAIL_BORDER_COLOUR);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(row) = screen.selected_row() else {
        return;
    };
    let lines = match &row.state {
        RowState::Loading => vec![Line::from(LOADING.dim())],
        RowState::Unreadable(error) => vec![Line::from(error.clone().red())],
        RowState::Loaded(session) => detail_lines(session, usize::from(inner.width)),
    };
    frame.render_widget(Paragraph::new(lines), inner);
}

fn detail_lines(session: &EndedSession, width: usize) -> Vec<Line<'static>> {
    let text_width = width.saturating_sub(detail::LABEL_WIDTH);
    let mut lines = wrapped_field(
        "prompt",
        session.first_prompt.as_deref(),
        text_width,
        FIRST_PROMPT_MAX_LINES,
    );
    lines.extend(wrapped_field(
        "answer",
        session.last_answer.as_deref(),
        text_width,
        LAST_ANSWER_MAX_LINES,
    ));
    let directory = session.directory.as_deref().map(format::home_relative);
    lines.push(single_line_field("dir", directory.as_deref()));
    lines.push(single_line_field("branch", session.branch.as_deref()));
    lines.push(single_line_field("PR", session.pr_url.as_deref()));
    lines.push(Line::from(vec![
        detail::label("ended"),
        ending_span(session.ending),
        format!("  ({INFERRED_NOTE})").dim(),
    ]));
    lines
}

fn single_line_field(label: &str, value: Option<&str>) -> Line<'static> {
    Line::from(vec![
        detail::label(label),
        value.unwrap_or(MISSING).to_owned().into(),
    ])
}

fn wrapped_field(
    label: &str,
    value: Option<&str>,
    text_width: usize,
    max_lines: usize,
) -> Vec<Line<'static>> {
    let wrapped = format::wrap(value.unwrap_or(MISSING), text_width);
    let hanging_indent = " ".repeat(detail::LABEL_WIDTH);
    wrapped
        .into_iter()
        .take(max_lines)
        .enumerate()
        .map(|(index, text)| {
            let prefix = if index == 0 {
                detail::label(label)
            } else {
                Span::raw(hanging_indent.clone())
            };
            Line::from(vec![prefix, text.into()])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::demo;

    fn rendered_history(width: u16) -> String {
        let mut app = App::new(Vec::new()).with_fixed_history(demo::history_rows());
        app.handle_key(KeyEvent::new(KeyCode::Char('H'), KeyModifiers::NONE));
        let mut terminal = Terminal::new(TestBackend::new(width, 30)).expect("test terminal");
        terminal
            .draw(|frame| crate::ui::render(frame, &app))
            .expect("draw succeeds");
        let buffer = terminal.backend().buffer();
        buffer
            .content()
            .chunks(buffer.area.width.into())
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>() + "\n")
            .collect()
    }

    #[test]
    fn the_table_labels_how_sessions_ended_as_inferred() {
        let text = rendered_history(120);

        assert!(text.contains("ENDED (INFERRED)"), "{text}");
        assert!(text.contains("interrupted"), "{text}");
        assert!(text.contains("errored"), "{text}");
    }

    #[test]
    fn a_row_not_read_yet_shows_the_loading_marker() {
        assert!(rendered_history(120).contains(LOADING));
    }

    #[test]
    fn the_selected_session_shows_its_details() {
        let text = rendered_history(120);

        assert!(
            text.contains("Our public endpoints have no rate limiting"),
            "{text}"
        );
        assert!(text.contains("pull/491"), "{text}");
    }

    #[test]
    fn a_narrow_terminal_drops_project_and_branch() {
        let text = rendered_history(70);

        assert!(!text.contains("PROJECT"), "{text}");
        assert!(text.contains("ENDED (INFERRED)"), "{text}");
    }

    fn session_lasting(started_at: u64, ended_at: u64) -> EndedSession {
        EndedSession {
            started_at: Some(EpochMillis(started_at)),
            ended_at: Some(EpochMillis(ended_at)),
            ..EndedSession::default()
        }
    }

    #[test]
    fn a_short_session_shows_seconds() {
        assert_eq!(duration_label(&session_lasting(0, 42_000)), "42s");
    }

    #[test]
    fn a_session_under_an_hour_shows_minutes() {
        assert_eq!(duration_label(&session_lasting(0, 25 * 60_000)), "25m");
    }

    #[test]
    fn a_long_session_shows_hours_and_minutes() {
        assert_eq!(duration_label(&session_lasting(0, 135 * 60_000)), "2h15m");
    }

    #[test]
    fn a_session_without_timestamps_has_no_duration() {
        assert_eq!(duration_label(&EndedSession::default()), MISSING);
    }

    #[test]
    fn the_title_falls_back_to_the_first_prompt() {
        let session = EndedSession {
            first_prompt: Some("Fix the build".into()),
            ..EndedSession::default()
        };

        assert_eq!(display_title(&session), "Fix the build");
    }
}
