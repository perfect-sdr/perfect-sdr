// SPDX-License-Identifier: MPL-2.0

//! The lock of the program for other programs. They can close it, and only the person opens it.

use serde_json::Value;

use super::{Given, Tool, tool};
use crate::station::Station;

pub const TOOL: Tool = tool(
    "lock",
    false,
    "Whether the program is locked with a password. lock locks it: the window is covered, receiving and recording go on, what is being sent \
     ends. Only the person can open it again, choose the password, and allow other programs while it is locked; otherwise no tool answers until then.",
    &[(
        "action",
        "string",
        "state (default) or lock, which needs a password that the person has chosen in the settings",
    )],
);

impl Station {
    pub(super) fn lock_command(&mut self, given: &Given) -> Result<Value, String> {
        match given.text("action")?.as_deref() {
            None | Some("state") => {}
            Some("lock") if !self.lock.has_password() => {
                return Err(
                    "The person has to choose a password first, in the settings, page Program lock"
                        .into(),
                );
            }
            Some("lock") => self.lock_program(),
            Some(_) => return Err("action must be state or lock".into()),
        }
        Ok(self.lock_state())
    }
}
