use crossterm::event::KeyCode;

use super::Availability::{
    self, Always, ChatHistoryCollapsed, ChatHistoryExpanded, HistoryFiltered, HistoryUnfiltered,
    NeedsPromptAnswers, SelectedRowCan, SessionNeedsYou, ViewFollowing, ViewNotFollowing,
};
use super::HelpGroup::{self, Navigate, Other, Sessions, View};
use super::RowCapability::{
    Dismiss, ExpandEarlierSubagents, Fold, Jump, Kill, KillViaSubagent, OpenDetail,
    OpenPullRequest, Pin, Rename, UseLiveSession,
};
mod settings;

use super::{Action, Binding, Key, Movement, SettingsAction};
use crate::app::plan_approval::PlanOption;
pub(super) use settings::{
    SETTINGS_CHECKLIST, SETTINGS_CONFIRMATION, SETTINGS_ROWS, SETTINGS_TEXT,
};

pub(super) const fn key(code: KeyCode) -> Key {
    Key {
        code,
        needs_control: false,
    }
}

pub(super) const fn typed(character: char) -> Key {
    key(KeyCode::Char(character))
}

const fn ctrl(letter: char) -> Key {
    Key {
        code: KeyCode::Char(letter),
        needs_control: true,
    }
}

pub(super) const fn bind(display: &'static str, keys: &'static [Key], action: Action) -> Binding {
    Binding {
        keys,
        display,
        action,
        help: None,
        footer: None,
        group: Other,
        availability: Always,
    }
}

impl Binding {
    const fn footer(self, hint: &'static str) -> Self {
        Self {
            footer: Some(hint),
            ..self
        }
    }

    const fn when(self, availability: Availability) -> Self {
        Self {
            availability,
            ..self
        }
    }

    const fn described(self, group: HelpGroup, help: &'static str) -> Self {
        Self {
            group,
            help: Some(help),
            ..self
        }
    }
}

pub(super) const ENTER: Key = key(KeyCode::Enter);
pub(super) const ESC: Key = key(KeyCode::Esc);
const TAB: Key = key(KeyCode::Tab);
pub(super) const DOWN: Key = key(KeyCode::Down);
pub(super) const UP: Key = key(KeyCode::Up);
const PAGE_DOWN: Key = key(KeyCode::PageDown);
const PAGE_UP: Key = key(KeyCode::PageUp);
const HOME: Key = key(KeyCode::Home);
const END: Key = key(KeyCode::End);

const SHOW_HELP: Binding = bind("?", &[typed('?')], Action::ShowHelp)
    .described(Other, "show every key")
    .footer("? help");
const OPEN_DIRECTORY: Binding = bind("o", &[typed('o')], Action::OpenDirectory)
    .described(Sessions, "open its directory with [actions] open_command")
    .footer("o open")
    .when(SelectedRowCan(UseLiveSession));
const COPY: Binding = bind("y", &[typed('y')], Action::OpenCopyMenu)
    .described(Sessions, "copy its path, branch, PR URL or cd command")
    .footer("y copy")
    .when(SelectedRowCan(UseLiveSession));
const OPEN_PULL_REQUEST: Binding = bind("O", &[typed('O')], Action::OpenPullRequest)
    .described(Sessions, "open its pull request in the browser")
    .footer("O PR")
    .when(SelectedRowCan(OpenPullRequest));
const KILL: Binding = bind("x", &[typed('x')], Action::AskToKill)
    .described(Sessions, "kill the session, after confirmation")
    .footer("x kill")
    .when(SelectedRowCan(Kill));
const KILL_FROM_SUBAGENT_ROW: Binding = bind("x", &[typed('x')], Action::AskToKill)
    .footer("x kill session")
    .when(SelectedRowCan(KillViaSubagent));
const ALLOW_PROMPT: Binding = bind("a", &[typed('a')], Action::AllowPrompt)
    .described(
        Sessions,
        "allow a permission prompt once; on a plan, choose how to approve it",
    )
    .when(NeedsPromptAnswers);
const DENY_PROMPT: Binding = bind("D", &[typed('D')], Action::DenyPrompt)
    .described(Sessions, "deny a permission prompt; on a plan, cancel it")
    .when(NeedsPromptAnswers);

pub(super) const BROWSE: &[Binding] = &[
    bind("enter", &[ENTER], Action::Activate)
        .described(
            Sessions,
            "jump to the selected agent; on a group or earlier-subagents row, unfold it",
        )
        .footer("enter jump")
        .when(SelectedRowCan(Jump)),
    bind("enter", &[ENTER], Action::Activate)
        .footer("enter show all")
        .when(SelectedRowCan(ExpandEarlierSubagents)),
    bind("space", &[typed(' ')], Action::ToggleFold)
        .described(View, "fold or unfold a group or subagent tree")
        .footer("space fold")
        .when(SelectedRowCan(Fold)),
    bind("tab  i", &[TAB, typed('i')], Action::OpenDetail)
        .described(Sessions, "open the full detail view")
        .footer("tab detail")
        .when(SelectedRowCan(OpenDetail)),
    bind("p", &[typed('p')], Action::TogglePin)
        .described(Sessions, "pin or unpin a top-level row (this view only)")
        .footer("p pin")
        .when(SelectedRowCan(Pin)),
    bind("r", &[typed('r')], Action::StartRename)
        .described(Sessions, "set a nickname for the session; empty clears it")
        .footer("r rename")
        .when(SelectedRowCan(Rename)),
    OPEN_DIRECTORY,
    COPY,
    OPEN_PULL_REQUEST,
    KILL,
    KILL_FROM_SUBAGENT_ROW,
    bind("d", &[typed('d')], Action::Dismiss)
        .described(Sessions, "dismiss an unread session without jumping")
        .footer("d dismiss")
        .when(SelectedRowCan(Dismiss)),
    ALLOW_PROMPT,
    DENY_PROMPT,
    SHOW_HELP,
    bind("/", &[typed('/')], Action::StartSearch)
        .described(Navigate, "search")
        .footer("/ search"),
    bind("n/N", &[typed('n')], Action::SelectNextWaiting)
        .described(Navigate, "next / previous session waiting for you")
        .footer("n/N waiting")
        .when(SessionNeedsYou),
    bind("n/N", &[typed('N')], Action::SelectPreviousWaiting),
    bind(
        ",",
        &[typed(',')],
        Action::Settings(SettingsAction::OpenSettings),
    )
    .described(Other, "edit the settings and save them to the config file")
    .footer(", settings"),
    bind("H", &[typed('H')], Action::OpenHistory)
        .described(Sessions, "browse Claude Code sessions that have ended")
        .footer("H history"),
    bind("j/k  ↑/↓", &[typed('j'), DOWN], Action::MoveDown)
        .described(Navigate, "move the selection"),
    bind("j/k  ↑/↓", &[typed('k'), UP], Action::MoveUp),
    bind("pgup/pgdn", &[PAGE_DOWN], Action::PageDown)
        .described(Navigate, "move the selection a page"),
    bind("pgup/pgdn", &[PAGE_UP], Action::PageUp),
    bind("v", &[typed('v')], Action::CycleView).described(View, "cycle the view"),
    bind(
        "h/l  ←/→",
        &[typed('l'), key(KeyCode::Right)],
        Action::ExpandSelected,
    )
    .described(View, "collapse / expand, or move to the parent"),
    bind(
        "h/l  ←/→",
        &[typed('h'), key(KeyCode::Left)],
        Action::CollapseSelected,
    ),
    bind("+/-", &[typed('+')], Action::ExpandAll).described(View, "expand / collapse everything"),
    bind("+/-", &[typed('-')], Action::CollapseAll),
    bind("s/S", &[typed('s')], Action::CycleSort)
        .described(View, "cycle the sort column / reverse it"),
    bind("s/S", &[typed('S')], Action::ReverseSort),
    bind(
        "1 2 3",
        &[typed('1'), typed('2'), typed('3')],
        Action::TogglePanel,
    )
    .described(View, "toggle the usage, context and detail panels"),
    bind("q", &[typed('q')], Action::Quit).described(Other, "quit"),
];

pub(super) const DETAIL: &[Binding] = &[
    bind("enter", &[ENTER], Action::JumpToSession)
        .described(Sessions, "jump to the agent")
        .footer("enter jump"),
    bind("esc  tab  q", &[ESC, TAB, typed('q')], Action::CloseDetail)
        .described(Other, "back to the dashboard")
        .footer("esc back"),
    bind("j/k  ↑/↓", &[typed('j'), DOWN], Action::MoveDown)
        .described(Navigate, "scroll")
        .footer("j/k scroll"),
    bind("j/k  ↑/↓", &[typed('k'), UP], Action::MoveUp),
    bind("e", &[typed('e')], Action::ToggleChatHistory)
        .described(
            View,
            "show or hide the messages between the prompt and the latest ones",
        )
        .footer("e show all messages")
        .when(ChatHistoryCollapsed),
    bind("e", &[typed('e')], Action::ToggleChatHistory)
        .footer("e hide older messages")
        .when(ChatHistoryExpanded),
    bind("f", &[typed('f')], Action::ToggleFollow)
        .described(View, "follow the newest messages, or stop")
        .footer("f follow")
        .when(ViewNotFollowing),
    bind("f", &[typed('f')], Action::ToggleFollow)
        .footer("f stop following")
        .when(ViewFollowing),
    bind("pgup/pgdn", &[PAGE_DOWN], Action::PageDown).described(Navigate, "scroll a page"),
    bind("pgup/pgdn", &[PAGE_UP], Action::PageUp),
    bind("g/G", &[typed('g'), HOME], Action::MoveToStart)
        .described(Navigate, "jump to the top / bottom"),
    bind("g/G", &[typed('G'), END], Action::MoveToEnd),
    OPEN_DIRECTORY,
    COPY,
    OPEN_PULL_REQUEST,
    KILL,
    KILL_FROM_SUBAGENT_ROW,
    ALLOW_PROMPT,
    DENY_PROMPT,
    SHOW_HELP,
];

pub(super) const HISTORY: &[Binding] = &[
    SHOW_HELP,
    bind("esc", &[ESC], Action::ClearHistoryFilter)
        .described(Other, "clear the filter")
        .footer("esc clear filter")
        .when(HistoryFiltered),
    bind("q  H", &[typed('q'), typed('H')], Action::CloseHistory)
        .described(Other, "back to the dashboard")
        .when(HistoryFiltered),
    bind(
        "esc  q  H",
        &[ESC, typed('q'), typed('H')],
        Action::CloseHistory,
    )
    .described(Other, "back to the dashboard")
    .footer("esc back")
    .when(HistoryUnfiltered),
    bind("j/k  ↑/↓", &[typed('j'), DOWN], Action::MoveDown)
        .described(Navigate, "move the selection")
        .footer("j/k move"),
    bind("j/k  ↑/↓", &[typed('k'), UP], Action::MoveUp),
    bind("pgup/pgdn", &[PAGE_DOWN], Action::PageDown)
        .described(Navigate, "move the selection a page")
        .footer("pgup/pgdn page"),
    bind("pgup/pgdn", &[PAGE_UP], Action::PageUp),
    bind("g/G", &[typed('g'), HOME], Action::MoveToStart)
        .described(Navigate, "jump to the first / last session"),
    bind("g/G", &[typed('G'), END], Action::MoveToEnd),
    bind("/", &[typed('/')], Action::StartHistoryFilter)
        .described(
            Navigate,
            "filter by title, project, branch or id; enter keeps it",
        )
        .footer("/ search"),
    bind("y", &[typed('y')], Action::CopyResumeCommand)
        .described(Sessions, "copy the command that resumes the session")
        .footer("y copy resume command"),
];

pub(super) const HISTORY_QUERY: &[Binding] = &[
    bind("esc", &[ESC], Action::ClearHistoryFilter)
        .described(Other, "clear the filter")
        .footer("esc clear"),
    bind("enter", &[ENTER], Action::KeepHistoryFilter)
        .described(Other, "keep the filter and stop typing")
        .footer("enter keep filter"),
    bind("↑/↓", &[DOWN], Action::MoveDown)
        .described(Navigate, "move the selection")
        .footer("↑/↓ move"),
    bind("↑/↓", &[UP], Action::MoveUp),
    bind("pgup/pgdn", &[PAGE_DOWN], Action::PageDown)
        .described(Navigate, "move the selection a page")
        .footer("pgup/pgdn page"),
    bind("pgup/pgdn", &[PAGE_UP], Action::PageUp),
];

pub(super) const SEARCH: &[Binding] = &[
    bind("esc", &[ESC], Action::CloseSearch)
        .described(Other, "close the search")
        .footer("esc cancel"),
    bind("enter", &[ENTER], Action::JumpFromSearch)
        .described(Sessions, "jump to the selected agent")
        .footer("enter jump"),
    bind("↑/↓  ctrl-n/p", &[DOWN, ctrl('n')], Action::MoveDown)
        .described(Navigate, "move the selection")
        .footer("↑/↓ move"),
    bind("↑/↓  ctrl-n/p", &[UP, ctrl('p')], Action::MoveUp),
    bind("pgup/pgdn", &[PAGE_DOWN], Action::PageDown)
        .described(Navigate, "move the selection a page"),
    bind("pgup/pgdn", &[PAGE_UP], Action::PageUp),
];

pub(super) const RENAME: &[Binding] = &[
    bind("esc", &[ESC], Action::CancelRename)
        .described(Other, "discard the nickname")
        .footer("esc cancel"),
    bind("enter", &[ENTER], Action::FinishRename)
        .described(Other, "save the nickname")
        .footer("enter save"),
];

pub(super) const HELP: &[Binding] = &[
    bind("tab", &[TAB], Action::SwitchHelpTab)
        .described(Navigate, "switch between keys and glossary"),
    bind("↑/↓", &[DOWN], Action::ScrollHelp(Movement::Down)).described(Navigate, "scroll the help"),
    bind("↑/↓", &[UP], Action::ScrollHelp(Movement::Up)),
    bind(
        "pgup/pgdn",
        &[PAGE_DOWN],
        Action::ScrollHelp(Movement::PageDown),
    )
    .described(Navigate, "scroll the help a page"),
    bind(
        "pgup/pgdn",
        &[PAGE_UP],
        Action::ScrollHelp(Movement::PageUp),
    ),
    bind(
        "?  q  esc",
        &[typed('?'), typed('q'), ESC],
        Action::CloseOverlay,
    )
    .described(Other, "close this help"),
];

pub(super) const COPY_MENU: &[Binding] = &[bind(
    "esc  q  y",
    &[ESC, typed('q'), typed('y')],
    Action::CloseOverlay,
)
.described(Other, "close the menu")];

pub(super) const PLAN_APPROVAL: &[Binding] = &[
    bind(
        "↑/↓  j/k",
        &[DOWN, typed('j')],
        Action::MovePlanSelectionDown,
    )
    .described(Other, "move the highlight"),
    bind("↑/↓  j/k", &[UP, typed('k')], Action::MovePlanSelectionUp),
    bind("enter", &[ENTER], Action::ConfirmPlanSelection)
        .described(Other, "pick the highlighted option"),
    bind(
        "1",
        &[typed('1')],
        Action::ChoosePlanOption(PlanOption::ApproveManually),
    )
    .described(Other, "approve the plan and review each edit"),
    bind(
        "2",
        &[typed('2')],
        Action::ChoosePlanOption(PlanOption::ApproveWithAutoMode),
    )
    .described(Other, "approve the plan and use auto mode"),
    bind(
        "3",
        &[typed('3')],
        Action::ChoosePlanOption(PlanOption::Decline),
    )
    .described(Other, "decline the plan and keep planning"),
    bind("esc", &[ESC], Action::CloseOverlay).described(Other, "close without sending anything"),
];

pub(super) const KILL_CONFIRMATION: &[Binding] = &[bind("y", &[typed('y')], Action::ConfirmKill)
    .described(Other, "kill the session; any other key cancels")];
