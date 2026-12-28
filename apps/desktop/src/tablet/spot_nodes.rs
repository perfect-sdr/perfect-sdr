// SPDX-License-Identifier: MPL-2.0

//! The nodes of the DX cluster on a computer and an iPad. What is on these pages is in `cluster/nodes.rs`.

use gpui::{Context, Div, div, px};

use super::*;
use crate::cluster::SWITCH;
use crate::cluster::nodes::LIST;
use crate::words::prelude::*;

impl Station {
    /// The switch of the cluster on the left card, with the list of nodes beside it.
    pub(super) fn cluster_switch(&self, cx: &mut Context<Self>) -> Div {
        let chosen = row()
            .id("cluster node")
            .relative()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(px(tight(5.0)))
            .cursor_pointer()
            .named("Cluster node")
            .child(div().min_w_0().truncate().child(self.chosen_node_title()))
            .child(dim(DOWN).flex_none());
        line()
            .child(self.label(SWITCH, SWITCH, cx).flex_none())
            .child(self.list_button(LIST, chosen, cx))
            .child(
                checkbox(SWITCH, self.is_on(SWITCH)).on_click(Self::act(cx, |s| s.toggle(SWITCH))),
            )
    }

    pub(super) fn nodes_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.sheet_head("Connection to the cluster", cx))
            .children(self.part_rows(self.node_parts(), cx))
    }

    pub(super) fn node_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.back_head("Change the node", Sheet::Cluster, cx))
            .children(self.part_rows(self.node_editor(), cx))
    }
}
