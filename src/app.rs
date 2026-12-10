mod action_status;
mod arrangement;
mod background_work;
mod columns;
mod detail_view;
mod folding;
mod grouping;
mod history;
mod kill;
mod marking;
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
pub(crate) use detail_view::{DetailView, Viewport};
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
use folding::FoldState;
use grouping::RepositoryResolver;
use history::HistoryState;
use marking::RenameInput;
use selection::RowIdentity;

pub struct App {
    providers: Vec<Box<dyn Provider>>,
    sessions: Vec<Session>,
    home: Option<PathBuf>,
    searcher: Searcher,
    /// `Some` while the search bar is open.
    search_query: Option<QueryInput>,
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
    /// `Some` while the full-screen view of the selected session is open.
    detail_view: Option<DetailView>,
    viewport: Viewport,
    is_help_open: bool,
    is_copy_menu_open: bool,
    open_command: Option<OpenCommandTemplate>,
    requested_action: Option<ActionRequest>,
    is_running_action: bool,
    history: HistoryState,
    refresh_error: Option<String>,
    watch_error: Option<String>,
    /// `Some` while unread tracking is on and its file loaded.
    seen_store: Option<SeenStore>,
    seen_error: Option<String>,
    /// `None` when the marks file could not be used; see `marks_error`.
    marks_store: Option<MarksStore>,
    marks_error: Option<String>,
    /// `Some` while the nickname input is open.
    rename: Option<RenameInput>,
    cost_ledger: Option<CostLedger>,
    cost_error: Option<String>,
    notifier: Option<Notifier>,
    requested_jump: Option<JumpRequest>,
    running_jump_target: Option<String>,
    /// `Some` while the footer asks the user to confirm killing a session.
    kill_confirmation: Option<KillRequest>,
    requested_kill: Option<KillRequest>,
    is_killing: bool,
    action_status: Option<ActionStatus>,
    can_answer_prompts: bool,
    requested_decision: Option<DecisionRequest>,
    is_sending_decision: bool,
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
            search_query: None,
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
            detail_view: None,
            is_help_open: false,
            is_copy_menu_open: false,
            open_command: None,
            requested_action: None,
            is_running_action: false,
            history: HistoryState::default(),
            viewport: Viewport::default(),
            refresh_error: None,
            watch_error: None,
            seen_store: None,
            seen_error: None,
            marks_store: Some(MarksStore::default()),
            marks_error: None,
            rename: None,
            cost_ledger: None,
            cost_error: None,
            notifier: None,
            requested_jump: None,
            running_jump_target: None,
            kill_confirmation: None,
            requested_kill: None,
            is_killing: false,
            action_status: None,
            can_answer_prompts: false,
            requested_decision: None,
            is_sending_decision: false,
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
                self.refresh_error = None;
                let now = Instant::now();
                self.token_rates.record(&self.sessions, now);
                if let Some(notifier) = self.notifier.as_mut() {
                    notifier.observe(&self.sessions, now);
                }
            }
            Err(error) => self.refresh_error = Some(format!("{error:#}")),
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
        self.watch_error = Some(format!("file watcher: {error:#}"));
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
        if self.kill_confirmation.is_some() {
            self.answer_kill_confirmation(key);
        } else if self.is_copy_menu_open {
            self.handle_copy_menu_key(key);
        } else if self.is_help_open {
            self.handle_help_key(key);
        } else if self.history.screen.is_some() {
            self.handle_history_key(key);
        } else if self.detail_view.is_some() {
            self.handle_detail_view_key(key);
        } else if self.rename.is_some() {
            self.handle_rename_key(key);
        } else if self.search_query.is_some() {
            self.handle_search_key(key);
        } else {
            self.handle_browse_key(key);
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
        self.refresh_error.as_deref()
    }

    pub fn is_help_open(&self) -> bool {
        self.is_help_open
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
            KeyCode::Char('/') => self.search_query = Some(QueryInput::default()),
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
            self.is_help_open = false;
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
