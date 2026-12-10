mod action_status;
mod arrangement;
mod background_work;
mod columns;
mod detail_view;
mod diagnostics;
mod folding;
mod grouping;
mod history;
mod in_flight;
mod kill;
mod marking;
mod mode;
mod observed_cost;
mod panel_visibility;
mod prompt_answers;
mod rows;
mod search_bar;
mod selection;
mod session_actions;
mod sorting;
mod subagent_tree;
mod token_rate;
mod unread;
mod view_mode;

pub(crate) use action_status::{ActionStatus, ActionStatusKind, ErrorSeverity, FooterMessage};
pub(crate) use background_work::JumpRequest;
pub(crate) use columns::{Column, EnabledColumns};
pub(crate) use detail_view::Viewport;
pub(crate) use grouping::Repository;
pub(crate) use kill::KillRequest;
pub(crate) use panel_visibility::{Panel, PanelVisibility};
pub(crate) use prompt_answers::DecisionRequest;
pub(crate) use rows::{Fold, GroupRow, SessionRow, SubagentRow, TableRow};
pub(crate) use sorting::{SortColumn, SortDirection, SortOrder};
pub(crate) use token_rate::{GRAPH_WINDOW, TokenRateHistory};
pub use view_mode::ViewMode;

use std::path::{Path, PathBuf};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::actions::{ActionRequest, OpenCommandTemplate};
use crate::cost_ledger::CostLedger;
use crate::marks::MarksStore;
use crate::model::Session;
use crate::notify::Notifier;
use crate::provider;
use crate::provider::Provider;
use crate::search::{QueryInput, Searcher, SessionMatch};
use crate::seen::SeenStore;
use diagnostics::Diagnostics;
use folding::FoldState;
use grouping::RepositoryResolver;
use history::HistoryState;
use in_flight::InFlightWork;
use mode::{Mode, Overlay};
use selection::RowIdentity;

pub struct App {
    providers: Vec<Box<dyn Provider>>,
    sessions: Vec<Session>,
    home: Option<PathBuf>,
    searcher: Searcher,
    mode: Mode,
    /// The popup over the mode, which takes every key until it closes.
    overlay: Option<Overlay>,
    /// The sessions the query matched, in display order; without a query, every session.
    session_matches: Vec<SessionMatch>,
    /// The table as drawn: sessions arranged by the view, with group and subagent rows.
    rows: Vec<TableRow>,
    selected_position: usize,
    /// Applies whenever no query ranks the rows by relevance.
    sort_order: SortOrder,
    view: ViewMode,
    enabled_columns: EnabledColumns,
    panel_visibility: PanelVisibility,
    fold_state: FoldState,
    repositories: RepositoryResolver,
    token_rates: TokenRateHistory,
    viewport: Viewport,
    open_command: Option<OpenCommandTemplate>,
    requested_action: Option<ActionRequest>,
    in_flight: InFlightWork,
    history: HistoryState,
    diagnostics: Diagnostics,
    /// `Some` while unread tracking is on and its file loaded.
    seen_store: Option<SeenStore>,
    /// `None` when the marks file could not be used; see `Diagnostics::marks_error`.
    marks_store: Option<MarksStore>,
    cost_ledger: Option<CostLedger>,
    notifier: Option<Notifier>,
    requested_jump: Option<JumpRequest>,
    requested_kill: Option<KillRequest>,
    action_status: Option<ActionStatus>,
    can_answer_prompts: bool,
    requested_decision: Option<DecisionRequest>,
    should_exit_on_jump: bool,
    should_quit: bool,
}

impl App {
    pub fn new(providers: Vec<Box<dyn Provider>>) -> Self {
        let home = dirs::home_dir();
        Self {
            providers,
            sessions: Vec::new(),
            searcher: Searcher::new(home.clone()),
            home,
            mode: Mode::default(),
            overlay: None,
            session_matches: Vec::new(),
            rows: Vec::new(),
            selected_position: 0,
            sort_order: SortOrder::default(),
            view: ViewMode::default(),
            enabled_columns: EnabledColumns::default(),
            panel_visibility: PanelVisibility::default(),
            fold_state: FoldState::default(),
            repositories: RepositoryResolver::default(),
            token_rates: TokenRateHistory::default(),
            open_command: None,
            requested_action: None,
            in_flight: InFlightWork::default(),
            history: HistoryState::default(),
            viewport: Viewport::default(),
            diagnostics: Diagnostics::default(),
            seen_store: None,
            marks_store: Some(MarksStore::default()),
            cost_ledger: None,
            notifier: None,
            requested_jump: None,
            requested_kill: None,
            action_status: None,
            can_answer_prompts: false,
            requested_decision: None,
            should_exit_on_jump: false,
            should_quit: false,
        }
    }

    pub fn with_view(mut self, view: ViewMode) -> Self {
        self.view = view;
        self
    }

    /// Binds `a` and `D` to allow or deny the selected session's permission prompt.
    pub fn allow_answering_prompts(mut self) -> Self {
        self.can_answer_prompts = true;
        self
    }

    pub fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    pub fn with_enabled_columns(mut self, enabled_columns: EnabledColumns) -> Self {
        self.enabled_columns = enabled_columns;
        self
    }

    pub fn with_open_command(mut self, open_command: Option<OpenCommandTemplate>) -> Self {
        self.open_command = open_command;
        self
    }

    pub fn with_panel_visibility(mut self, panel_visibility: PanelVisibility) -> Self {
        self.panel_visibility = panel_visibility;
        self
    }

    pub fn with_notifier(mut self, notifier: Notifier) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Quits once a jump succeeds, for running flock as a popup.
    pub fn exit_on_jump(mut self) -> Self {
        self.should_exit_on_jump = true;
        self
    }

    /// Re-collects sessions from every provider. On failure the previous sessions stay on
    /// screen and the error is kept for the footer. The selection follows the selected
    /// session to its new position; if it ended, the row at the same position is selected
    /// and the detail view, if open, closes.
    pub fn refresh(&mut self) {
        let selected = self.selected_row_identity();
        match provider::collect_all(&mut self.providers) {
            Ok(sessions) => {
                self.sessions = sessions;
                self.apply_nicknames();
                self.seed_seen_store_on_first_run();
                self.mark_unread_sessions();
                self.record_observed_cost();
                self.resolve_repositories();
                self.diagnostics.refresh_error = None;
                let now = Instant::now();
                self.token_rates.record(&self.sessions, now);
                if let Some(notifier) = self.notifier.as_mut() {
                    notifier.observe(&self.sessions, now);
                }
            }
            Err(error) => self.diagnostics.refresh_error = Some(format!("{error:#}")),
        }
        self.rebuild_rows_keeping_selection(selected);
        self.close_detail_view_if_its_session_ended();
    }

    /// Paths whose changes mean the sessions should be refreshed right away.
    pub fn watch_paths(&self) -> anyhow::Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        for provider in &self.providers {
            paths.extend(provider.watch_paths()?);
        }
        Ok(paths)
    }

    /// Records that live updates may be missed; the dashboard still refreshes every tick.
    pub fn report_watch_error(&mut self, error: &anyhow::Error) {
        self.diagnostics.watch_error = Some(format!("file watcher: {error:#}"));
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        self.clear_finished_action_status();
        if is_ctrl(key, 'c') {
            self.should_quit = true;
            return;
        }
        match self.overlay {
            Some(Overlay::KillConfirmation(_)) => self.answer_kill_confirmation(key),
            Some(Overlay::CopyMenu) => self.handle_copy_menu_key(key),
            Some(Overlay::Help) => self.handle_help_key(key),
            None => self.handle_mode_key(key),
        }
    }

    fn handle_mode_key(&mut self, key: KeyEvent) {
        match self.mode {
            Mode::Browse => self.handle_browse_key(key),
            Mode::Search(_) => self.handle_search_key(key),
            Mode::Rename(_) => self.handle_rename_key(key),
            Mode::Detail(_) => self.handle_detail_view_key(key),
            Mode::History(_) => self.handle_history_key(key),
        }
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    /// The sessions the search matched, in display order, folded or not, with what the
    /// search matched in each.
    pub fn visible_sessions(&self) -> impl Iterator<Item = (&Session, &SessionMatch)> {
        self.session_matches
            .iter()
            .map(|session_match| (&self.sessions[session_match.session_index], session_match))
    }

    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }

    pub fn enabled_columns(&self) -> &EnabledColumns {
        &self.enabled_columns
    }

    pub fn panel_visibility(&self) -> PanelVisibility {
        self.panel_visibility
    }

    pub fn toggle_panel(&mut self, panel: Panel) {
        self.panel_visibility.toggle(panel);
    }

    pub fn token_rates(&self) -> &TokenRateHistory {
        &self.token_rates
    }

    /// Resolved on every refresh, so the table never touches the filesystem while drawing.
    pub fn repository_of(&self, session: &Session) -> Option<&Repository> {
        self.repositories.resolved(&session.cwd)
    }

    pub fn home(&self) -> Option<&Path> {
        self.home.as_deref()
    }

    pub fn inbox_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|session| session.attention.is_inbox())
            .count()
    }

    pub fn refresh_error(&self) -> Option<&str> {
        self.diagnostics.refresh_error.as_deref()
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    fn handle_browse_key(&mut self, key: KeyEvent) {
        if self.handle_session_action_key(key) {
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.select_next(),
            KeyCode::Char('k') | KeyCode::Up => self.select_previous(),
            KeyCode::PageDown => self.select_page_down(),
            KeyCode::PageUp => self.select_page_up(),
            KeyCode::Char('n') => self.select_next_needing_you(),
            KeyCode::Char('N') => self.select_previous_needing_you(),
            KeyCode::Char('d') => self.dismiss_selected_if_unread(),
            KeyCode::Char('p') => self.handle_pin_key(),
            KeyCode::Char('r') => self.start_rename(),
            KeyCode::Char('/') => self.enter_mode(Mode::Search(QueryInput::default())),
            KeyCode::Char('s') => self.change_sort_order(self.sort_order.with_next_column()),
            KeyCode::Char('S') => self.change_sort_order(self.sort_order.reversed()),
            KeyCode::Char('v') => self.change_view(self.view.next()),
            KeyCode::Char(' ') => self.toggle_selected_fold(),
            KeyCode::Char('l') | KeyCode::Right => self.expand_selected(),
            KeyCode::Char('h') | KeyCode::Left => self.collapse_selected_or_select_parent(),
            KeyCode::Char('+') => self.expand_all_folds(),
            KeyCode::Char('-') => self.collapse_all_folds(),
            KeyCode::Tab | KeyCode::Char('i') => self.open_detail_view(),
            KeyCode::Enter => self.activate_selected(),
            KeyCode::Char('H') => self.open_history(),
            KeyCode::Char(typed) => {
                if let Some(panel) = Panel::from_digit(typed) {
                    self.toggle_panel(panel);
                }
            }
            _ => {}
        }
    }

    fn handle_help_key(&mut self, key: KeyEvent) {
        if matches!(
            key.code,
            KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Esc
        ) {
            self.close_overlay();
        }
    }

    /// Enter jumps to the selected row's session; a group of several sessions or a
    /// `+N earlier` row has no single session, so it unfolds instead.
    fn activate_selected(&mut self) {
        match self.selected_row() {
            Some(TableRow::EarlierSubagents(_)) => self.expand_selected(),
            Some(TableRow::Group(row)) if row.session_indices.len() > 1 => {
                self.toggle_selected_fold();
            }
            _ => self.request_jump_to_selected(),
        }
    }
}

fn is_ctrl(key: KeyEvent, letter: char) -> bool {
    key.code == KeyCode::Char(letter) && key.modifiers.contains(KeyModifiers::CONTROL)
}

#[cfg(test)]
mod scripted_provider;

#[cfg(test)]
mod tests;
