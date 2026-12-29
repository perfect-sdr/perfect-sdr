// SPDX-License-Identifier: MPL-2.0

//! The contact guide for other programs.

use serde_json::Value;

use super::{Given, Tool, tool};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "contact_guide",
    false,
    "What counts as a contact, and what to say, wait for and do in each kind of contact, with the callsign of the user in it. \
     Without page it returns what counts and the names of all pages. For parks and summits it also returns how many contacts of today are in the log.",
    &[
        (
            "page",
            "string",
            "Such as \"FT8 and FT4\" or \"Park (POTA)\", from the list",
        ),
        (
            "role",
            "string",
            "Which side of the contact, from the list. Default is the first",
        ),
        (
            "show",
            "boolean",
            "Also opens the page for the user, on a computer in a window of its own. Default false",
        ),
    ],
);

impl Station {
    pub(super) fn contact_guide_command(&mut self, given: &Given) -> Result<Value, String> {
        let (page, role) = (given.text("page")?, given.text("role")?);
        let show = given.truth("show")?.unwrap_or(false);
        self.guide_page(page.as_deref(), role.as_deref(), show)
    }
}
