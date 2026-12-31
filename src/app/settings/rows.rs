#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingRow {
    View,
    Sort,
    TrackUnread,
    TrackCost,
    HideIdleAfterMins,
    HistoryDays,
    HistoryLimit,
    Columns,
    HiddenPanels,
    DetailFollow,
    NotifyEnabled,
    NotifyOn,
    NotifyAfterSecs,
    NotifyBell,
    NotifyCommand,
    AllowFromDashboard,
    OpenCommand,
}

/// A row edited as text; the number rows are text too, so a value can be typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextField {
    HideIdleAfterMins,
    HistoryDays,
    HistoryLimit,
    NotifyAfterSecs,
    NotifyCommand,
    OpenCommand,
}

impl TextField {
    pub(super) const ALL: [Self; 6] = [
        Self::HideIdleAfterMins,
        Self::HistoryDays,
        Self::HistoryLimit,
        Self::NotifyAfterSecs,
        Self::NotifyCommand,
        Self::OpenCommand,
    ];

    pub(super) fn index(self) -> usize {
        self as usize
    }

    pub(super) fn smallest_number(self) -> u64 {
        match self {
            Self::NotifyAfterSecs | Self::HideIdleAfterMins => 0,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Checklist {
    Columns,
    HiddenPanels,
    NotifyOn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RowKind {
    Choice,
    Switch,
    Text(TextField),
    Checklist(Checklist),
}

impl Checklist {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Columns => " Columns shown ",
            Self::HiddenPanels => " Panels hidden ",
            Self::NotifyOn => " Notify on ",
        }
    }
}

impl SettingRow {
    pub(super) const ALL: [Self; 17] = [
        Self::View,
        Self::Sort,
        Self::TrackUnread,
        Self::TrackCost,
        Self::HideIdleAfterMins,
        Self::HistoryDays,
        Self::HistoryLimit,
        Self::Columns,
        Self::HiddenPanels,
        Self::DetailFollow,
        Self::NotifyEnabled,
        Self::NotifyOn,
        Self::NotifyAfterSecs,
        Self::NotifyBell,
        Self::NotifyCommand,
        Self::AllowFromDashboard,
        Self::OpenCommand,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Sort => "sort",
            Self::TrackUnread => "track_unread",
            Self::TrackCost => "track_cost",
            Self::HideIdleAfterMins => "hide_idle_after_mins",
            Self::HistoryDays => "history_days",
            Self::HistoryLimit => "history_limit",
            Self::Columns => "shown",
            Self::HiddenPanels => "hidden",
            Self::DetailFollow => "follow",
            Self::NotifyEnabled => "enabled",
            Self::NotifyOn => "on",
            Self::NotifyAfterSecs => "after_secs",
            Self::NotifyBell => "bell",
            Self::NotifyCommand => "command",
            Self::AllowFromDashboard => "allow_from_dashboard",
            Self::OpenCommand => "open_command",
        }
    }

    pub(super) fn heading(self) -> &'static str {
        match self {
            Self::View
            | Self::Sort
            | Self::TrackUnread
            | Self::TrackCost
            | Self::HideIdleAfterMins
            | Self::HistoryDays
            | Self::HistoryLimit => "General",
            Self::Columns => "Columns",
            Self::HiddenPanels => "Panels",
            Self::DetailFollow => "Detail view",
            Self::NotifyEnabled
            | Self::NotifyOn
            | Self::NotifyAfterSecs
            | Self::NotifyBell
            | Self::NotifyCommand => "Notifications",
            Self::AllowFromDashboard | Self::OpenCommand => "Actions",
        }
    }

    pub(super) fn kind(self) -> RowKind {
        match self {
            Self::View | Self::Sort => RowKind::Choice,
            Self::TrackUnread
            | Self::TrackCost
            | Self::DetailFollow
            | Self::NotifyEnabled
            | Self::NotifyBell
            | Self::AllowFromDashboard => RowKind::Switch,
            Self::HideIdleAfterMins => RowKind::Text(TextField::HideIdleAfterMins),
            Self::HistoryDays => RowKind::Text(TextField::HistoryDays),
            Self::HistoryLimit => RowKind::Text(TextField::HistoryLimit),
            Self::NotifyAfterSecs => RowKind::Text(TextField::NotifyAfterSecs),
            Self::NotifyCommand => RowKind::Text(TextField::NotifyCommand),
            Self::OpenCommand => RowKind::Text(TextField::OpenCommand),
            Self::Columns => RowKind::Checklist(Checklist::Columns),
            Self::HiddenPanels => RowKind::Checklist(Checklist::HiddenPanels),
            Self::NotifyOn => RowKind::Checklist(Checklist::NotifyOn),
        }
    }
}
