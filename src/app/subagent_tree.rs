use std::collections::HashMap;

use crate::model::{EpochMillis, Subagent};

const RECENT_FINISHED_SHOWN: usize = 3;
const BRANCH: &str = "├─ ";
const LAST_BRANCH: &str = "└─ ";
const CONTINUING_INDENT: &str = "│  ";
const FINISHED_INDENT: &str = "   ";

/// One line of a session's unfolded subagent tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeLine {
    pub kind: TreeLineKind,
    /// The `│  ├─ ` connectors drawn before the line.
    pub tree_prefix: String,
    /// Index of the parent line; `None` when the session itself is the parent.
    pub parent_line: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeLineKind {
    Subagent { subagent_index: usize },
    EarlierSubagents { hidden_count: usize },
}

/// Marks the running subagents and the most recently active finished ones, plus whatever
/// spawned them so the nesting stays intact.
pub fn running_and_recent(subagents: &[Subagent]) -> Vec<bool> {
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
pub fn with_ancestors(subagents: &[Subagent], mut is_shown: Vec<bool>) -> Vec<bool> {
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

/// The shown subagents nested under their parents in spawn order, after a `+N earlier` line
/// when `hidden_count` subagents are left out.
pub fn tree_lines(subagents: &[Subagent], is_shown: &[bool], hidden_count: usize) -> Vec<TreeLine> {
    let children = children_by_parent(subagents, is_shown);
    let root_count = children.get(&None).map_or(0, Vec::len);
    let mut lines = Vec::new();
    if hidden_count > 0 {
        lines.push(TreeLine {
            kind: TreeLineKind::EarlierSubagents { hidden_count },
            tree_prefix: branch(root_count == 0).to_owned(),
            parent_line: None,
        });
    }
    push_children(&mut lines, &children, None, "");
    lines
}

fn push_children(
    lines: &mut Vec<TreeLine>,
    children: &HashMap<Option<usize>, Vec<usize>>,
    parent: Option<usize>,
    indent: &str,
) {
    let Some(siblings) = children.get(&parent) else {
        return;
    };
    let parent_line = parent.and_then(|parent| {
        lines.iter().position(|line| {
            line.kind
                == TreeLineKind::Subagent {
                    subagent_index: parent,
                }
        })
    });
    for (position, &subagent_index) in siblings.iter().enumerate() {
        let is_last = position + 1 == siblings.len();
        lines.push(TreeLine {
            kind: TreeLineKind::Subagent { subagent_index },
            tree_prefix: format!("{indent}{}", branch(is_last)),
            parent_line,
        });
        let child_indent = if is_last {
            FINISHED_INDENT
        } else {
            CONTINUING_INDENT
        };
        push_children(
            lines,
            children,
            Some(subagent_index),
            &format!("{indent}{child_indent}"),
        );
    }
}

/// Subagents whose parent is unknown or not shown hang off the session.
fn children_by_parent(
    subagents: &[Subagent],
    is_shown: &[bool],
) -> HashMap<Option<usize>, Vec<usize>> {
    let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for index in (0..subagents.len()).filter(|&index| is_shown[index]) {
        let parent = parent_index(subagents, index).filter(|&parent| is_shown[parent]);
        children.entry(parent).or_default().push(index);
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

    fn rendered(subagents: &[Subagent], is_shown: &[bool], hidden_count: usize) -> Vec<String> {
        tree_lines(subagents, is_shown, hidden_count)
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
                "├─ +2",
                "├─ planner",
                "│  ├─ reader",
                "│  └─ writer",
                "└─ reviewer",
            ]
        );
    }

    #[test]
    fn child_lines_point_at_their_parent_line() {
        let subagents = vec![
            subagent("planner", false, 1),
            spawned_by("planner", subagent("reader", false, 2)),
        ];

        let lines = tree_lines(&subagents, &[true, true], 0);

        assert_eq!(lines[0].parent_line, None);
        assert_eq!(lines[1].parent_line, Some(0));
    }

    #[test]
    fn a_self_parented_subagent_hangs_off_the_session() {
        let subagents = vec![spawned_by("loop", subagent("loop", true, 1))];

        let lines = rendered(&subagents, &[true], 0);

        assert_eq!(lines, ["└─ loop"]);
    }
}
