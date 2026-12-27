// SPDX-License-Identifier: MPL-2.0

//! Sends an e-mail through the mail server of the person (SMTP, RFC 5321).

mod letter;
mod talk;
#[cfg(test)]
mod test;
mod trust;

use std::fmt;

/// How the connection is protected.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Security {
    /// TLS from the start on port 465, and on any other port as soon as the server offers it.
    #[default]
    Auto,
    /// TLS from the start.
    Tls,
    /// Starts in plain text and has to change to TLS before anything else is said.
    StartTls,
    /// Plain text. A password is then only sent to this computer.
    None,
}

/// The server that takes the letters.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Server {
    pub host: String,
    /// 0 chooses the usual one: 465 for TLS, 25 for plain text, otherwise 587, and 465 if nobody answers there.
    pub port: u16,
    pub security: Security,
    /// Empty if the server wants no sign-in.
    pub user: String,
    pub password: String,
    /// The password is an OAuth token.
    pub token: bool,
}

/// Without the password.
impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Server")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field("user", &self.user)
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

/// Addresses are written as `q1abc@example.org` or `Name <q1abc@example.org>`.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Letter {
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub text: String,
}

/// Sends a letter and waits until the server has taken it. What was said with the server is added to the log, one line
/// each, without the password in any form. If only some of the recipients were refused the others get the letter, and
/// the error names the refused ones.
pub fn send(server: &Server, letter: &Letter, log: &mut Vec<String>) -> Result<(), String> {
    talk::send(server, letter, log, talk::PATIENCE, trust::config)
}

/// Name, server and port of well-known providers, from their help pages. Most want a password that was made for one app,
/// and Outlook.com wants an OAuth token.
pub fn presets() -> [(&'static str, &'static str, u16); 10] {
    [
        // https://support.google.com/mail/answer/7104828
        ("Gmail", "smtp.gmail.com", 587),
        // https://support.microsoft.com/office/d088b986-291d-42b8-9564-9c414e2aa040
        ("Outlook, Hotmail, MSN", "smtp-mail.outlook.com", 587),
        // https://help.yahoo.com/kb/SLN4724.html
        ("Yahoo", "smtp.mail.yahoo.com", 465),
        // Help page SLN4724 of Yahoo, which runs it, has the same ports.
        ("AOL", "smtp.aol.com", 465),
        // https://support.apple.com/102525
        ("iCloud", "smtp.mail.me.com", 587),
        // https://support.gmx.com/pop-imap/imap/server.html
        ("GMX", "mail.gmx.com", 587),
        // https://hilfe.gmx.net/pop-imap/imap/imap-serverdaten.html
        ("GMX (Germany)", "mail.gmx.net", 587),
        // https://hilfe.web.de/pop-imap/imap/imap-serverdaten.html
        ("Web.de", "smtp.web.de", 587),
        // https://support.mail.com/pop-imap/setup-emailprogram-fails.html
        ("Mail.com", "smtp.mail.com", 587),
        // https://www.zoho.com/mail/help/zoho-smtp.html
        ("Zoho", "smtp.zoho.com", 465),
    ]
}
