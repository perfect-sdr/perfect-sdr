//! Shapes the description of a window the way UIKit wants it. Added for Perfect SDR.
//!
//! To VoiceOver something is either one thing, whose parts nobody can reach, or a group that is nothing itself. So a group
//! must not take the focus, and a button with another button in it becomes a group of both.

use std::collections::{HashMap, HashSet};

use gpui::accesskit::{Action, Node, NodeId, Role, TreeUpdate};

/// The buttons that were taken out of their group, and what GPUI calls them.
pub(super) type Moved = HashMap<NodeId, NodeId>;

/// Makes the ids of what was taken out.
const APART: u64 = 0x5eed_0f00_b077_0000;

fn is_control(node: &Node) -> bool {
    [Action::Click, Action::Increment, Action::SetValue]
        .into_iter()
        .any(|a| node.supports_action(a))
        || matches!(node.role(), Role::TextInput | Role::ListBoxOption)
}

/// The nodes with a control somewhere below them.
fn holders(nodes: &HashMap<NodeId, Node>, id: NodeId, found: &mut HashSet<NodeId>) -> bool {
    let Some(node) = nodes.get(&id) else {
        return false;
    };
    let mut holds = false;
    for child in node.children() {
        holds |= holders(nodes, *child, found);
    }
    if holds {
        found.insert(id);
    }
    holds || is_control(node)
}

pub(super) fn shape(mut tree: TreeUpdate) -> (TreeUpdate, Moved) {
    let mut nodes: HashMap<_, _> = tree.nodes.drain(..).collect();
    let children = nodes.values().flat_map(|n| n.children()).copied();
    let children: HashSet<_> = children.collect();
    let tops: Vec<_> = nodes
        .keys()
        .filter(|id| !children.contains(id))
        .copied()
        .collect();
    let mut found = HashSet::new();
    for id in tops {
        holders(&nodes, id, &mut found);
    }

    let mut moved = Moved::new();
    for id in &found {
        let Some(mut group) = nodes.remove(id) else {
            continue;
        };
        if is_control(&group) {
            let apart = NodeId(id.0 ^ APART);
            let (inside, texts): (Vec<_>, Vec<_>) = group
                .children()
                .iter()
                .partition(|c| found.contains(c) || nodes.get(c).is_some_and(is_control));
            let mut button = group;
            button.set_children(texts);
            group = Node::new(Role::Group);
            if let Some(bounds) = button.bounds() {
                group.set_bounds(bounds);
            }
            group.set_children([vec![apart], inside].concat());
            nodes.insert(apart, button);
            moved.insert(apart, *id);
            if tree.focus == *id {
                tree.focus = apart;
            }
        } else {
            group.remove_action(Action::Focus);
        }
        nodes.insert(*id, group);
    }
    tree.nodes = nodes.into_iter().collect();
    (tree, moved)
}
