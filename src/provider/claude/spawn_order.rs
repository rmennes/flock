use std::cmp::Ordering;
use std::collections::HashSet;

use crate::model::Subagent;

/// Orders by start time, then places each subagent right after the one that spawned it. A
/// subagent whose parent is unknown counts as spawned by the main thread.
pub(super) fn in_spawn_order(mut subagents: Vec<Subagent>) -> Vec<Subagent> {
    subagents.sort_by(compare_start);
    let known_ids: HashSet<&str> = subagents
        .iter()
        .map(|subagent| subagent.agent_id.as_str())
        .collect();
    let is_root = |subagent: &Subagent| {
        subagent
            .parent_agent_id
            .as_deref()
            .is_none_or(|parent| !known_ids.contains(parent))
    };
    let mut tree = SpawnTree {
        subagents: &subagents,
        is_placed: vec![false; subagents.len()],
        order: Vec::with_capacity(subagents.len()),
    };
    for (index, subagent) in subagents.iter().enumerate() {
        if is_root(subagent) {
            tree.place_with_descendants(index);
        }
    }
    // Members of a parent cycle have no root above them; they keep start order at the end.
    for index in 0..subagents.len() {
        tree.place_with_descendants(index);
    }
    let order = tree.order;
    let mut slots: Vec<Option<Subagent>> = subagents.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| slots[index].take())
        .collect()
}

/// A subagent without a timestamped line yet has only just started.
fn compare_start(left: &Subagent, right: &Subagent) -> Ordering {
    let start_key = |subagent: &Subagent| (subagent.started_at.is_none(), subagent.started_at);
    start_key(left)
        .cmp(&start_key(right))
        .then_with(|| left.agent_id.cmp(&right.agent_id))
}

struct SpawnTree<'a> {
    subagents: &'a [Subagent],
    is_placed: Vec<bool>,
    order: Vec<usize>,
}

impl SpawnTree<'_> {
    fn place_with_descendants(&mut self, index: usize) {
        if self.is_placed[index] {
            return;
        }
        self.is_placed[index] = true;
        self.order.push(index);
        let agent_id = self.subagents[index].agent_id.as_str();
        let children: Vec<usize> = self
            .subagents
            .iter()
            .enumerate()
            .filter(|(_, candidate)| candidate.parent_agent_id.as_deref() == Some(agent_id))
            .map(|(child_index, _)| child_index)
            .collect();
        for child_index in children {
            self.place_with_descendants(child_index);
        }
    }
}
