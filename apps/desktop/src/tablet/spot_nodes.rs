// SPDX-License-Identifier: MPL-2.0

//! The nodes of the DX cluster on a computer and an iPad. What is on these pages is in `cluster/nodes.rs`.

use gpui::{Context, Div};

use super::*;
use crate::words::prelude::*;

impl Station {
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
