mod background_work;
mod columns;
mod folding;
mod grouping;
mod history;
mod marking;
mod panel_visibility;
mod prompt_answers;
mod rows;
mod sorting;
mod subagent_tree;
mod token_rate;
mod view_mode;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

pub(crate) use columns::{Column, EnabledColumns};
pub(crate) use grouping::Repository;
pub(crate) use panel_visibility::{Panel, PanelVisibility};
pub(crate) use prompt_answers::DecisionRequest;
pub(crate) use rows::{Fold, GroupRow, SessionRow, SubagentRow, TableRow};
pub(crate) use sorting::{SortColumn, SortDirection, SortOrder};
pub(crate) use token_rate::{GRAPH_WINDOW, TokenRateHistory};
pub use view_mode::ViewMode;

use crate::actions::{
    ActionRequest, ActionTask, CopyTarget, OpenCommandTemplate, open_in_browser_command,
};
use crate::approval::Decision;
use crate::cost_ledger::{CostLedger, CostSummary, Day};
use crate::jump::JumpOutcome;
use crate::marks::MarksStore;
use crate::model::{Attention, Location, Session, Subagent};
use crate::notify::{Notifier, PendingNotification};
use crate::provider::{self, Provider};
use crate::search::{QueryInput, Searcher, SessionMatch};
use crate::seen::SeenStore;
use folding::{FoldKey, FoldState};
use grouping::RepositoryResolver;
use history::HistoryState;
use marking::RenameInput;
use rows::RowSource;

const NO_LIVE_SESSION_MESSAGE: &str = "select a live session first";
const ACTION_STATUS_LIFETIME: Duration = Duration::from_secs(5);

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

/// A jump the event loop should run off the UI thread, then report with
/// [`App::finish_jump`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpRequest {
    pub location: Location,
    pub cwd: PathBuf,
}

/// A session's process to stop; once confirmed, the event loop signals it and reports with
/// [`App::finish_kill`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KillRequest {
    pub session_name: String,
    pub pid: u32,
    pub process_start_time: String,
    /// Set when the kill was asked from a subagent row; the whole session still dies.
    pub subagent_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailView {
    session_id: String,
    scroll_offset: u16,
}

impl DetailView {
    pub fn scroll_offset(&self) -> u16 {
        self.scroll_offset
    }
}

/// How the screen's scrollable content fits, measured by the UI after each draw so key
/// handling can page by the visible height and the detail view can clamp its scrolling.
/// `page_height` is the detail view's lines, or the visible table rows elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Viewport {
    pub page_height: u16,
    pub max_scroll_offset: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionStatus {
    pub kind: ActionStatusKind,
    pub message: String,
    shown_at: Instant,
}

/// What the footer line shows instead of the key hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterMessage<'a> {
    KillConfirmation(&'a KillRequest),
    ActionStatus(&'a ActionStatus),
    Error {
        text: &'a str,
        severity: ErrorSeverity,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionStatusKind {
    Running,
    Succeeded,
    /// The jump worked, but not completely; the message says what the user can change.
    SucceededWithHint,
    Failed,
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

    /// Turns on unread tracking with its marks kept at `store_path`. When the file cannot be
    /// used, tracking stays off and the footer says why.
    pub fn track_unread(mut self, store_path: Option<PathBuf>) -> Self {
        let Some(store_path) = store_path else {
            self.seen_error = Some("unread tracking is off: set XDG_STATE_HOME or HOME".to_owned());
            return self;
        };
        match SeenStore::load(store_path) {
            Ok(store) => self.seen_store = Some(store),
            Err(error) => self.seen_error = Some(format!("unread tracking is off: {error:#}")),
        }
        self
    }

    pub fn with_notifier(mut self, notifier: Notifier) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Turns on the observed cost ledger kept at `ledger_path`. When the file cannot be
    /// used, the ledger stays off and the footer says why.
    pub fn track_cost(mut self, ledger_path: Option<PathBuf>) -> Self {
        let Some(ledger_path) = ledger_path else {
            self.cost_error = Some("observed cost is off: set XDG_STATE_HOME or HOME".to_owned());
            return self;
        };
        match CostLedger::load(ledger_path, Day::today()) {
            Ok(ledger) => self.cost_ledger = Some(ledger),
            Err(error) => self.cost_error = Some(format!("observed cost is off: {error:#}")),
        }
        self
    }

    #[cfg(any(test, feature = "demo-support"))]
    pub(crate) fn with_cost_ledger(mut self, ledger: CostLedger) -> Self {
        self.cost_ledger = Some(ledger);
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

    /// Clamps the scroll position to content that may have shrunk since the last draw.
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
        if let Some(view) = self.detail_view.as_mut() {
            view.scroll_offset = view.scroll_offset.min(viewport.max_scroll_offset);
        }
    }

    pub fn set_terminal_focus(&mut self, is_focused: bool) {
        if let Some(notifier) = self.notifier.as_mut() {
            notifier.set_focused(is_focused);
        }
    }

    pub fn is_notifying(&self) -> bool {
        self.notifier.is_some()
    }

    /// Hands the event loop the notification to deliver off the UI thread, if any.
    pub fn take_pending_notification(&mut self) -> Option<PendingNotification> {
        self.notifier.as_mut()?.take_pending()
    }

    pub fn finish_notification(&mut self, result: anyhow::Result<()>) {
        if let Some(notifier) = self.notifier.as_mut() {
            notifier.finish_delivery(result);
        }
    }

    /// Hands the event loop the jump the user asked for, if any.
    pub fn take_jump_request(&mut self) -> Option<JumpRequest> {
        self.requested_jump.take()
    }

    pub fn finish_jump(&mut self, result: anyhow::Result<JumpOutcome>) {
        let target = self.running_jump_target.take().unwrap_or_default();
        let (kind, message) = match result {
            Ok(JumpOutcome::Focused) => {
                (ActionStatusKind::Succeeded, format!("jumped to {target}"))
            }
            Ok(JumpOutcome::AppActivated) => (
                ActionStatusKind::Succeeded,
                format!("jumped to {target}'s app; its window was not selected"),
            ),
            Ok(JumpOutcome::FocusedWithHint(hint)) => (
                ActionStatusKind::SucceededWithHint,
                format!("jumped to {target}; {hint}"),
            ),
            Err(error) => (
                ActionStatusKind::Failed,
                format!("jump to {target} failed: {error:#}"),
            ),
        };
        if kind != ActionStatusKind::Failed && self.should_exit_on_jump {
            self.should_quit = true;
        }
        self.show_action_status(kind, message);
    }

    pub fn kill_confirmation(&self) -> Option<&KillRequest> {
        self.kill_confirmation.as_ref()
    }

    fn clear_finished_action_status(&mut self) {
        let is_running = self
            .action_status
            .as_ref()
            .is_some_and(|status| status.kind == ActionStatusKind::Running);
        if !is_running {
            self.action_status = None;
        }
    }

    /// The outcome of the latest jump or kill, until it is a few seconds old. A running
    /// jump stays until it finishes.
    pub fn action_status(&self, now: Instant) -> Option<&ActionStatus> {
        self.action_status.as_ref().filter(|status| {
            status.kind == ActionStatusKind::Running
                || now.saturating_duration_since(status.shown_at) < ACTION_STATUS_LIFETIME
        })
    }

    /// A kill waiting for confirmation wins over everything. A fresh jump or kill outcome
    /// wins over the standing errors, which return once it expires.
    pub fn footer_message(&self, now: Instant) -> Option<FooterMessage<'_>> {
        if let Some(request) = self.kill_confirmation() {
            return Some(FooterMessage::KillConfirmation(request));
        }
        if let Some(status) = self.action_status(now) {
            return Some(FooterMessage::ActionStatus(status));
        }
        let notification_error = self.notifier.as_ref().and_then(Notifier::delivery_error);
        let standing_errors = [
            self.refresh_error.as_deref(),
            self.seen_error.as_deref(),
            self.marks_error.as_deref(),
            self.cost_error.as_deref(),
            notification_error,
        ];
        let error = standing_errors
            .into_iter()
            .flatten()
            .next()
            .map(|text| FooterMessage::Error {
                text,
                severity: ErrorSeverity::Error,
            });
        error.or_else(|| {
            self.watch_error
                .as_deref()
                .map(|text| FooterMessage::Error {
                    text,
                    severity: ErrorSeverity::Warning,
                })
        })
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

    pub fn selected_index(&self) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        Some(self.selected_position)
    }

    pub fn selected_row(&self) -> Option<&TableRow> {
        self.selected_index().map(|index| &self.rows[index])
    }

    /// The session the selected row shows or belongs to, or the only member of a selected
    /// group; `None` for a group of several sessions.
    pub fn selected_session(&self) -> Option<&Session> {
        Some(&self.sessions[self.selected_session_index()?])
    }

    fn selected_session_index(&self) -> Option<usize> {
        match self.selected_row()? {
            TableRow::Group(row) => match row.session_indices.as_slice() {
                [only_member] => Some(*only_member),
                _ => None,
            },
            row => row.session_index(),
        }
    }

    pub fn selected_subagent(&self) -> Option<&Subagent> {
        let TableRow::Subagent(row) = self.selected_row()? else {
            return None;
        };
        self.sessions[row.session_index]
            .subagents
            .get(row.subagent_index)
    }

    pub fn search_query(&self) -> Option<&QueryInput> {
        self.search_query.as_ref()
    }

    pub fn is_filtering(&self) -> bool {
        self.search_query
            .as_ref()
            .is_some_and(|query| !query.is_empty())
    }

    pub fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn view(&self) -> ViewMode {
        self.view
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

    pub fn detail_view(&self) -> Option<&DetailView> {
        self.detail_view.as_ref()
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

    /// Why unread tracking is off or its marks could not be saved.
    pub fn seen_error(&self) -> Option<&str> {
        self.seen_error.as_deref()
    }

    pub fn observed_cost(&self) -> Option<CostSummary> {
        self.cost_ledger
            .as_ref()
            .map(|ledger| ledger.summary(Day::today()))
    }

    pub fn is_tracking_unread(&self) -> bool {
        self.seen_store.is_some()
    }

    pub fn is_help_open(&self) -> bool {
        self.is_help_open
    }

    pub fn is_copy_menu_open(&self) -> bool {
        self.is_copy_menu_open
    }

    pub fn has_live_selection(&self) -> bool {
        self.selected_live_session().is_some()
    }

    pub fn can_open_selected_pull_request(&self) -> bool {
        self.selected_live_session()
            .is_some_and(|session| session.pr_url.is_some())
    }

    pub fn can_copy(&self, target: CopyTarget) -> bool {
        self.selected_live_session()
            .is_some_and(|session| target.text_for(session).is_some())
    }

    pub fn can_fold_selected_session(&self) -> bool {
        matches!(self.selected_row(), Some(TableRow::Session(row)) if row.fold != Fold::Leaf)
    }

    pub fn can_dismiss_selected(&self) -> bool {
        self.is_tracking_unread()
            && self
                .selected_session()
                .is_some_and(|session| session.attention == Attention::Unread)
    }

    pub fn can_kill_selected(&self) -> bool {
        self.session_to_kill()
            .is_some_and(|session| session.attention != Attention::Ended)
    }

    pub fn has_session_needing_you(&self) -> bool {
        self.visible_sessions()
            .any(|(session, _)| session.attention.needs_you())
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    /// Handles the keys that act on the selected session in both the table and the detail
    /// view; returns whether it consumed the key.
    fn handle_session_action_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Char('?') => self.is_help_open = true,
            KeyCode::Char('x') => self.ask_to_kill_selected(),
            KeyCode::Char('a') if self.can_answer_prompts => self.answer_selected(Decision::Allow),
            KeyCode::Char('D') if self.can_answer_prompts => self.answer_selected(Decision::Deny),
            KeyCode::Char('o') => self.open_selected_directory(),
            KeyCode::Char('O') => self.open_selected_pull_request(),
            KeyCode::Char('y') => self.open_copy_menu(),
            _ => return false,
        }
        true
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

    /// A subagent runs inside its session's process, so killing one means killing its session.
    fn ask_to_kill_selected(&mut self) {
        if self.is_killing {
            return;
        }
        if !self.can_kill_selected() {
            return self.explain_refused_kill();
        }
        let Some(session) = self.session_to_kill() else {
            return;
        };
        let Some(process_start_time) = session.process_start_time.clone() else {
            let message = format!(
                "cannot kill {}: its process start time is unknown",
                session.name
            );
            self.fail(message);
            return;
        };
        self.kill_confirmation = Some(KillRequest {
            session_name: session.name.clone(),
            pid: session.pid,
            process_start_time,
            subagent_type: self
                .selected_subagent()
                .map(|subagent| subagent.agent_type.clone()),
        });
    }

    fn explain_refused_kill(&mut self) {
        let message = match self.session_to_kill() {
            Some(session) => format!("{} has ended, so there is nothing to kill", session.name),
            None => "select a single session to kill".to_owned(),
        };
        self.fail(message);
    }

    fn session_to_kill(&self) -> Option<&Session> {
        if let TableRow::EarlierSubagents(_) = self.selected_row()? {
            return None;
        }
        self.selected_session()
    }

    fn selected_live_session(&self) -> Option<&Session> {
        self.selected_session()
            .filter(|session| session.attention != Attention::Ended)
    }

    fn open_selected_directory(&mut self) {
        let Some(session) = self.selected_live_session() else {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        };
        let Some(template) = &self.open_command else {
            return self.fail(
                "o needs [actions] open_command in config.toml, e.g. open_command = \"goland {dir}\"",
            );
        };
        let request = ActionRequest {
            task: ActionTask::Launch(template.command_for(&session.cwd)),
            success_message: format!("opened {}", session.cwd.display()),
        };
        self.request_action(request);
    }

    fn open_selected_pull_request(&mut self) {
        let Some(session) = self.selected_live_session() else {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        };
        let Some(url) = &session.pr_url else {
            let message = format!("{} has no pull request", session.name);
            return self.fail(message);
        };
        match open_in_browser_command(url) {
            Ok(command) => {
                self.request_action(ActionRequest {
                    task: ActionTask::Launch(command),
                    success_message: format!("opened {url}"),
                });
            }
            Err(error) => {
                let message = format!("couldn't open the pull request: {error:#}");
                self.fail(message);
            }
        }
    }

    fn open_copy_menu(&mut self) {
        if self.selected_live_session().is_none() {
            return self.fail(NO_LIVE_SESSION_MESSAGE);
        }
        self.is_copy_menu_open = true;
    }

    fn handle_copy_menu_key(&mut self, key: KeyEvent) {
        let KeyCode::Char(typed) = key.code else {
            if key.code == KeyCode::Esc {
                self.is_copy_menu_open = false;
            }
            return;
        };
        if typed == 'q' || typed == 'y' {
            self.is_copy_menu_open = false;
        } else if let Some(target) = CopyTarget::from_key(typed) {
            self.copy_selected(target);
        }
    }

    fn copy_selected(&mut self, target: CopyTarget) {
        let Some(text) = self
            .selected_live_session()
            .and_then(|session| target.text_for(session))
        else {
            return;
        };
        self.is_copy_menu_open = false;
        self.request_action(ActionRequest {
            task: ActionTask::Copy(text),
            success_message: format!("copied {}", target.noun()),
        });
    }

    fn handle_help_key(&mut self, key: KeyEvent) {
        if matches!(
            key.code,
            KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Esc
        ) {
            self.is_help_open = false;
        }
    }

    fn answer_kill_confirmation(&mut self, key: KeyEvent) {
        let confirmation = self.kill_confirmation.take();
        if key.code == KeyCode::Char('y')
            && let Some(request) = confirmation
        {
            self.request_kill(request);
        }
    }

    fn change_view(&mut self, view: ViewMode) {
        let selected = self.selected_row_identity();
        self.view = view;
        self.rebuild_rows_keeping_selection(selected);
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

    /// On a subagent row, Space folds the session it belongs to.
    fn toggle_selected_fold(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        if let TableRow::Subagent(subagent_row) = row {
            let session_id = self.sessions[subagent_row.session_index].session_id.clone();
            self.set_fold(FoldKey::Session(session_id), false);
            return;
        }
        if let Some((key, is_expanded)) = self.fold_of(row) {
            self.set_fold(key, !is_expanded);
        }
    }

    fn expand_selected(&mut self) {
        let fold = self.selected_row().and_then(|row| self.fold_of(row));
        if let Some((key, false)) = fold {
            self.set_fold(key, true);
        }
    }

    fn collapse_selected_or_select_parent(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        if let Some((key, true)) = self.fold_of(row) {
            self.set_fold(key, false);
            return;
        }
        if let Some(parent_row) = row.parent_row() {
            self.selected_position = parent_row;
        }
    }

    fn expand_all_folds(&mut self) {
        self.set_every_fold(true);
    }

    fn collapse_all_folds(&mut self) {
        self.set_every_fold(false);
    }

    /// Covers every session with subagents in the tree view, or every group in the grouped
    /// views.
    fn set_every_fold(&mut self, is_expanded: bool) {
        let keys: Vec<FoldKey> = match self.view {
            ViewMode::Flat => Vec::new(),
            ViewMode::Tree => self
                .visible_sessions()
                .filter(|(session, _)| !session.subagents.is_empty())
                .map(|(session, _)| FoldKey::Session(session.session_id.clone()))
                .collect(),
            ViewMode::Project | ViewMode::Host => self
                .rows
                .iter()
                .filter_map(|row| match row {
                    TableRow::Group(group_row) => Some(FoldKey::Group(group_row.group.key.clone())),
                    _ => None,
                })
                .collect(),
        };
        let selected = self.selected_row_identity();
        for key in keys {
            self.fold_state.set_expanded(key, is_expanded);
        }
        self.rebuild_rows_keeping_selection(selected);
    }

    fn set_fold(&mut self, key: FoldKey, is_expanded: bool) {
        let selected = self.selected_row_identity();
        self.fold_state.set_expanded(key, is_expanded);
        self.rebuild_rows_keeping_selection(selected);
    }

    /// The fold a row controls and whether it is currently unfolded.
    fn fold_of(&self, row: &TableRow) -> Option<(FoldKey, bool)> {
        match row {
            TableRow::Group(group_row) => Some((
                FoldKey::Group(group_row.group.key.clone()),
                group_row.is_expanded,
            )),
            TableRow::Session(session_row) if session_row.fold != Fold::Leaf => Some((
                FoldKey::Session(self.sessions[session_row.session_index].session_id.clone()),
                session_row.fold == Fold::Expanded,
            )),
            TableRow::EarlierSubagents(earlier_row) => Some((
                FoldKey::EarlierSubagents(
                    self.sessions[earlier_row.session_index].session_id.clone(),
                ),
                false,
            )),
            TableRow::Session(_) | TableRow::Subagent(_) => None,
        }
    }

    fn handle_detail_view_key(&mut self, key: KeyEvent) {
        if self.handle_session_action_key(key) {
            return;
        }
        let page_height = i32::from(self.viewport.page_height.max(1));
        match key.code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::Char('q') => self.detail_view = None,
            KeyCode::Enter => self.request_jump_to_selected(),
            KeyCode::Char('j') | KeyCode::Down => self.scroll_detail_view_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_detail_view_by(-1),
            KeyCode::PageDown => self.scroll_detail_view_by(page_height),
            KeyCode::PageUp => self.scroll_detail_view_by(-page_height),
            KeyCode::Char('g') | KeyCode::Home => self.scroll_detail_view_to(0),
            KeyCode::Char('G') | KeyCode::End => {
                self.scroll_detail_view_to(self.viewport.max_scroll_offset);
            }
            _ => {}
        }
    }

    fn open_detail_view(&mut self) {
        let Some(session_id) = self.selected_session_id() else {
            return self.fail("select a single session to open its detail");
        };
        self.detail_view = Some(DetailView {
            session_id,
            scroll_offset: 0,
        });
    }

    fn close_detail_view_if_its_session_ended(&mut self) {
        let selected_session_id = self.selected_session_id();
        let has_session_ended = self
            .detail_view
            .as_ref()
            .is_some_and(|view| Some(&view.session_id) != selected_session_id.as_ref());
        if has_session_ended {
            self.detail_view = None;
        }
    }

    fn scroll_detail_view_by(&mut self, lines: i32) {
        let Some(view) = self.detail_view.as_ref() else {
            return;
        };
        let target = (i32::from(view.scroll_offset) + lines).max(0);
        self.scroll_detail_view_to(u16::try_from(target).unwrap_or(u16::MAX));
    }

    fn scroll_detail_view_to(&mut self, offset: u16) {
        let max_scroll_offset = self.viewport.max_scroll_offset;
        if let Some(view) = self.detail_view.as_mut() {
            view.scroll_offset = offset.min(max_scroll_offset);
        }
    }

    fn change_sort_order(&mut self, sort_order: SortOrder) {
        let selected = self.selected_row_identity();
        self.sort_order = sort_order;
        self.rebuild_rows_keeping_selection(selected);
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.close_search(),
            KeyCode::Enter => {
                if self.selected_session().is_some() {
                    self.request_jump_to_selected();
                    self.close_search();
                }
            }
            KeyCode::Down => self.select_next(),
            KeyCode::Up => self.select_previous(),
            KeyCode::PageDown => self.select_page_down(),
            KeyCode::PageUp => self.select_page_up(),
            _ if is_ctrl(key, 'n') => self.select_next(),
            _ if is_ctrl(key, 'p') => self.select_previous(),
            _ => self.edit_query(key),
        }
    }

    fn edit_query(&mut self, key: KeyEvent) {
        let Some(query) = self.search_query.as_mut() else {
            return;
        };
        let previous_text = query.text().to_owned();
        query.handle_key(key);
        if query.text() != previous_text {
            self.rebuild_rows();
            self.select_best_match();
        }
    }

    /// The best match is the first session row; in grouped views a header precedes it.
    fn select_best_match(&mut self) {
        self.selected_position = self
            .rows
            .iter()
            .position(|row| matches!(row, TableRow::Session(_)))
            .unwrap_or(0);
    }

    fn close_search(&mut self) {
        let selected = self.selected_row_identity();
        self.search_query = None;
        self.rebuild_rows_keeping_selection(selected);
    }

    fn rebuild_rows_keeping_selection(&mut self, selected: Option<RowIdentity>) {
        self.rebuild_rows();
        self.reselect(selected);
    }

    /// A query ranks the sessions by relevance; without one the sort order applies. The
    /// view then arranges them into rows.
    fn rebuild_rows(&mut self) {
        self.rebuild_session_matches();
        let groups = match self.view {
            ViewMode::Project => self
                .session_matches
                .iter()
                .map(|session_match| {
                    let cwd = &self.sessions[session_match.session_index].cwd;
                    grouping::project_of(self.repositories.resolve(cwd))
                })
                .collect(),
            ViewMode::Host => self
                .session_matches
                .iter()
                .map(|session_match| {
                    grouping::host_of(&self.sessions[session_match.session_index].location)
                })
                .collect(),
            ViewMode::Flat | ViewMode::Tree => Vec::new(),
        };
        let source = RowSource {
            sessions: &self.sessions,
            matches: &self.session_matches,
            marks: self.marks_store.as_ref(),
            fold_state: &self.fold_state,
            is_filtering: self.is_filtering(),
        };
        self.rows = match self.view {
            ViewMode::Flat => rows::flat_rows(&source),
            ViewMode::Tree => rows::tree_rows(&source),
            ViewMode::Project | ViewMode::Host => rows::grouped_rows(&source, &groups),
        };
    }

    fn resolve_repositories(&mut self) {
        for session in &self.sessions {
            self.repositories.resolve(&session.cwd);
        }
    }

    fn rebuild_session_matches(&mut self) {
        let query = self.search_query.as_ref().map_or("", QueryInput::text);
        self.session_matches = self.searcher.search(&self.sessions, query);
        if self.is_filtering() {
            return;
        }
        let sort_order = self.sort_order;
        let sessions = &self.sessions;
        self.session_matches.sort_by(|left, right| {
            sort_order.compare(
                &sessions[left.session_index],
                &sessions[right.session_index],
            )
        });
        self.float_pinned_sessions_up();
    }

    fn selected_row_identity(&self) -> Option<RowIdentity> {
        self.selected_row().map(|row| self.identity_of(row))
    }

    fn identity_of(&self, row: &TableRow) -> RowIdentity {
        let session_id = |session_index: usize| self.sessions[session_index].session_id.clone();
        match row {
            TableRow::Group(group_row) => RowIdentity::Group(group_row.group.key.clone()),
            TableRow::Session(session_row) => {
                RowIdentity::Session(session_id(session_row.session_index))
            }
            TableRow::Subagent(subagent_row) => RowIdentity::Subagent {
                session_id: session_id(subagent_row.session_index),
                agent_id: self.sessions[subagent_row.session_index].subagents
                    [subagent_row.subagent_index]
                    .agent_id
                    .clone(),
            },
            TableRow::EarlierSubagents(earlier_row) => {
                RowIdentity::EarlierSubagents(session_id(earlier_row.session_index))
            }
        }
    }

    /// Finds the row again after the rows were rebuilt. A row that is gone falls back to
    /// its session, then to the group holding that session, then to the same position.
    fn reselect(&mut self, identity: Option<RowIdentity>) {
        let new_position = identity.and_then(|identity| {
            self.position_of(&identity).or_else(|| {
                let session_id = identity.session_id()?;
                self.position_of(&RowIdentity::Session(session_id.to_owned()))
                    .or_else(|| self.position_of_group_holding(session_id))
            })
        });
        self.selected_position = new_position
            .unwrap_or(self.selected_position)
            .min(self.rows.len().saturating_sub(1));
    }

    fn position_of(&self, identity: &RowIdentity) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| self.identity_of(row) == *identity)
    }

    fn position_of_group_holding(&self, session_id: &str) -> Option<usize> {
        self.rows.iter().position(|row| match row {
            TableRow::Group(group_row) => group_row
                .session_indices
                .iter()
                .any(|&session_index| self.sessions[session_index].session_id == session_id),
            _ => false,
        })
    }

    fn selected_session_id(&self) -> Option<String> {
        self.selected_session()
            .map(|session| session.session_id.clone())
    }

    fn request_jump_to_selected(&mut self) {
        if self.running_jump_target.is_some() {
            return;
        }
        let Some(session) = self.selected_session() else {
            return;
        };
        let target = session.name.clone();
        self.requested_jump = Some(JumpRequest {
            location: session.location.clone(),
            cwd: session.cwd.clone(),
        });
        self.show_action_status(ActionStatusKind::Running, format!("jumping to {target}…"));
        self.running_jump_target = Some(target);
        self.mark_selected_session_seen();
    }

    fn dismiss_selected_if_unread(&mut self) {
        if !self.can_dismiss_selected() {
            return self.explain_refused_dismiss();
        }
        let neighbour = self.identity_of_neighbouring_session_row();
        self.mark_selected_session_seen();
        if neighbour.is_some() {
            self.reselect(neighbour);
        }
    }

    fn explain_refused_dismiss(&mut self) {
        let message = if !self.is_tracking_unread() {
            "unread tracking is off (track_unread)".to_owned()
        } else if let Some(session) = self.selected_session() {
            format!("{} is not unread", session.name)
        } else {
            "select a session to dismiss it".to_owned()
        };
        self.fail(message);
    }

    /// The row after the selected session's rows, or the one before them when it is last.
    fn identity_of_neighbouring_session_row(&self) -> Option<RowIdentity> {
        let selected_index = self.selected_index()?;
        let session_index = self.selected_session_index();
        let is_other_row = |row: &&TableRow| row.session_index() != session_index;
        let following = self.rows[selected_index..].iter().find(is_other_row);
        let preceding = || self.rows[..selected_index].iter().rev().find(is_other_row);
        following
            .or_else(preceding)
            .map(|row| self.identity_of(row))
    }

    /// Takes effect at once: an unread session turns idle and drops to its new place.
    fn mark_selected_session_seen(&mut self) {
        let Some(session_index) = self.selected_session_index() else {
            return;
        };
        let Some(store) = self.seen_store.as_mut() else {
            return;
        };
        let session = &mut self.sessions[session_index];
        store.mark_seen(session);
        let was_unread = session.attention == Attention::Unread;
        if was_unread {
            session.attention = Attention::Idle;
        }
        self.save_seen_store();
        if was_unread {
            let selected = self.selected_row_identity();
            self.rebuild_rows_keeping_selection(selected);
        }
    }

    /// Enabling the feature should not flood the user with sessions that finished long ago.
    fn seed_seen_store_on_first_run(&mut self) {
        let Some(store) = self
            .seen_store
            .as_mut()
            .filter(|store| store.needs_seeding())
        else {
            return;
        };
        store.mark_idle_sessions_seen(&self.sessions);
        self.save_seen_store();
    }

    fn mark_unread_sessions(&mut self) {
        let Some(store) = self.seen_store.as_ref() else {
            return;
        };
        for session in self
            .sessions
            .iter_mut()
            .filter(|session| store.is_unread(session))
        {
            session.attention = Attention::Unread;
        }
    }

    fn record_observed_cost(&mut self) {
        let Some(ledger) = self.cost_ledger.as_mut() else {
            return;
        };
        let today = Day::today();
        ledger.record(&self.sessions, today);
        if !ledger.has_unsaved_changes() {
            return;
        }
        self.cost_error = ledger
            .save(today)
            .err()
            .map(|error| format!("observed cost not saved: {error:#}"));
    }

    fn save_seen_store(&mut self) {
        let Some(store) = self.seen_store.as_mut() else {
            return;
        };
        self.seen_error = store
            .save(&self.sessions)
            .err()
            .map(|error| format!("unread marks not saved: {error:#}"));
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.show_action_status(ActionStatusKind::Failed, message.into());
    }

    fn succeed(&mut self, message: impl Into<String>) {
        self.show_action_status(ActionStatusKind::Succeeded, message.into());
    }

    fn show_action_status(&mut self, kind: ActionStatusKind, message: String) {
        self.action_status = Some(ActionStatus {
            kind,
            message,
            shown_at: Instant::now(),
        });
    }

    fn select_next(&mut self) {
        if self.selected_position + 1 < self.rows.len() {
            self.selected_position += 1;
        }
    }

    fn select_previous(&mut self) {
        self.selected_position = self.selected_position.saturating_sub(1);
    }

    fn select_page_down(&mut self) {
        let last_row = self.rows.len().saturating_sub(1);
        self.selected_position = (self.selected_position + self.page_height()).min(last_row);
    }

    fn select_page_up(&mut self) {
        self.selected_position = self.selected_position.saturating_sub(self.page_height());
    }

    /// Rows visible in the table on screen, at least one before the first draw.
    fn page_height(&self) -> usize {
        usize::from(self.viewport.page_height.max(1))
    }

    fn select_next_needing_you(&mut self) {
        let row_count = self.rows.len();
        let selected = self.selected_position;
        let next = (1..=row_count)
            .map(|step| (selected + step) % row_count)
            .find(|&position| self.is_row_needing_you(position));
        self.selected_position = next.unwrap_or(selected);
    }

    fn select_previous_needing_you(&mut self) {
        let row_count = self.rows.len();
        let selected = self.selected_position;
        let previous = (1..=row_count)
            .map(|step| (selected + row_count - step) % row_count)
            .find(|&position| self.is_row_needing_you(position));
        self.selected_position = previous.unwrap_or(selected);
    }

    /// A session waiting for or unread by the user, or a folded group hiding one.
    fn is_row_needing_you(&self, position: usize) -> bool {
        let needs_you = |session_index: usize| self.sessions[session_index].attention.needs_you();
        match &self.rows[position] {
            TableRow::Session(row) => needs_you(row.session_index),
            TableRow::Group(row) => {
                !row.is_expanded && row.session_indices.iter().copied().any(needs_you)
            }
            TableRow::Subagent(_) | TableRow::EarlierSubagents(_) => false,
        }
    }
}

/// What a selected row is, independent of where the rebuilt table puts it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowIdentity {
    Group(String),
    Session(String),
    Subagent {
        session_id: String,
        agent_id: String,
    },
    EarlierSubagents(String),
}

impl RowIdentity {
    fn session_id(&self) -> Option<&str> {
        match self {
            RowIdentity::Group(_) => None,
            RowIdentity::Session(session_id)
            | RowIdentity::Subagent { session_id, .. }
            | RowIdentity::EarlierSubagents(session_id) => Some(session_id),
        }
    }
}

fn is_ctrl(key: KeyEvent, letter: char) -> bool {
    key.code == KeyCode::Char(letter) && key.modifiers.contains(KeyModifiers::CONTROL)
}

#[cfg(test)]
mod scripted_provider;

#[cfg(test)]
mod tests {
    use std::fs;

    use super::scripted_provider::ScriptedProvider;
    use super::*;

    use crate::jump::CommandLine;
    use crate::model::{Attention, AttentionSource, EpochMillis};
    use crate::provider::FixedProvider;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(letter: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL)
    }

    fn type_text(app: &mut App, text: &str) {
        text.chars()
            .for_each(|typed| app.handle_key(press(KeyCode::Char(typed))));
    }

    fn session(session_id: &str) -> Session {
        Session {
            session_id: session_id.into(),
            name: session_id.into(),
            ..Session::default()
        }
    }

    fn waiting(session_id: &str) -> Session {
        Session {
            attention: Attention::NeedsAnswer,
            ..session(session_id)
        }
    }

    fn app_with(sessions: Vec<Session>) -> App {
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]);
        app.refresh();
        app
    }

    fn app_with_sessions(count: u32) -> App {
        app_with(
            (1..=count)
                .map(|pid| Session {
                    pid,
                    ..session(&format!("s{pid}"))
                })
                .collect(),
        )
    }

    fn app_with_refreshes(batches: Vec<Vec<Session>>) -> App {
        let mut app = App::new(vec![Box::new(ScriptedProvider(batches.into()))]);
        app.refresh();
        app
    }

    fn selected_session_id(app: &App) -> Option<&str> {
        app.selected_session()
            .map(|session| session.session_id.as_str())
    }

    fn visible_session_ids(app: &App) -> Vec<&str> {
        app.visible_sessions()
            .map(|(session, _)| session.session_id.as_str())
            .collect()
    }

    #[test]
    fn selection_follows_the_session_when_it_moves() {
        let mut app = app_with_refreshes(vec![
            vec![session("a"), session("b"), session("c")],
            vec![session("c"), session("a"), session("b")],
        ]);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(selected_session_id(&app), Some("b"));
        assert_eq!(app.selected_index(), Some(2));
    }

    #[test]
    fn selection_keeps_its_position_when_the_session_ends() {
        let mut app = app_with_refreshes(vec![
            vec![session("a"), session("b"), session("c")],
            vec![session("a"), session("c")],
        ]);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(selected_session_id(&app), Some("c"));
    }

    #[test]
    fn selection_clamps_when_the_last_session_ends() {
        let mut app =
            app_with_refreshes(vec![vec![session("a"), session("b")], vec![session("a")]]);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(selected_session_id(&app), Some("a"));
    }

    #[test]
    fn q_quits() {
        let mut app = app_with_sessions(0);

        app.handle_key(press(KeyCode::Char('q')));

        assert!(app.should_quit());
    }

    #[test]
    fn ctrl_c_quits() {
        let mut app = app_with_sessions(0);

        app.handle_key(ctrl('c'));

        assert!(app.should_quit());
    }

    #[test]
    fn plain_c_does_not_quit() {
        let mut app = app_with_sessions(0);

        app.handle_key(press(KeyCode::Char('c')));

        assert!(!app.should_quit());
    }

    #[test]
    fn selection_is_empty_without_sessions() {
        let mut app = app_with_sessions(0);

        app.handle_key(press(KeyCode::Char('j')));

        assert_eq!(app.selected_index(), None);
    }

    #[test]
    fn j_and_down_move_selection_forward() {
        let mut app = app_with_sessions(3);

        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Down));

        assert_eq!(app.selected_index(), Some(2));
    }

    #[test]
    fn selection_stops_at_last_session() {
        let mut app = app_with_sessions(2);

        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Char('j')));

        assert_eq!(app.selected_session().map(|session| session.pid), Some(2));
    }

    #[test]
    fn k_and_up_move_selection_back_and_stop_at_first() {
        let mut app = app_with_sessions(3);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('k')));
        app.handle_key(press(KeyCode::Up));

        assert_eq!(app.selected_index(), Some(0));
    }

    #[test]
    fn key_release_is_ignored() {
        let mut app = app_with_sessions(0);
        let mut release = press(KeyCode::Char('q'));
        release.kind = KeyEventKind::Release;

        app.handle_key(release);

        assert!(!app.should_quit());
    }

    #[test]
    fn slash_opens_an_empty_search_bar() {
        let mut app = app_with_sessions(2);

        app.handle_key(press(KeyCode::Char('/')));

        assert_eq!(app.search_query().map(QueryInput::text), Some(""));
        assert_eq!(visible_session_ids(&app), ["s1", "s2"]);
    }

    #[test]
    fn typing_in_search_filters_live_and_selects_the_best_match() {
        let mut app = app_with(vec![session("abtop"), session("flock"), session("folk")]);
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "flo");

        assert_eq!(visible_session_ids(&app), ["flock"]);
        assert_eq!(selected_session_id(&app), Some("flock"));
    }

    #[test]
    fn q_j_and_k_are_typed_into_the_query_while_searching() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "qjk");

        assert!(!app.should_quit());
        assert_eq!(app.search_query().map(QueryInput::text), Some("qjk"));
    }

    #[test]
    fn ctrl_c_quits_while_searching() {
        let mut app = app_with_sessions(1);
        app.handle_key(press(KeyCode::Char('/')));

        app.handle_key(ctrl('c'));

        assert!(app.should_quit());
    }

    #[test]
    fn arrows_and_ctrl_n_p_move_within_the_results() {
        let mut app = app_with(vec![
            session("flock-a"),
            session("abtop"),
            session("flock-b"),
        ]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");

        app.handle_key(press(KeyCode::Down));
        let after_down = selected_session_id(&app).map(str::to_owned);
        app.handle_key(ctrl('p'));
        let after_ctrl_p = selected_session_id(&app).map(str::to_owned);
        app.handle_key(ctrl('n'));

        assert_eq!(after_down.as_deref(), Some("flock-b"));
        assert_eq!(after_ctrl_p.as_deref(), Some("flock-a"));
        assert_eq!(selected_session_id(&app), Some("flock-b"));
    }

    #[test]
    fn esc_clears_the_search_and_keeps_the_selected_session() {
        let mut app = app_with(vec![session("abtop"), session("flock")]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");

        app.handle_key(press(KeyCode::Esc));

        assert!(app.search_query().is_none());
        assert_eq!(visible_session_ids(&app), ["abtop", "flock"]);
        assert_eq!(selected_session_id(&app), Some("flock"));
    }

    #[test]
    fn refresh_reruns_the_search_and_keeps_the_selection_by_session() {
        let mut app = app_with_refreshes(vec![
            vec![session("flock-a"), session("flock-b")],
            vec![session("flock-new"), session("flock-b"), session("flock-a")],
        ]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");
        app.handle_key(press(KeyCode::Down));

        app.refresh();

        assert_eq!(visible_session_ids(&app).len(), 3);
        assert_eq!(selected_session_id(&app), Some("flock-b"));
    }

    #[test]
    fn enter_in_search_requests_a_jump_and_closes_the_bar() {
        let mut app = app_with(vec![
            session("abtop"),
            Session {
                location: Location::Tmux { pane: "%4".into() },
                cwd: "/work/flock".into(),
                ..session("flock")
            },
        ]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");

        app.handle_key(press(KeyCode::Enter));

        assert!(app.search_query().is_none());
        assert_eq!(
            app.take_jump_request(),
            Some(JumpRequest {
                location: Location::Tmux { pane: "%4".into() },
                cwd: "/work/flock".into(),
            })
        );
        assert_eq!(selected_session_id(&app), Some("flock"));
    }

    #[test]
    fn enter_with_no_match_keeps_searching() {
        let mut app = app_with(vec![session("abtop")]);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "zzz");

        app.handle_key(press(KeyCode::Enter));

        assert!(app.search_query().is_some());
        assert_eq!(app.take_jump_request(), None);
    }

    #[test]
    fn enter_outside_search_requests_a_jump_to_the_selected_session() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Enter));

        assert!(app.take_jump_request().is_some());
        let status = app.action_status(Instant::now()).expect("running status");
        assert_eq!(status.kind, ActionStatusKind::Running);
        assert_eq!(status.message, "jumping to s2…");
    }

    #[test]
    fn a_second_enter_while_a_jump_runs_is_ignored() {
        let mut app = app_with_sessions(1);
        app.handle_key(press(KeyCode::Enter));
        app.take_jump_request();

        app.handle_key(press(KeyCode::Enter));

        assert_eq!(app.take_jump_request(), None);
    }

    #[test]
    fn n_and_shift_n_cycle_through_inbox_sessions_and_wrap() {
        let mut app = app_with(vec![
            waiting("w1"),
            waiting("w2"),
            session("busy1"),
            session("busy2"),
        ]);
        let mut visited = Vec::new();

        for key in ['n', 'n', 'N', 'N'] {
            app.handle_key(press(KeyCode::Char(key)));
            visited.push(selected_session_id(&app).unwrap_or_default().to_owned());
        }

        assert_eq!(visited, ["w2", "w1", "w2", "w1"]);
    }

    #[test]
    fn help_popup_swallows_keys_but_closes_on_q_and_still_quits_on_ctrl_c() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('?')));

        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Char('q')));

        assert_eq!(selected_session_id(&app), Some("s1"));
        assert!(!app.is_help_open());
        assert!(!app.should_quit());

        app.handle_key(press(KeyCode::Char('?')));
        app.handle_key(ctrl('c'));

        assert!(app.should_quit());
    }

    #[test]
    fn kill_confirmation_takes_precedence_over_the_help_popup() {
        let mut app = app_with(vec![Session {
            process_start_time: Some("Mon Dec  7 14:26:39 2026".into()),
            ..session("a")
        }]);
        app.handle_key(press(KeyCode::Char('x')));
        app.handle_key(press(KeyCode::Char('?')));

        assert!(!app.is_help_open());
        assert_eq!(app.kill_confirmation(), None);
    }

    #[test]
    fn n_jumps_from_a_working_session_to_the_next_inbox_session() {
        let mut app = app_with(vec![waiting("w1"), session("busy1"), session("busy2")]);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('n')));

        assert_eq!(selected_session_id(&app), Some("w1"));
    }

    #[test]
    fn n_without_inbox_sessions_keeps_the_selection() {
        let mut app = app_with(vec![session("busy1"), session("busy2")]);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('n')));

        assert_eq!(selected_session_id(&app), Some("busy2"));
    }

    fn finished(session_id: &str, status_time: u64) -> Session {
        Session {
            attention: Attention::Idle,
            attention_source: AttentionSource::Reported,
            status_updated_at: Some(EpochMillis(status_time)),
            model: Some("claude-sonnet-5-5".into()),
            ..session(session_id)
        }
    }

    fn seen_path(directory: &tempfile::TempDir) -> PathBuf {
        directory.path().join("seen.json")
    }

    fn tracking_app(directory: &tempfile::TempDir, batches: Vec<Vec<Session>>) -> App {
        let mut app = App::new(vec![Box::new(ScriptedProvider(batches.into()))])
            .track_unread(Some(seen_path(directory)));
        app.refresh();
        app
    }

    fn attention_of(app: &App, session_id: &str) -> Attention {
        app.sessions()
            .iter()
            .find(|session| session.session_id == session_id)
            .map(|session| session.attention)
            .unwrap_or_else(|| panic!("no session {session_id}"))
    }

    fn seed_existing_file(directory: &tempfile::TempDir) {
        SeenStore::load(seen_path(directory))
            .expect("store loads")
            .save(&[])
            .expect("save succeeds");
    }

    #[test]
    fn without_tracking_a_finished_session_stays_idle_and_no_file_is_written() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut app = app_with(vec![finished("a", 100)]);

        app.handle_key(press(KeyCode::Char('d')));

        assert_eq!(attention_of(&app, "a"), Attention::Idle);
        assert!(!seen_path(&directory).exists());
        assert!(!app.is_tracking_unread());
    }

    #[test]
    fn the_first_run_marks_existing_idle_sessions_seen_and_writes_the_file() {
        let directory = tempfile::tempdir().expect("temp dir");

        let app = tracking_app(&directory, vec![vec![finished("old", 100)]]);

        assert_eq!(attention_of(&app, "old"), Attention::Idle);
        assert!(seen_path(&directory).exists());
        assert_eq!(app.seen_error(), None);
    }

    #[test]
    fn a_session_finishing_after_the_first_run_is_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut app = tracking_app(
            &directory,
            vec![
                vec![finished("a", 100)],
                vec![finished("a", 100), finished("b", 200)],
            ],
        );

        app.refresh();

        assert_eq!(attention_of(&app, "a"), Attention::Idle);
        assert_eq!(attention_of(&app, "b"), Attention::Unread);
    }

    #[test]
    fn with_an_existing_file_every_unseen_finished_session_is_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);

        let app = tracking_app(&directory, vec![vec![finished("a", 100)]]);

        assert_eq!(attention_of(&app, "a"), Attention::Unread);
    }

    #[test]
    fn a_session_that_is_not_idle_is_not_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let working = Session {
            attention: Attention::Working,
            ..finished("a", 100)
        };

        let app = tracking_app(&directory, vec![vec![working]]);

        assert_eq!(attention_of(&app, "a"), Attention::Working);
    }

    #[test]
    fn dismissing_marks_the_session_seen_at_once_and_it_stays_seen_after_a_refresh() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);

        app.handle_key(press(KeyCode::Char('d')));
        assert_eq!(attention_of(&app, "a"), Attention::Idle);
        app.refresh();

        assert_eq!(attention_of(&app, "a"), Attention::Idle);
    }

    #[test]
    fn a_dismissed_session_is_unread_again_when_it_finishes_another_turn() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(
            &directory,
            vec![vec![finished("a", 100)], vec![finished("a", 200)]],
        );
        app.handle_key(press(KeyCode::Char('d')));

        app.refresh();

        assert_eq!(attention_of(&app, "a"), Attention::Unread);
    }

    #[test]
    fn dismissing_survives_a_restart() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);
        app.handle_key(press(KeyCode::Char('d')));

        let restarted = tracking_app(&directory, vec![vec![finished("a", 100)]]);

        assert_eq!(attention_of(&restarted, "a"), Attention::Idle);
    }

    #[test]
    fn dismissing_selects_the_next_row_instead_of_following_the_dismissed_session() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(
            &directory,
            vec![vec![
                finished("a", 300),
                finished("b", 200),
                finished("c", 100),
            ]],
        );
        let dismissed = selected_session_id(&app).map(str::to_owned);
        app.handle_key(press(KeyCode::Char('j')));
        let next = selected_session_id(&app).map(str::to_owned);
        app.handle_key(press(KeyCode::Char('k')));

        app.handle_key(press(KeyCode::Char('d')));

        assert_ne!(selected_session_id(&app).map(str::to_owned), dismissed);
        assert_eq!(selected_session_id(&app).map(str::to_owned), next);
    }

    #[test]
    fn dismissing_the_last_row_selects_the_one_before_it() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(
            &directory,
            vec![vec![finished("a", 300), finished("b", 200)]],
        );
        let first = selected_session_id(&app).map(str::to_owned);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('d')));

        assert_eq!(selected_session_id(&app).map(str::to_owned), first);
    }

    #[test]
    fn dismissing_a_session_that_is_not_unread_changes_nothing() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let working = Session {
            attention: Attention::Working,
            ..finished("a", 100)
        };
        let mut app = tracking_app(&directory, vec![vec![working], vec![finished("a", 100)]]);

        app.handle_key(press(KeyCode::Char('d')));
        app.refresh();

        assert_eq!(attention_of(&app, "a"), Attention::Unread);
    }

    #[test]
    fn jumping_to_an_unread_session_marks_it_seen() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);

        app.handle_key(press(KeyCode::Enter));

        assert!(app.take_jump_request().is_some());
        assert_eq!(attention_of(&app, "a"), Attention::Idle);
    }

    #[test]
    fn jumping_to_a_working_session_makes_its_next_finish_unread() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let working = Session {
            attention: Attention::Working,
            ..finished("a", 100)
        };
        let mut app = tracking_app(
            &directory,
            vec![
                vec![working],
                vec![finished("a", 100)],
                vec![finished("a", 200)],
            ],
        );
        app.handle_key(press(KeyCode::Enter));

        app.refresh();
        assert_eq!(attention_of(&app, "a"), Attention::Idle);
        app.refresh();

        assert_eq!(attention_of(&app, "a"), Attention::Unread);
    }

    #[test]
    fn marking_seen_prunes_sessions_that_are_gone() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(
            &directory,
            vec![
                vec![finished("gone", 100), finished("a", 100)],
                vec![finished("a", 100)],
            ],
        );
        app.handle_key(press(KeyCode::Char('d')));
        app.refresh();
        app.handle_key(press(KeyCode::Char('d')));

        let text = fs::read_to_string(seen_path(&directory)).expect("file exists");

        assert!(!text.contains("gone"), "{text}");
    }

    #[test]
    fn a_corrupt_file_turns_tracking_off_and_is_reported_and_kept() {
        let directory = tempfile::tempdir().expect("temp dir");
        fs::write(seen_path(&directory), "{not json").expect("write file");

        let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);
        app.handle_key(press(KeyCode::Char('d')));

        assert_eq!(attention_of(&app, "a"), Attention::Idle);
        assert!(
            app.seen_error()
                .is_some_and(|error| error.contains("seen.json"))
        );
        assert_eq!(
            fs::read_to_string(seen_path(&directory)).expect("file kept"),
            "{not json"
        );
    }

    #[test]
    fn a_failed_write_is_reported_and_the_mark_still_applies() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(&directory, vec![vec![finished("a", 100)]]);
        fs::remove_file(seen_path(&directory)).expect("remove file");
        fs::create_dir(seen_path(&directory)).expect("block the file path");

        app.handle_key(press(KeyCode::Char('d')));

        assert_eq!(attention_of(&app, "a"), Attention::Idle);
        assert!(
            app.seen_error()
                .is_some_and(|error| error.contains("not saved"))
        );
    }

    #[test]
    fn tracking_without_a_state_directory_is_reported() {
        let app = App::new(Vec::new()).track_unread(None);

        assert!(app.seen_error().is_some());
        assert!(!app.is_tracking_unread());
    }

    #[test]
    fn n_visits_unread_sessions_along_with_inbox_sessions() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let mut app = tracking_app(
            &directory,
            vec![vec![waiting("w"), finished("u", 100), session("busy")]],
        );
        let mut visited = Vec::new();

        for _ in 0..3 {
            app.handle_key(press(KeyCode::Char('n')));
            visited.push(selected_session_id(&app).unwrap_or_default().to_owned());
        }

        assert_eq!(visited, ["u", "w", "u"]);
    }

    fn costing(session_id: &str, cost: Option<f64>) -> Session {
        Session {
            estimated_cost_usd: cost,
            ..session(session_id)
        }
    }

    fn with_page_height(mut app: App, page_height: u16) -> App {
        app.set_viewport(Viewport {
            page_height,
            max_scroll_offset: 0,
        });
        app
    }

    #[test]
    fn page_down_and_page_up_move_the_selection_by_the_visible_rows() {
        let mut app = with_page_height(app_with_sessions(10), 4);

        app.handle_key(press(KeyCode::PageDown));
        assert_eq!(app.selected_index(), Some(4));
        app.handle_key(press(KeyCode::PageUp));

        assert_eq!(app.selected_index(), Some(0));
    }

    #[test]
    fn paging_stops_at_both_ends_of_the_table() {
        let mut app = with_page_height(app_with_sessions(5), 4);

        app.handle_key(press(KeyCode::PageDown));
        app.handle_key(press(KeyCode::PageDown));
        assert_eq!(app.selected_index(), Some(4));
        app.handle_key(press(KeyCode::PageUp));
        app.handle_key(press(KeyCode::PageUp));

        assert_eq!(app.selected_index(), Some(0));
    }

    #[test]
    fn paging_moves_one_row_before_the_table_has_been_drawn() {
        let mut app = app_with_sessions(3);

        app.handle_key(press(KeyCode::PageDown));

        assert_eq!(app.selected_index(), Some(1));
    }

    #[test]
    fn page_down_moves_among_the_matches_while_searching() {
        let mut app = with_page_height(app_with_sessions(10), 3);
        app.handle_key(press(KeyCode::Char('/')));
        app.handle_key(press(KeyCode::Char('s')));

        app.handle_key(press(KeyCode::PageDown));

        assert_eq!(app.selected_index(), Some(3));
    }

    fn sort_by_cost(app: &mut App) {
        while app.sort_order().column != SortColumn::Cost {
            app.handle_key(press(KeyCode::Char('s')));
        }
        assert_eq!(app.sort_order().column, SortColumn::Cost);
    }

    #[test]
    fn s_cycles_the_sort_column_and_shift_s_reverses_it() {
        let mut app = app_with_sessions(1);
        let mut visited = Vec::new();

        for _ in 0..7 {
            app.handle_key(press(KeyCode::Char('s')));
            visited.push(app.sort_order().column);
        }
        app.handle_key(press(KeyCode::Char('S')));

        assert_eq!(
            visited,
            [
                SortColumn::Name,
                SortColumn::Age,
                SortColumn::Compaction,
                SortColumn::Context,
                SortColumn::Tokens,
                SortColumn::Cost,
                SortColumn::Attention,
            ]
        );
        assert_eq!(app.sort_order().direction, SortDirection::Descending);
    }

    #[test]
    fn sorting_by_cost_puts_sessions_without_a_cost_last_in_both_directions() {
        let mut app = app_with(vec![
            costing("unknown", None),
            costing("cheap", Some(0.5)),
            costing("pricey", Some(8.0)),
        ]);
        sort_by_cost(&mut app);
        let descending = visible_session_ids(&app)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();

        app.handle_key(press(KeyCode::Char('S')));

        assert_eq!(descending, ["pricey", "cheap", "unknown"]);
        assert_eq!(visible_session_ids(&app), ["cheap", "pricey", "unknown"]);
    }

    #[test]
    fn selection_stays_on_the_session_across_sort_changes() {
        let mut app = app_with(vec![
            costing("pricey", Some(8.0)),
            costing("cheap", Some(0.5)),
            costing("mid", Some(2.0)),
        ]);
        app.handle_key(press(KeyCode::Char('j')));

        sort_by_cost(&mut app);
        let selected_after_sort = selected_session_id(&app).map(str::to_owned);
        app.handle_key(press(KeyCode::Char('S')));

        assert_eq!(selected_after_sort.as_deref(), Some("cheap"));
        assert_eq!(selected_session_id(&app), Some("cheap"));
        assert_eq!(app.selected_index(), Some(0));
    }

    #[test]
    fn sort_order_survives_refreshes_and_keeps_the_selection() {
        let mut app = app_with_refreshes(vec![
            vec![costing("a", Some(1.0)), costing("b", Some(2.0))],
            vec![
                costing("a", Some(5.0)),
                costing("b", Some(2.0)),
                costing("c", Some(3.0)),
            ],
        ]);
        sort_by_cost(&mut app);
        app.handle_key(press(KeyCode::Char('j')));

        app.refresh();

        assert_eq!(visible_session_ids(&app), ["a", "c", "b"]);
        assert_eq!(selected_session_id(&app), Some("a"));
    }

    #[test]
    fn a_search_query_ranks_by_relevance_and_the_sort_returns_when_it_is_cleared() {
        let mut app = app_with(vec![
            Session {
                last_prompt: Some("port flock".into()),
                ..costing("pricey", Some(9.0))
            },
            costing("flock", Some(1.0)),
        ]);
        sort_by_cost(&mut app);
        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "flock");
        let while_searching = visible_session_ids(&app)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();

        app.handle_key(press(KeyCode::Esc));

        assert_eq!(while_searching, ["flock", "pricey"]);
        assert_eq!(visible_session_ids(&app), ["pricey", "flock"]);
    }

    #[test]
    fn s_is_typed_into_the_query_while_searching() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "sS");

        assert_eq!(app.search_query().map(QueryInput::text), Some("sS"));
        assert_eq!(app.sort_order(), SortOrder::default());
    }

    fn app_in_detail_view(viewport: Viewport) -> App {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Tab));
        app.set_viewport(viewport);
        app
    }

    fn detail_scroll_offset(app: &App) -> Option<u16> {
        app.detail_view().map(DetailView::scroll_offset)
    }

    const TALL_CONTENT: Viewport = Viewport {
        page_height: 10,
        max_scroll_offset: 25,
    };

    #[test]
    fn tab_and_i_open_the_detail_view_at_the_top() {
        for key in [KeyCode::Tab, KeyCode::Char('i')] {
            let mut app = app_with_sessions(1);

            app.handle_key(press(key));

            assert_eq!(detail_scroll_offset(&app), Some(0));
        }
    }

    #[test]
    fn tab_on_a_group_of_several_sessions_explains_why_no_detail_view_opens() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", session("a")),
                in_project("alpha", session("b")),
            ],
        );

        app.handle_key(press(KeyCode::Tab));

        assert_eq!(app.detail_view(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("select a single session to open its detail")
        );
    }

    #[test]
    fn detail_view_scrolls_by_line_and_page_within_its_content() {
        let mut app = app_in_detail_view(TALL_CONTENT);
        let mut offsets = Vec::new();

        for code in [
            KeyCode::Char('j'),
            KeyCode::Down,
            KeyCode::PageDown,
            KeyCode::Char('k'),
            KeyCode::PageDown,
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::Char('g'),
            KeyCode::Up,
            KeyCode::Char('G'),
        ] {
            app.handle_key(press(code));
            offsets.push(detail_scroll_offset(&app).unwrap_or_default());
        }

        assert_eq!(offsets, [1, 2, 12, 11, 21, 25, 15, 0, 0, 25]);
    }

    #[test]
    fn shrinking_content_clamps_the_detail_scroll() {
        let mut app = app_in_detail_view(TALL_CONTENT);
        app.handle_key(press(KeyCode::Char('G')));

        app.set_viewport(Viewport {
            page_height: 10,
            max_scroll_offset: 4,
        });

        assert_eq!(detail_scroll_offset(&app), Some(4));
    }

    #[test]
    fn esc_tab_and_q_close_the_detail_view_without_quitting() {
        for key in [KeyCode::Esc, KeyCode::Tab, KeyCode::Char('q')] {
            let mut app = app_in_detail_view(TALL_CONTENT);

            app.handle_key(press(key));

            assert!(app.detail_view().is_none());
            assert!(!app.should_quit());
            assert_eq!(selected_session_id(&app), Some("s2"));
        }
    }

    #[test]
    fn enter_in_the_detail_view_jumps_and_keeps_it_open() {
        let mut app = app_in_detail_view(TALL_CONTENT);

        app.handle_key(press(KeyCode::Enter));

        assert!(app.take_jump_request().is_some());
        assert!(app.detail_view().is_some());
    }

    #[test]
    fn detail_view_closes_when_its_session_ends() {
        let mut app =
            app_with_refreshes(vec![vec![session("a"), session("b")], vec![session("a")]]);
        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Tab));

        app.refresh();

        assert!(app.detail_view().is_none());
    }

    #[test]
    fn detail_view_stays_open_while_its_session_moves() {
        let mut app = app_with_refreshes(vec![
            vec![session("a"), session("b")],
            vec![waiting("b"), session("a")],
        ]);
        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Tab));

        app.refresh();

        assert!(app.detail_view().is_some());
        assert_eq!(selected_session_id(&app), Some("b"));
    }

    fn finished_jump_status(app: &mut App, result: anyhow::Result<JumpOutcome>) -> ActionStatus {
        app.handle_key(press(KeyCode::Enter));
        app.take_jump_request();
        app.finish_jump(result);
        app.action_status(Instant::now())
            .cloned()
            .expect("jump status is shown")
    }

    #[test]
    fn a_focused_jump_reports_success() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

        assert_eq!(status.kind, ActionStatusKind::Succeeded);
        assert_eq!(status.message, "jumped to s1");
    }

    #[test]
    fn an_app_only_jump_says_the_window_was_not_selected() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(&mut app, Ok(JumpOutcome::AppActivated));

        assert_eq!(status.kind, ActionStatusKind::Succeeded);
        assert_eq!(
            status.message,
            "jumped to s1's app; its window was not selected"
        );
    }

    #[test]
    fn a_jump_with_a_hint_shows_the_hint() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(
            &mut app,
            Ok(JumpOutcome::FocusedWithHint("enable remote control")),
        );

        assert_eq!(status.kind, ActionStatusKind::SucceededWithHint);
        assert_eq!(status.message, "jumped to s1; enable remote control");
    }

    #[test]
    fn a_failed_jump_reports_the_error_without_touching_refresh_errors() {
        let mut app = app_with_sessions(1);

        let status = finished_jump_status(&mut app, Err(anyhow::anyhow!("no such pane")));

        assert_eq!(status.kind, ActionStatusKind::Failed);
        assert_eq!(status.message, "jump to s1 failed: no such pane");
        assert_eq!(app.refresh_error(), None);
    }

    #[test]
    fn the_jump_status_expires() {
        let mut app = app_with_sessions(1);
        finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

        let later = Instant::now() + ACTION_STATUS_LIFETIME;

        assert_eq!(app.action_status(later), None);
    }

    #[test]
    fn exit_on_jump_quits_after_a_successful_jump() {
        let mut app = app_with_sessions(1).exit_on_jump();

        finished_jump_status(&mut app, Ok(JumpOutcome::AppActivated));

        assert!(app.should_quit());
    }

    #[test]
    fn exit_on_jump_stays_open_after_a_failed_jump() {
        let mut app = app_with_sessions(1).exit_on_jump();

        finished_jump_status(&mut app, Err(anyhow::anyhow!("no window")));

        assert!(!app.should_quit());
    }

    fn subagent(agent_id: &str, is_running: bool) -> Subagent {
        Subagent {
            agent_id: agent_id.into(),
            agent_type: "Explore".into(),
            description: Some(format!("task of {agent_id}")),
            is_running,
            ..Subagent::default()
        }
    }

    fn spawned_by(parent: &str, child: Subagent) -> Subagent {
        Subagent {
            parent_agent_id: Some(parent.into()),
            ..child
        }
    }

    fn with_subagents(session_id: &str, subagents: Vec<Subagent>) -> Session {
        Session {
            subagents,
            ..session(session_id)
        }
    }

    fn in_project(directory: &str, base: Session) -> Session {
        Session {
            cwd: format!("/nonexistent/{directory}").into(),
            ..base
        }
    }

    fn app_in_view(view: ViewMode, sessions: Vec<Session>) -> App {
        let mut app = App::new(vec![Box::new(FixedProvider(sessions))]).with_view(view);
        app.refresh();
        app
    }

    /// `group:label`, `session:id`, `agent:id` or `earlier:N`, one per row.
    fn row_labels(app: &App) -> Vec<String> {
        app.rows()
            .iter()
            .map(|row| match row {
                TableRow::Group(group_row) => format!("group:{}", group_row.group.label),
                TableRow::Session(session_row) => {
                    format!(
                        "session:{}",
                        app.sessions()[session_row.session_index].session_id
                    )
                }
                TableRow::Subagent(subagent_row) => format!(
                    "agent:{}",
                    app.sessions()[subagent_row.session_index].subagents
                        [subagent_row.subagent_index]
                        .agent_id
                ),
                TableRow::EarlierSubagents(earlier_row) => {
                    format!("earlier:{}", earlier_row.hidden_count)
                }
            })
            .collect()
    }

    fn selected_label(app: &App) -> String {
        row_labels(app)[app.selected_index().expect("a selected row")].clone()
    }

    fn select_label(app: &mut App, label: &str) {
        let position = row_labels(app)
            .iter()
            .position(|row_label| row_label == label)
            .unwrap_or_else(|| panic!("no row {label} in {:?}", row_labels(app)));
        app.selected_position = position;
    }

    #[test]
    fn v_cycles_through_the_four_views_starting_from_tree() {
        let mut app = app_with_sessions(1);
        let mut visited = vec![app.view()];

        for _ in 0..4 {
            app.handle_key(press(KeyCode::Char('v')));
            visited.push(app.view());
        }

        assert_eq!(
            visited,
            [
                ViewMode::Tree,
                ViewMode::Project,
                ViewMode::Host,
                ViewMode::Flat,
                ViewMode::Tree,
            ]
        );
    }

    #[test]
    fn switching_views_keeps_the_selected_session() {
        let mut app = app_with(vec![
            in_project("alpha", session("a")),
            in_project("beta", session("b")),
        ]);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('v')));

        assert_eq!(app.view(), ViewMode::Project);
        assert_eq!(selected_label(&app), "session:b");
    }

    #[test]
    fn a_session_with_a_running_subagent_starts_unfolded_and_others_folded() {
        let app = app_with(vec![
            with_subagents("busy", vec![subagent("live", true)]),
            with_subagents("done", vec![subagent("old", false)]),
        ]);

        assert_eq!(
            row_labels(&app),
            ["session:busy", "agent:live", "session:done"]
        );
    }

    #[test]
    fn flat_view_never_shows_subagents() {
        let app = app_in_view(
            ViewMode::Flat,
            vec![with_subagents("busy", vec![subagent("live", true)])],
        );

        assert_eq!(row_labels(&app), ["session:busy"]);
    }

    #[test]
    fn space_folds_and_unfolds_the_selected_session() {
        let mut app = app_with(vec![with_subagents("busy", vec![subagent("live", true)])]);

        app.handle_key(press(KeyCode::Char(' ')));
        let folded = row_labels(&app);
        app.handle_key(press(KeyCode::Char(' ')));

        assert_eq!(folded, ["session:busy"]);
        assert_eq!(row_labels(&app), ["session:busy", "agent:live"]);
    }

    #[test]
    fn right_and_l_unfold_while_left_and_h_fold() {
        let mut app = app_with(vec![with_subagents("done", vec![subagent("old", false)])]);
        let mut row_counts = Vec::new();

        for code in [
            KeyCode::Right,
            KeyCode::Left,
            KeyCode::Char('l'),
            KeyCode::Char('h'),
        ] {
            app.handle_key(press(code));
            row_counts.push(app.rows().len());
        }

        assert_eq!(row_counts, [2, 1, 2, 1]);
    }

    #[test]
    fn minus_folds_every_session_and_plus_unfolds_them_all() {
        let mut app = app_with(vec![
            with_subagents("a", vec![subagent("a-live", true)]),
            with_subagents("b", vec![subagent("b-old", false)]),
        ]);

        app.handle_key(press(KeyCode::Char('-')));
        let folded = row_labels(&app);
        app.handle_key(press(KeyCode::Char('+')));

        assert_eq!(folded, ["session:a", "session:b"]);
        assert_eq!(
            row_labels(&app),
            ["session:a", "agent:a-live", "session:b", "agent:b-old"]
        );
    }

    #[test]
    fn plus_and_minus_fold_every_group_in_the_project_view() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", session("a")),
                in_project("beta", session("b")),
            ],
        );

        app.handle_key(press(KeyCode::Char('-')));
        let folded = row_labels(&app);
        app.handle_key(press(KeyCode::Char('+')));

        assert_eq!(folded, ["group:alpha", "group:beta"]);
        assert_eq!(row_labels(&app).len(), 4);
    }

    #[test]
    fn fold_state_survives_a_refresh() {
        let mut app = app_with_refreshes(vec![
            vec![with_subagents("busy", vec![subagent("live", true)])],
            vec![with_subagents(
                "busy",
                vec![subagent("live", true), subagent("new", true)],
            )],
        ]);
        app.handle_key(press(KeyCode::Char(' ')));

        app.refresh();

        assert_eq!(row_labels(&app), ["session:busy"]);
    }

    #[test]
    fn group_fold_state_survives_a_refresh() {
        let mut app = App::new(vec![Box::new(ScriptedProvider(
            vec![
                vec![in_project("alpha", session("a"))],
                vec![
                    in_project("alpha", session("a")),
                    in_project("alpha", session("b")),
                ],
            ]
            .into(),
        ))])
        .with_view(ViewMode::Project);
        app.refresh();
        app.handle_key(press(KeyCode::Char(' ')));

        app.refresh();

        assert_eq!(row_labels(&app), ["group:alpha"]);
    }

    #[test]
    fn left_on_a_subagent_selects_the_subagent_or_session_that_spawned_it() {
        let mut app = app_with(vec![with_subagents(
            "busy",
            vec![
                subagent("planner", false),
                spawned_by("planner", subagent("worker", true)),
            ],
        )]);
        select_label(&mut app, "agent:worker");

        app.handle_key(press(KeyCode::Left));
        let after_first = selected_label(&app);
        app.handle_key(press(KeyCode::Char('h')));

        assert_eq!(after_first, "agent:planner");
        assert_eq!(selected_label(&app), "session:busy");
        assert_eq!(app.rows().len(), 3, "moving to a parent folds nothing");
    }

    #[test]
    fn left_on_a_session_in_a_group_selects_the_group_header() {
        let mut app = app_in_view(ViewMode::Project, vec![in_project("alpha", session("a"))]);
        select_label(&mut app, "session:a");

        app.handle_key(press(KeyCode::Left));

        assert_eq!(selected_label(&app), "group:alpha");
    }

    #[test]
    fn space_on_a_subagent_folds_its_session_and_selects_it() {
        let mut app = app_with(vec![with_subagents("busy", vec![subagent("live", true)])]);
        select_label(&mut app, "agent:live");

        app.handle_key(press(KeyCode::Char(' ')));

        assert_eq!(row_labels(&app), ["session:busy"]);
        assert_eq!(selected_label(&app), "session:busy");
    }

    fn finished_one_per_minute(count: u64) -> Vec<Subagent> {
        (0..count)
            .map(|index| Subagent {
                last_activity_at: Some(EpochMillis(index * 60_000)),
                ..subagent(&format!("done{index}"), false)
            })
            .collect()
    }

    #[test]
    fn an_unfolded_session_shows_three_recent_finished_subagents_behind_an_earlier_row() {
        let mut subagents = finished_one_per_minute(5);
        subagents.push(subagent("live", true));
        let app = app_with(vec![with_subagents("busy", subagents)]);

        assert_eq!(
            row_labels(&app),
            [
                "session:busy",
                "agent:live",
                "agent:done4",
                "agent:done3",
                "agent:done2",
                "earlier:2",
            ]
        );
    }

    #[test]
    fn activating_the_earlier_row_shows_every_subagent() {
        for key in [KeyCode::Char(' '), KeyCode::Enter, KeyCode::Right] {
            let mut subagents = finished_one_per_minute(5);
            subagents.push(subagent("live", true));
            let mut app = app_with(vec![with_subagents("busy", subagents)]);
            select_label(&mut app, "earlier:2");

            app.handle_key(press(key));

            assert_eq!(app.rows().len(), 7, "{key:?}");
            assert!(
                !row_labels(&app)
                    .iter()
                    .any(|label| label.starts_with("earlier"))
            );
            assert_eq!(selected_label(&app), "session:busy", "{key:?}");
            assert_eq!(app.take_jump_request(), None);
        }
    }

    #[test]
    fn groups_are_ordered_by_their_most_urgent_member() {
        let app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", session("alpha-busy")),
                in_project("beta", waiting("beta-waiting")),
                in_project(
                    "alpha",
                    Session {
                        attention: Attention::Idle,
                        ..session("alpha-idle")
                    },
                ),
            ],
        );

        assert_eq!(
            row_labels(&app),
            [
                "group:beta",
                "session:beta-waiting",
                "group:alpha",
                "session:alpha-busy",
                "session:alpha-idle",
            ]
        );
    }

    #[test]
    fn equally_urgent_groups_follow_the_active_sort() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("cheap", costing("cheap-session", Some(0.5))),
                in_project("pricey", costing("pricey-session", Some(8.0))),
            ],
        );

        sort_by_cost(&mut app);

        assert_eq!(
            row_labels(&app),
            [
                "group:pricey",
                "session:pricey-session",
                "group:cheap",
                "session:cheap-session",
            ]
        );
    }

    #[test]
    fn search_keeps_the_group_header_and_selects_the_matching_session() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", session("abtop")),
                in_project("beta", session("flock")),
            ],
        );
        app.handle_key(press(KeyCode::Char('-')));
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "flock");

        assert_eq!(row_labels(&app), ["group:beta", "session:flock"]);
        assert_eq!(selected_label(&app), "session:flock");
    }

    #[test]
    fn search_matches_subagents_on_type_and_description() {
        let mut app = app_with(vec![
            with_subagents(
                "busy",
                vec![
                    subagent("reader", false),
                    Subagent {
                        agent_type: "code-reviewer".into(),
                        ..subagent("reviewer", false)
                    },
                ],
            ),
            session("other"),
        ]);
        app.handle_key(press(KeyCode::Char('/')));

        type_text(&mut app, "reviewer");

        assert_eq!(row_labels(&app), ["session:busy", "agent:reviewer"]);
    }

    #[test]
    fn enter_on_a_subagent_jumps_to_its_session() {
        let mut app = app_with(vec![Session {
            location: Location::Tmux { pane: "%7".into() },
            cwd: "/work/busy".into(),
            ..with_subagents("busy", vec![subagent("live", true)])
        }]);
        select_label(&mut app, "agent:live");

        app.handle_key(press(KeyCode::Enter));

        assert_eq!(
            app.take_jump_request(),
            Some(JumpRequest {
                location: Location::Tmux { pane: "%7".into() },
                cwd: "/work/busy".into(),
            })
        );
    }

    #[test]
    fn enter_on_a_group_of_one_jumps_to_its_session() {
        let mut app = app_in_view(ViewMode::Project, vec![in_project("alpha", session("a"))]);

        app.handle_key(press(KeyCode::Enter));

        assert!(app.take_jump_request().is_some());
    }

    #[test]
    fn enter_on_a_group_of_several_folds_it_instead_of_jumping() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", session("a")),
                in_project("alpha", session("b")),
            ],
        );

        app.handle_key(press(KeyCode::Enter));

        assert_eq!(app.take_jump_request(), None);
        assert_eq!(row_labels(&app), ["group:alpha"]);
    }

    #[test]
    fn a_selected_subagent_is_exposed_for_the_detail_pane() {
        let mut app = app_with(vec![with_subagents("busy", vec![subagent("live", true)])]);
        select_label(&mut app, "agent:live");

        assert_eq!(
            app.selected_subagent()
                .map(|selected| selected.agent_id.as_str()),
            Some("live")
        );
        assert_eq!(selected_session_id(&app), Some("busy"));
    }

    #[test]
    fn n_lands_on_a_folded_group_hiding_a_waiting_session() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", session("busy")),
                in_project("beta", waiting("w")),
            ],
        );
        app.handle_key(press(KeyCode::Char('-')));
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('n')));

        assert_eq!(selected_label(&app), "group:beta");
    }

    const START_TIME: &str = "Mon Dec  7 14:26:39 2026";

    fn killable(session_id: &str, pid: u32) -> Session {
        Session {
            pid,
            process_start_time: Some(START_TIME.into()),
            ..session(session_id)
        }
    }

    fn kill_request(session_name: &str, pid: u32) -> KillRequest {
        KillRequest {
            session_name: session_name.into(),
            pid,
            process_start_time: START_TIME.into(),
            subagent_type: None,
        }
    }

    fn status_message(app: &App) -> Option<String> {
        app.action_status(Instant::now())
            .map(|status| status.message.clone())
    }

    #[test]
    fn x_asks_to_confirm_killing_the_selected_session() {
        let mut app = app_with(vec![killable("a", 11), killable("b", 22)]);
        app.handle_key(press(KeyCode::Char('j')));

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), Some(&kill_request("b", 22)));
        assert_eq!(app.take_kill_request(), None);
    }

    #[test]
    fn y_confirms_the_kill() {
        let mut app = app_with(vec![killable("a", 11)]);
        app.handle_key(press(KeyCode::Char('x')));

        app.handle_key(press(KeyCode::Char('y')));

        assert_eq!(app.take_kill_request(), Some(kill_request("a", 11)));
        assert_eq!(app.kill_confirmation(), None);
    }

    #[test]
    fn any_other_key_cancels_the_kill_without_acting_on_it() {
        let mut app = app_with(vec![killable("a", 11), killable("b", 22)]);
        app.handle_key(press(KeyCode::Char('x')));

        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Char('y')));

        assert_eq!(app.kill_confirmation(), None);
        assert_eq!(app.take_kill_request(), None);
        assert_eq!(selected_session_id(&app), Some("a"));
    }

    #[test]
    fn q_while_confirming_cancels_instead_of_quitting() {
        let mut app = app_with(vec![killable("a", 11)]);
        app.handle_key(press(KeyCode::Char('x')));

        app.handle_key(press(KeyCode::Char('q')));

        assert!(!app.should_quit());
        assert_eq!(app.kill_confirmation(), None);
    }

    #[test]
    fn x_on_a_subagent_kills_its_session() {
        let mut app = app_with(vec![Session {
            subagents: vec![subagent("live", true)],
            ..killable("busy", 33)
        }]);
        select_label(&mut app, "agent:live");

        app.handle_key(press(KeyCode::Char('x')));

        let expected = KillRequest {
            subagent_type: Some("Explore".into()),
            ..kill_request("busy", 33)
        };
        assert_eq!(app.kill_confirmation(), Some(&expected));
    }

    #[test]
    fn x_on_a_group_of_one_kills_its_session() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![in_project("alpha", killable("a", 11))],
        );

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), Some(&kill_request("a", 11)));
    }

    #[test]
    fn x_on_a_group_of_several_asks_for_a_single_session() {
        let mut app = app_in_view(
            ViewMode::Project,
            vec![
                in_project("alpha", killable("a", 11)),
                in_project("alpha", killable("b", 22)),
            ],
        );

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("select a single session to kill")
        );
    }

    #[test]
    fn x_on_an_ended_session_explains_there_is_nothing_to_kill() {
        let mut app = app_with(vec![Session {
            attention: Attention::Ended,
            ..killable("a", 11)
        }]);

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("a has ended, so there is nothing to kill")
        );
    }

    #[test]
    fn x_on_an_earlier_subagents_row_asks_for_a_single_session() {
        let mut app = app_with(vec![Session {
            subagents: finished_one_per_minute(5),
            ..killable("busy", 33)
        }]);
        app.handle_key(press(KeyCode::Char('+')));
        select_label(&mut app, "earlier:2");

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("select a single session to kill")
        );
    }

    #[test]
    fn a_session_without_a_known_start_time_is_not_offered_for_killing() {
        let mut app = app_with(vec![session("a")]);

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("cannot kill a: its process start time is unknown")
        );
    }

    #[test]
    fn x_in_the_detail_view_kills_its_session_and_keeps_the_view_open() {
        let mut app = app_with(vec![killable("a", 11), killable("b", 22)]);
        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Tab));

        app.handle_key(press(KeyCode::Char('x')));
        app.handle_key(press(KeyCode::Char('y')));

        assert_eq!(app.take_kill_request(), Some(kill_request("b", 22)));
        assert!(app.detail_view().is_some());
    }

    #[test]
    fn x_is_typed_into_the_query_while_searching() {
        let mut app = app_with(vec![killable("a", 11)]);
        app.handle_key(press(KeyCode::Char('/')));

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.search_query().map(QueryInput::text), Some("x"));
        assert_eq!(app.kill_confirmation(), None);
    }

    #[test]
    fn a_finished_kill_reports_the_signal_sent() {
        let mut app = app_with(vec![killable("a", 11)]);

        app.finish_kill(&kill_request("a", 11), Ok(()));

        let status = app.action_status(Instant::now()).expect("kill status");
        assert_eq!(status.kind, ActionStatusKind::Succeeded);
        assert_eq!(status.message, "sent SIGTERM to a (pid 11)");
    }

    fn confirm_kill_of_selected(app: &mut App) {
        app.handle_key(press(KeyCode::Char('x')));
        app.handle_key(press(KeyCode::Char('y')));
    }

    #[test]
    fn a_confirmed_kill_shows_a_running_status_until_it_finishes() {
        let mut app = app_with(vec![killable("a", 11)]);

        confirm_kill_of_selected(&mut app);

        let status = app.action_status(Instant::now()).expect("running status");
        assert_eq!(status.kind, ActionStatusKind::Running);
        assert_eq!(status.message, "killing a…");
    }

    #[test]
    fn a_kill_is_not_asked_again_while_one_is_running() {
        let mut app = app_with(vec![killable("a", 11)]);
        confirm_kill_of_selected(&mut app);
        app.take_kill_request();

        app.handle_key(press(KeyCode::Char('x')));

        assert_eq!(app.kill_confirmation(), None);
        assert_eq!(app.take_kill_request(), None);
    }

    #[test]
    fn a_kill_can_be_asked_again_once_the_previous_one_finished() {
        let mut app = app_with(vec![killable("a", 11)]);
        confirm_kill_of_selected(&mut app);
        let request = app.take_kill_request().expect("a kill is requested");
        app.finish_kill(&request, Ok(()));

        confirm_kill_of_selected(&mut app);

        assert_eq!(app.take_kill_request(), Some(kill_request("a", 11)));
    }

    #[test]
    fn a_failed_kill_reports_why() {
        let mut app = app_with(vec![killable("a", 11)]);

        app.finish_kill(
            &kill_request("a", 11),
            Err(anyhow::anyhow!("process 11 has exited")),
        );

        let status = app.action_status(Instant::now()).expect("kill status");
        assert_eq!(status.kind, ActionStatusKind::Failed);
        assert_eq!(status.message, "kill a failed: process 11 has exited");
    }

    #[test]
    fn number_keys_toggle_their_panel() {
        let mut app = app_with_sessions(1);

        for (digit, panel) in [
            ('1', Panel::Usage),
            ('2', Panel::Context),
            ('3', Panel::Detail),
        ] {
            app.handle_key(press(KeyCode::Char(digit)));
            assert!(!app.panel_visibility().is_visible(panel));

            app.handle_key(press(KeyCode::Char(digit)));
            assert!(app.panel_visibility().is_visible(panel));
        }
    }

    #[test]
    fn unbound_digits_leave_the_panels_alone() {
        let mut app = app_with_sessions(1);

        app.handle_key(press(KeyCode::Char('4')));
        app.handle_key(press(KeyCode::Char('0')));

        assert_eq!(app.panel_visibility(), PanelVisibility::default());
    }

    #[test]
    fn digits_typed_into_a_search_are_text_not_panel_toggles() {
        let mut app = app_with_sessions(1);

        app.handle_key(press(KeyCode::Char('/')));
        type_text(&mut app, "123");

        assert_eq!(app.search_query().map(QueryInput::text), Some("123"));
        assert_eq!(app.panel_visibility(), PanelVisibility::default());
    }

    #[test]
    fn digits_do_nothing_in_the_full_detail_view_or_the_help_popup() {
        let mut app = app_with_sessions(1);
        app.handle_key(press(KeyCode::Tab));
        app.handle_key(press(KeyCode::Char('1')));
        app.handle_key(press(KeyCode::Char('?')));
        app.handle_key(press(KeyCode::Char('2')));

        assert_eq!(app.panel_visibility(), PanelVisibility::default());
    }

    #[test]
    fn digits_do_nothing_while_a_kill_awaits_confirmation() {
        let mut app = app_with_sessions(1);
        app.kill_confirmation = Some(KillRequest {
            session_name: "s1".into(),
            pid: 1,
            process_start_time: "t".into(),
            subagent_type: None,
        });

        app.handle_key(press(KeyCode::Char('3')));

        assert_eq!(app.panel_visibility(), PanelVisibility::default());
    }

    #[test]
    fn panels_start_hidden_as_configured() {
        let app = app_with_sessions(1)
            .with_panel_visibility(PanelVisibility::with_hidden(&[Panel::Usage]));

        assert!(!app.panel_visibility().is_visible(Panel::Usage));
        assert!(app.panel_visibility().is_visible(Panel::Detail));
    }

    fn with_open_command(app: App, template: &str) -> App {
        app.with_open_command(Some(OpenCommandTemplate::parse(template).expect("valid")))
    }

    fn live_at(session_id: &str, cwd: &str) -> Session {
        Session {
            cwd: PathBuf::from(cwd),
            ..session(session_id)
        }
    }

    #[test]
    fn o_requests_launching_the_open_command_on_the_selected_directory() {
        let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");

        app.handle_key(press(KeyCode::Char('o')));

        let request = app.take_action_request().expect("an action is requested");
        assert_eq!(
            request.task,
            ActionTask::Launch(CommandLine::new("goland", ["/work/a"]))
        );
    }

    #[test]
    fn o_without_an_open_command_points_at_the_config_key() {
        let mut app = app_with(vec![live_at("a", "/work/a")]);

        app.handle_key(press(KeyCode::Char('o')));

        assert_eq!(app.take_action_request(), None);
        let message = status_message(&app).expect("a message is shown");
        assert!(message.contains("[actions] open_command"), "{message}");
    }

    #[test]
    fn o_on_an_ended_session_does_nothing_but_say_so() {
        let ended = Session {
            attention: Attention::Ended,
            ..live_at("a", "/work/a")
        };
        let mut app = with_open_command(app_with(vec![ended]), "goland {dir}");

        app.handle_key(press(KeyCode::Char('o')));

        assert_eq!(app.take_action_request(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("select a live session first")
        );
    }

    #[test]
    fn capital_o_requests_opening_the_pull_request_in_the_browser() {
        let mut app = app_with(vec![Session {
            pr_url: Some("https://github.com/acme/app/pull/7".into()),
            ..session("a")
        }]);

        app.handle_key(press(KeyCode::Char('O')));

        let request = app.take_action_request().expect("an action is requested");
        let ActionTask::Launch(command) = request.task else {
            panic!("expected a launch");
        };
        assert_eq!(command.args, ["https://github.com/acme/app/pull/7"]);
    }

    #[test]
    fn capital_o_without_a_pull_request_says_so() {
        let mut app = app_with(vec![session("a")]);

        app.handle_key(press(KeyCode::Char('O')));

        assert_eq!(app.take_action_request(), None);
        assert_eq!(
            status_message(&app).as_deref(),
            Some("a has no pull request")
        );
    }

    #[test]
    fn y_opens_the_copy_menu_and_a_target_key_requests_the_copy() {
        let mut app = app_with(vec![live_at("a", "/work/a")]);

        app.handle_key(press(KeyCode::Char('y')));
        assert!(app.is_copy_menu_open());
        app.handle_key(press(KeyCode::Char('c')));

        assert!(!app.is_copy_menu_open());
        let request = app.take_action_request().expect("an action is requested");
        assert_eq!(request.task, ActionTask::Copy("cd /work/a".into()));
    }

    #[test]
    fn a_copy_target_without_data_keeps_the_menu_open_and_requests_nothing() {
        let mut app = app_with(vec![session("a")]);
        app.handle_key(press(KeyCode::Char('y')));

        app.handle_key(press(KeyCode::Char('b')));

        assert!(app.is_copy_menu_open());
        assert_eq!(app.take_action_request(), None);
        assert!(!app.can_copy(CopyTarget::Branch));
    }

    #[test]
    fn esc_closes_the_copy_menu_without_quitting() {
        let mut app = app_with(vec![session("a")]);
        app.handle_key(press(KeyCode::Char('y')));

        app.handle_key(press(KeyCode::Esc));
        app.handle_key(press(KeyCode::Char('q')));

        assert!(!app.is_copy_menu_open());
        assert!(app.should_quit());
    }

    #[test]
    fn the_detail_view_opens_and_copies_too() {
        let mut app = app_with(vec![live_at("a", "/work/a")]);
        app.handle_key(press(KeyCode::Tab));

        app.handle_key(press(KeyCode::Char('y')));
        app.handle_key(press(KeyCode::Char('p')));

        let request = app.take_action_request().expect("an action is requested");
        assert_eq!(request.task, ActionTask::Copy("/work/a".into()));
    }

    #[test]
    fn a_requested_action_shows_a_running_status_until_it_finishes() {
        let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");

        app.handle_key(press(KeyCode::Char('o')));

        let status = app.action_status(Instant::now()).expect("running status");
        assert_eq!(status.kind, ActionStatusKind::Running);
        assert_eq!(status.message, "opening…");
    }

    #[test]
    fn an_action_is_not_requested_again_while_one_is_running() {
        let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");
        app.handle_key(press(KeyCode::Char('o')));
        app.take_action_request();

        app.handle_key(press(KeyCode::Char('o')));

        assert_eq!(app.take_action_request(), None);
    }

    #[test]
    fn an_action_can_be_requested_again_once_the_previous_one_finished() {
        let mut app = with_open_command(app_with(vec![live_at("a", "/work/a")]), "goland {dir}");
        app.handle_key(press(KeyCode::Char('o')));
        let request = app.take_action_request().expect("an action is requested");
        app.finish_action(&request, Ok(()));

        app.handle_key(press(KeyCode::Char('o')));

        assert!(app.take_action_request().is_some());
    }

    #[test]
    fn finishing_a_copy_shows_the_success_message() {
        let mut app = app_with(vec![session("a")]);
        let request = ActionRequest {
            task: ActionTask::Copy("text".into()),
            success_message: "copied".into(),
        };

        app.finish_action(&request, Ok(()));

        assert_eq!(status_message(&app).as_deref(), Some("copied"));
    }

    #[test]
    fn a_key_press_clears_a_succeeded_status() {
        let mut app = app_with_sessions(1);
        finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

        app.handle_key(press(KeyCode::Char('j')));

        assert_eq!(app.action_status(Instant::now()), None);
    }

    #[test]
    fn a_key_press_clears_a_failed_status() {
        let mut app = app_with_sessions(1);
        finished_jump_status(&mut app, Err(anyhow::anyhow!("no such pane")));

        app.handle_key(press(KeyCode::Char('j')));

        assert_eq!(app.action_status(Instant::now()), None);
    }

    #[test]
    fn a_running_status_survives_a_key_press() {
        let mut app = app_with_sessions(2);
        app.handle_key(press(KeyCode::Enter));

        app.handle_key(press(KeyCode::Char('j')));

        let status = app.action_status(Instant::now()).expect("running status");
        assert_eq!(status.kind, ActionStatusKind::Running);
    }

    #[test]
    fn the_key_that_produces_a_status_keeps_it() {
        let mut app = app_with_sessions(1);
        finished_jump_status(&mut app, Ok(JumpOutcome::Focused));

        app.handle_key(press(KeyCode::Char('o')));

        let message = status_message(&app).expect("a refusal");
        assert!(message.contains("open_command"), "{message}");
    }

    #[test]
    fn a_key_release_leaves_the_status_alone() {
        let mut app = app_with_sessions(1);
        finished_jump_status(&mut app, Ok(JumpOutcome::Focused));
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('j'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );

        app.handle_key(release);

        assert!(app.action_status(Instant::now()).is_some());
    }

    #[test]
    fn each_copy_target_names_what_was_copied() {
        let mut app = app_with(vec![Session {
            git_branch: Some("main".into()),
            pr_url: Some("https://github.com/acme/app/pull/1".into()),
            ..session("a")
        }]);
        let mut messages = Vec::new();

        for target in CopyTarget::ALL {
            app.handle_key(press(KeyCode::Char('y')));
            app.handle_key(press(KeyCode::Char(target.key())));
            let request = app.take_action_request().expect("a copy is requested");
            app.finish_action(&request, Ok(()));
            messages.push(request.success_message);
        }

        assert_eq!(
            messages,
            [
                "copied path",
                "copied branch",
                "copied PR URL",
                "copied cd command"
            ]
        );
    }

    #[test]
    fn dismissing_a_session_that_is_not_unread_says_so() {
        let directory = tempfile::tempdir().expect("temp dir");
        seed_existing_file(&directory);
        let working = Session {
            attention: Attention::Working,
            ..finished("a", 100)
        };
        let mut app = tracking_app(&directory, vec![vec![working]]);

        app.handle_key(press(KeyCode::Char('d')));

        assert_eq!(status_message(&app).as_deref(), Some("a is not unread"));
    }

    #[test]
    fn dismissing_without_unread_tracking_names_the_option() {
        let mut app = app_with(vec![finished("a", 100)]);

        app.handle_key(press(KeyCode::Char('d')));

        assert_eq!(
            status_message(&app).as_deref(),
            Some("unread tracking is off (track_unread)")
        );
    }

    #[test]
    fn a_failed_copy_is_reported_with_its_reason() {
        let mut app = app_with(vec![session("a")]);
        let request = ActionRequest {
            task: ActionTask::Copy("text".into()),
            success_message: "copied".into(),
        };

        app.finish_action(&request, Err(anyhow::anyhow!("no clipboard tool found")));

        assert_eq!(
            status_message(&app).as_deref(),
            Some("couldn't copy: no clipboard tool found")
        );
    }

    fn app_showing_every_footer_message() -> App {
        let mut app = app_with(vec![Session {
            pid: 4242,
            process_start_time: Some("Mon Dec  7 14:26:39 2026".into()),
            ..session("a")
        }]);
        app.report_watch_error(&anyhow::anyhow!("watch broke"));
        app.refresh_error = Some("refresh broke".into());
        app.handle_key(press(KeyCode::Char('x')));
        app.show_action_status(ActionStatusKind::Failed, "jump broke".into());
        app
    }

    #[test]
    fn a_kill_confirmation_beats_every_other_footer_message() {
        let app = app_showing_every_footer_message();

        assert!(matches!(
            app.footer_message(Instant::now()),
            Some(FooterMessage::KillConfirmation(_))
        ));
    }

    #[test]
    fn an_action_status_beats_a_refresh_error() {
        let mut app = app_showing_every_footer_message();
        app.kill_confirmation = None;

        assert!(matches!(
            app.footer_message(Instant::now()),
            Some(FooterMessage::ActionStatus(_))
        ));
    }

    #[test]
    fn a_refresh_error_beats_the_watch_warning_and_is_an_error() {
        let mut app = app_showing_every_footer_message();
        app.kill_confirmation = None;
        app.action_status = None;

        assert!(matches!(
            app.footer_message(Instant::now()),
            Some(FooterMessage::Error {
                text: "refresh broke",
                severity: ErrorSeverity::Error,
            })
        ));
    }

    #[test]
    fn the_watch_warning_shows_alone_with_warning_severity() {
        let mut app = app_showing_every_footer_message();
        app.kill_confirmation = None;
        app.action_status = None;
        app.refresh_error = None;

        assert!(matches!(
            app.footer_message(Instant::now()),
            Some(FooterMessage::Error {
                text: "file watcher: watch broke",
                severity: ErrorSeverity::Warning,
            })
        ));
    }
}
