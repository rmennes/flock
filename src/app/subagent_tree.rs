use std::collections::HashMap;

use crate::model::{EpochMillis, Subagent};

const RECENT_FINISHED_SHOWN: usize = 3;
const BRANCH: &str = "├─ ";
const LAST_BRANCH: &str = "└─ ";
const CONTINUING_INDENT: &str = "│  ";
const FINISHED_INDENT: &str = "   ";

/// One line of a session's unfolded subagent tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TreeLine {
    pub kind: TreeLineKind,
    /// The `│  ├─ ` connectors drawn before the line.
    pub tree_prefix: String,
    /// The table row of the line's parent: the session row or another subagent line.
    pub parent_row: usize,
}

/// Which subagents an unfolded session shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SubagentVisibility {
    pub is_shown: Vec<bool>,
    /// How many subagents the `+N earlier` line stands for; 0 when there is no such line.
    pub earlier_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TreeLineKind {
    Subagent { subagent_index: usize },
    EarlierSubagents { hidden_count: usize },
}

/// Marks the running subagents and the most recently active finished ones, plus whatever
/// spawned them so the nesting stays intact.
pub(super) fn running_and_recent(subagents: &[Subagent]) -> Vec<bool> {
    let mut finished: Vec<usize> = (0..subagents.len())
        .filter(|&index| !subagents[index].is_running)
        .collect();
    finished.sort_by_key(|&index| (last_seen_at(&subagents[index]), index));
    let mut is_shown: Vec<bool> = subagents
        .iter()
        .map(|subagent| subagent.is_running)
        .collect();
    for &index in finished.iter().rev().take(RECENT_FINISHED_SHOWN) {
        is_shown[index] = true;
    }
    with_ancestors(subagents, is_shown)
}

/// Adds every ancestor of a shown subagent, so a match deep in the tree keeps its parents.
pub(super) fn with_ancestors(subagents: &[Subagent], mut is_shown: Vec<bool>) -> Vec<bool> {
    for index in 0..subagents.len() {
        if !is_shown[index] {
            continue;
        }
        let mut ancestor = parent_index(subagents, index);
        while let Some(parent) = ancestor {
            if is_shown[parent] {
                break;
            }
            is_shown[parent] = true;
            ancestor = parent_index(subagents, parent);
        }
    }
    is_shown
}

/// The shown subagents nested under their parents, newest first, followed by a `+N earlier`
/// line when `earlier_count` is above zero. The lines sit in the rows right below
/// `session_row`.
pub(super) fn tree_lines(
    subagents: &[Subagent],
    visibility: &SubagentVisibility,
    session_row: usize,
) -> Vec<TreeLine> {
    let mut builder = TreeBuilder {
        children: children_by_parent(subagents, &visibility.is_shown),
        lines: Vec::new(),
        session_row,
        has_earlier_line: visibility.earlier_count > 0,
    };
    builder.push_children(None, session_row, "");
    if visibility.earlier_count > 0 {
        builder.lines.push(TreeLine {
            kind: TreeLineKind::EarlierSubagents {
                hidden_count: visibility.earlier_count,
            },
            tree_prefix: LAST_BRANCH.to_owned(),
            parent_row: session_row,
        });
    }
    builder.lines
}

struct TreeBuilder {
    children: HashMap<Option<usize>, Vec<usize>>,
    lines: Vec<TreeLine>,
    session_row: usize,
    has_earlier_line: bool,
}

impl TreeBuilder {
    fn push_children(&mut self, parent: Option<usize>, parent_row: usize, indent: &str) {
        let Some(siblings) = self.children.remove(&parent) else {
            return;
        };
        let is_followed_by_earlier_line = parent.is_none() && self.has_earlier_line;
        for (position, &subagent_index) in siblings.iter().enumerate() {
            let is_last = position + 1 == siblings.len() && !is_followed_by_earlier_line;
            let row = self.session_row + 1 + self.lines.len();
            self.lines.push(TreeLine {
                kind: TreeLineKind::Subagent { subagent_index },
                tree_prefix: format!("{indent}{}", branch(is_last)),
                parent_row,
            });
            let child_indent = if is_last {
                FINISHED_INDENT
            } else {
                CONTINUING_INDENT
            };
            self.push_children(
                Some(subagent_index),
                row,
                &format!("{indent}{child_indent}"),
            );
        }
    }
}

/// Siblings are ordered running first, then newest first. A subagent that is itself finished
/// but spawned a running one counts as running, so the live work is never buried.
///
/// Subagents whose parent is unknown or not shown hang off the session.
fn children_by_parent(
    subagents: &[Subagent],
    is_shown: &[bool],
) -> HashMap<Option<usize>, Vec<usize>> {
    let is_running = with_ancestors(
        subagents,
        subagents
            .iter()
            .map(|subagent| subagent.is_running)
            .collect(),
    );
    let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for index in (0..subagents.len()).rev().filter(|&index| is_shown[index]) {
        let parent = parent_index(subagents, index).filter(|&parent| is_shown[parent]);
        children.entry(parent).or_default().push(index);
    }
    for siblings in children.values_mut() {
        siblings.sort_by_key(|&index| !is_running[index]);
    }
    children
}

/// A subagent that names itself as its parent is treated as spawned by the main thread.
fn parent_index(subagents: &[Subagent], index: usize) -> Option<usize> {
    let parent_id = subagents[index].parent_agent_id.as_ref()?;
    subagents
        .iter()
        .position(|candidate| &candidate.agent_id == parent_id)
        .filter(|&parent| parent != index)
}

fn last_seen_at(subagent: &Subagent) -> Option<EpochMillis> {
    subagent.last_activity_at.or(subagent.started_at)
}

fn branch(is_last: bool) -> &'static str {
    if is_last { LAST_BRANCH } else { BRANCH }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subagent(agent_id: &str, is_running: bool, last_activity: u64) -> Subagent {
        Subagent {
            agent_id: agent_id.into(),
            agent_type: agent_id.into(),
            is_running,
            last_activity_at: Some(EpochMillis(last_activity)),
            ..Subagent::default()
        }
    }

    fn spawned_by(parent: &str, child: Subagent) -> Subagent {
        Subagent {
            parent_agent_id: Some(parent.into()),
            ..child
        }
    }

    fn visibility(is_shown: &[bool], earlier_count: usize) -> SubagentVisibility {
        SubagentVisibility {
            is_shown: is_shown.to_vec(),
            earlier_count,
        }
    }

    fn rendered(subagents: &[Subagent], is_shown: &[bool], earlier_count: usize) -> Vec<String> {
        tree_lines(subagents, &visibility(is_shown, earlier_count), 0)
            .into_iter()
            .map(|line| match line.kind {
                TreeLineKind::Subagent { subagent_index } => {
                    format!("{}{}", line.tree_prefix, subagents[subagent_index].agent_id)
                }
                TreeLineKind::EarlierSubagents { hidden_count } => {
                    format!("{}+{hidden_count}", line.tree_prefix)
                }
            })
            .collect()
    }

    #[test]
    fn running_ones_and_the_three_latest_finished_ones_are_shown() {
        let subagents = vec![
            subagent("old", false, 1),
            subagent("live", true, 2),
            subagent("recent1", false, 30),
            subagent("older", false, 5),
            subagent("recent2", false, 40),
            subagent("recent3", false, 50),
        ];

        let is_shown = running_and_recent(&subagents);

        assert_eq!(is_shown, [false, true, true, false, true, true]);
    }

    #[test]
    fn a_shown_nested_subagent_keeps_its_old_parent() {
        let subagents = vec![
            subagent("planner", false, 1),
            subagent("a", false, 10),
            subagent("b", false, 11),
            subagent("c", false, 12),
            spawned_by("planner", subagent("worker", true, 2)),
        ];

        let is_shown = running_and_recent(&subagents);

        assert_eq!(is_shown, [true, true, true, true, true]);
    }

    #[test]
    fn nested_subagents_are_drawn_under_their_parent() {
        let subagents = vec![
            subagent("planner", false, 1),
            spawned_by("planner", subagent("reader", false, 2)),
            spawned_by("planner", subagent("writer", true, 3)),
            subagent("reviewer", true, 4),
        ];

        let lines = rendered(&subagents, &[true; 4], 2);

        assert_eq!(
            lines,
            [
                "├─ reviewer",
                "├─ planner",
                "│  ├─ writer",
                "│  └─ reader",
                "└─ +2",
            ]
        );
    }

    #[test]
    fn child_lines_point_at_the_absolute_row_of_their_parent() {
        let subagents = vec![
            subagent("planner", false, 1),
            spawned_by("planner", subagent("reader", false, 2)),
        ];

        let lines = tree_lines(&subagents, &visibility(&[true, true], 0), 7);

        assert_eq!(lines[0].parent_row, 7);
        assert_eq!(lines[1].parent_row, 8);
    }

    #[test]
    fn the_earlier_line_hangs_off_the_session_row() {
        let lines = tree_lines(&[subagent("a", true, 1)], &visibility(&[true], 2), 4);

        assert_eq!(lines[1].parent_row, 4);
    }

    #[test]
    fn a_self_parented_subagent_hangs_off_the_session() {
        let subagents = vec![spawned_by("loop", subagent("loop", true, 1))];

        let lines = rendered(&subagents, &[true], 0);

        assert_eq!(lines, ["└─ loop"]);
    }

    #[test]
    fn flat_siblings_are_drawn_newest_first() {
        let subagents = vec![
            subagent("first", false, 1),
            subagent("second", false, 2),
            subagent("third", false, 3),
        ];

        let lines = rendered(&subagents, &[true; 3], 0);

        assert_eq!(lines, ["├─ third", "├─ second", "└─ first"]);
    }

    #[test]
    fn running_siblings_are_drawn_above_finished_ones() {
        let subagents = vec![
            subagent("live_old", true, 1),
            subagent("done_new", false, 2),
            subagent("live_new", true, 3),
            subagent("done_newest", false, 4),
        ];

        let lines = rendered(&subagents, &[true; 4], 0);

        assert_eq!(
            lines,
            [
                "├─ live_new",
                "├─ live_old",
                "├─ done_newest",
                "└─ done_new"
            ]
        );
    }

    #[test]
    fn a_finished_parent_of_a_running_subagent_is_drawn_among_the_running_ones() {
        let subagents = vec![
            subagent("planner", false, 1),
            spawned_by("planner", subagent("worker", true, 2)),
            subagent("done", false, 3),
        ];

        let lines = rendered(&subagents, &[true; 3], 0);

        assert_eq!(lines, ["├─ planner", "│  └─ worker", "└─ done"]);
    }

    #[test]
    fn running_children_are_drawn_above_finished_ones_under_their_parent() {
        let subagents = vec![
            subagent("planner", true, 1),
            spawned_by("planner", subagent("live", true, 2)),
            spawned_by("planner", subagent("done", false, 3)),
        ];

        let lines = rendered(&subagents, &[true; 3], 0);

        assert_eq!(lines, ["└─ planner", "   ├─ live", "   └─ done"]);
    }

    #[test]
    fn children_of_a_subagent_are_drawn_newest_first_under_it() {
        let subagents = vec![
            subagent("planner", true, 1),
            spawned_by("planner", subagent("reader", true, 2)),
            spawned_by("planner", subagent("writer", true, 3)),
        ];

        let lines = rendered(&subagents, &[true; 3], 0);

        assert_eq!(lines, ["└─ planner", "   ├─ writer", "   └─ reader"]);
    }

    #[test]
    fn the_earlier_line_closes_the_group_at_the_bottom() {
        let subagents = vec![subagent("only", true, 1)];

        let lines = rendered(&subagents, &[true], 4);

        assert_eq!(lines, ["├─ only", "└─ +4"]);
    }

    #[test]
    fn the_earlier_line_is_alone_when_nothing_is_shown() {
        let lines = rendered(&[subagent("old", false, 1)], &[false], 1);

        assert_eq!(lines, ["└─ +1"]);
    }
}
