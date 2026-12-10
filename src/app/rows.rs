use super::folding::{FoldKey, FoldState};
use super::grouping::Group;
use super::subagent_tree::{self, TreeLineKind};
use crate::marks::MarksStore;
use crate::model::Session;
use crate::search::{SessionMatch, SubagentMatch};

/// One line of the session table.
#[derive(Debug, Clone, PartialEq)]
pub enum TableRow {
    Group(GroupRow),
    Session(SessionRow),
    Subagent(SubagentRow),
    EarlierSubagents(EarlierSubagentsRow),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupRow {
    pub group: Group,
    /// Every member, folded or not, in display order.
    pub session_indices: Vec<usize>,
    pub is_expanded: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    pub session_index: usize,
    pub session_match: SessionMatch,
    pub fold: Fold,
    /// The row of the group header the session sits under.
    pub group_row: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubagentRow {
    pub session_index: usize,
    pub subagent_index: usize,
    pub tree_prefix: String,
    /// The row of the session or subagent that spawned it.
    pub parent_row: usize,
    /// What a search matched in the subagent.
    pub subagent_match: Option<SubagentMatch>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EarlierSubagentsRow {
    pub session_index: usize,
    pub hidden_count: usize,
    pub tree_prefix: String,
    pub session_row: usize,
}

/// Whether a session row can show its subagents, and whether it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    Leaf,
    Folded,
    Expanded,
}

impl TableRow {
    /// The session the row shows or belongs to; `None` for a group header.
    pub fn session_index(&self) -> Option<usize> {
        match self {
            TableRow::Group(_) => None,
            TableRow::Session(row) => Some(row.session_index),
            TableRow::Subagent(row) => Some(row.session_index),
            TableRow::EarlierSubagents(row) => Some(row.session_index),
        }
    }

    /// The row ← moves to: a subagent's spawner, or the header of a session's group.
    pub fn parent_row(&self) -> Option<usize> {
        match self {
            TableRow::Group(_) => None,
            TableRow::Session(row) => row.group_row,
            TableRow::Subagent(row) => Some(row.parent_row),
            TableRow::EarlierSubagents(row) => Some(row.session_row),
        }
    }
}

/// The state the rows are built from. `matches` are the sessions to show, already in display
/// order.
pub(super) struct RowSource<'a> {
    pub sessions: &'a [Session],
    pub matches: &'a [SessionMatch],
    pub marks: Option<&'a MarksStore>,
    pub fold_state: &'a FoldState,
    /// A query reveals what it matched, whatever the fold state says.
    pub is_filtering: bool,
}

pub(super) fn flat_rows(source: &RowSource) -> Vec<TableRow> {
    source
        .matches
        .iter()
        .map(|session_match| {
            TableRow::Session(SessionRow {
                session_index: session_match.session_index,
                session_match: session_match.clone(),
                fold: Fold::Leaf,
                group_row: None,
            })
        })
        .collect()
}

pub(super) fn tree_rows(source: &RowSource) -> Vec<TableRow> {
    let mut rows = Vec::new();
    for session_match in source.matches {
        push_session_tree(&mut rows, source, session_match);
    }
    rows
}

/// `groups[i]` is the group of `source.matches[i]`. Groups are ordered by their most urgent
/// member, then by where their first member stands in `matches`; while filtering only the
/// latter counts, so the best match leads.
pub(super) fn grouped_rows(source: &RowSource, groups: &[Group]) -> Vec<TableRow> {
    let mut members_by_group: Vec<(&Group, Vec<&SessionMatch>)> = Vec::new();
    for (session_match, group) in source.matches.iter().zip(groups) {
        match members_by_group
            .iter_mut()
            .find(|(existing, _)| existing.key == group.key)
        {
            Some((_, members)) => members.push(session_match),
            None => members_by_group.push((group, vec![session_match])),
        }
    }
    if !source.is_filtering {
        members_by_group.sort_by_key(|(group, members)| {
            (
                !is_group_pinned(source, group),
                most_urgent_rank(source.sessions, members),
            )
        });
    }
    let mut rows = Vec::new();
    for (group, members) in members_by_group {
        push_group(&mut rows, source, group, &members);
    }
    rows
}

fn is_group_pinned(source: &RowSource, group: &Group) -> bool {
    source
        .marks
        .is_some_and(|marks| marks.is_pinned(&group.key))
}

fn most_urgent_rank(sessions: &[Session], members: &[&SessionMatch]) -> u8 {
    members
        .iter()
        .map(|member| sessions[member.session_index].attention.sort_rank())
        .min()
        .unwrap_or(u8::MAX)
}

fn push_group(
    rows: &mut Vec<TableRow>,
    source: &RowSource,
    group: &Group,
    members: &[&SessionMatch],
) {
    let is_expanded = source.is_filtering
        || source
            .fold_state
            .is_expanded(&FoldKey::Group(group.key.clone()), true);
    let group_row = rows.len();
    rows.push(TableRow::Group(GroupRow {
        group: group.clone(),
        session_indices: members.iter().map(|member| member.session_index).collect(),
        is_expanded,
    }));
    if !is_expanded {
        return;
    }
    rows.extend(members.iter().map(|member| {
        TableRow::Session(SessionRow {
            session_index: member.session_index,
            session_match: (*member).clone(),
            fold: Fold::Leaf,
            group_row: Some(group_row),
        })
    }));
}

fn push_session_tree(rows: &mut Vec<TableRow>, source: &RowSource, session_match: &SessionMatch) {
    let session = &source.sessions[session_match.session_index];
    let session_row = rows.len();
    let fold = session_fold(source, session, session_match);
    rows.push(TableRow::Session(SessionRow {
        session_index: session_match.session_index,
        session_match: session_match.clone(),
        fold,
        group_row: None,
    }));
    if fold != Fold::Expanded {
        return;
    }
    let (is_shown, hidden_count) = shown_subagents(source, session, session_match);
    for line in subagent_tree::tree_lines(&session.subagents, &is_shown, hidden_count) {
        let parent_row = line
            .parent_line
            .map_or(session_row, |parent_line| session_row + 1 + parent_line);
        rows.push(match line.kind {
            TreeLineKind::Subagent { subagent_index } => TableRow::Subagent(SubagentRow {
                session_index: session_match.session_index,
                subagent_index,
                tree_prefix: line.tree_prefix,
                parent_row,
                subagent_match: session_match.subagent_match(subagent_index).cloned(),
            }),
            TreeLineKind::EarlierSubagents { hidden_count } => {
                TableRow::EarlierSubagents(EarlierSubagentsRow {
                    session_index: session_match.session_index,
                    hidden_count,
                    tree_prefix: line.tree_prefix,
                    session_row,
                })
            }
        });
    }
}

/// Sessions with a running subagent start unfolded; a query unfolds the ones whose
/// subagents it matched.
fn session_fold(source: &RowSource, session: &Session, session_match: &SessionMatch) -> Fold {
    if session.subagents.is_empty() {
        return Fold::Leaf;
    }
    let has_running_subagent = session.subagents.iter().any(|subagent| subagent.is_running);
    let is_expanded = source.fold_state.is_expanded(
        &FoldKey::Session(session.session_id.clone()),
        has_running_subagent,
    );
    let is_revealed_by_query = source.is_filtering && !session_match.subagent_matches.is_empty();
    if is_expanded || is_revealed_by_query {
        Fold::Expanded
    } else {
        Fold::Folded
    }
}

/// Which subagents an unfolded session shows, and how many sit behind `+N earlier`. A query
/// shows just the matches.
fn shown_subagents(
    source: &RowSource,
    session: &Session,
    session_match: &SessionMatch,
) -> (Vec<bool>, usize) {
    let subagents = &session.subagents;
    if source.is_filtering && !session_match.subagent_matches.is_empty() {
        let mut is_matched = vec![false; subagents.len()];
        for subagent_match in &session_match.subagent_matches {
            is_matched[subagent_match.subagent_index] = true;
        }
        return (subagent_tree::with_ancestors(subagents, is_matched), 0);
    }
    let shows_earlier = source.fold_state.is_expanded(
        &FoldKey::EarlierSubagents(session.session_id.clone()),
        false,
    );
    if shows_earlier {
        return (vec![true; subagents.len()], 0);
    }
    let is_shown = subagent_tree::running_and_recent(subagents);
    let hidden_count = is_shown.iter().filter(|&&shown| !shown).count();
    (is_shown, hidden_count)
}
