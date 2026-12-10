use std::collections::HashMap;

/// Something the user can fold, keyed so the choice survives refreshes and re-sorting.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum FoldKey {
    /// A session's subagents in the tree view, by session id.
    Session(String),
    /// The finished subagents hidden behind a session's `+N earlier` row.
    EarlierSubagents(String),
    /// A project or host header, by [`Group::key`](super::grouping::Group).
    Group(String),
}

/// The user's fold choices; anything never toggled keeps its default.
#[derive(Debug, Default)]
pub(super) struct FoldState {
    is_expanded_by_key: HashMap<FoldKey, bool>,
}

impl FoldState {
    pub(super) fn is_expanded(&self, key: &FoldKey, default: bool) -> bool {
        self.is_expanded_by_key.get(key).copied().unwrap_or(default)
    }

    pub(super) fn set_expanded(&mut self, key: FoldKey, is_expanded: bool) {
        self.is_expanded_by_key.insert(key, is_expanded);
    }
}
