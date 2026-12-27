// SPDX-License-Identifier: MPL-2.0

//! What the settings say about the server, and what they do with it.

use super::{ALLOWED, Access, PASSWORD, new_password};
use crate::station::Station;

impl Station {
    /// Who may connect according to the settings, and what is wrong with them.
    pub fn access(&self) -> (Access, Option<String>) {
        Access::new(self.text(PASSWORD), self.text(ALLOWED))
    }

    /// Starts the server again if somebody else may connect now.
    pub fn follow_access(&mut self) {
        // Not with half a password or address.
        if self
            .editing
            .is_some_and(|f| [PASSWORD, ALLOWED].contains(&f))
        {
            return;
        }
        let access = self.access().0;
        if self.served().is_some_and(|now| *now != access) {
            self.serve(true);
        }
    }

    fn mcp_address(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    pub fn copy_address(&mut self) {
        self.copy = Some(self.mcp_address());
    }

    /// With the password, which nobody could type from the dots.
    pub fn copy_command(&mut self) {
        let password = match self.access().0.password() {
            "" => String::new(),
            // In quotes for the terminal, in which only a quote has a meaning then.
            password => format!(
                " --header 'Authorization: Bearer {}'",
                password.replace('\'', r"'\''")
            ),
        };
        self.copy = Some(format!(
            "claude mcp add --transport http perfect-sdr {}{password}",
            self.mcp_address()
        ));
    }

    pub fn mcp_words(&self) -> String {
        match self.serves() {
            true => self.mcp_address(),
            false => "Off".into(),
        }
    }

    /// Where other computers reach it, if they may.
    pub fn far_address(&self) -> Option<String> {
        let own = self.served()?.own_address()?;
        Some(format!("http://{own}:{}/mcp", self.port))
    }

    pub fn copy_far_address(&mut self) {
        self.copy = self.far_address();
    }

    pub fn far_words(&self) -> String {
        let (access, problem) = self.access();
        match problem {
            Some(problem) => problem,
            None if !access.is_open() => "Only this computer can connect".into(),
            None if !self.serves() => "Off".into(),
            None => self
                .far_address()
                .unwrap_or("This computer is not in that network".into()),
        }
    }

    pub fn make_mcp_password(&mut self) {
        match new_password() {
            Ok(password) => {
                self.editing = None;
                self.texts.insert(PASSWORD, password.clone());
                self.copy = Some(password);
                self.unsaved = true;
                self.say("The new password is copied. Programs that connect need it now");
            }
            Err(e) => self.say(e),
        }
    }
}
