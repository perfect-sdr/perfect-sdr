// SPDX-License-Identifier: MPL-2.0

//! Alarms by e-mail: the account, and the letters that wait. `perfect_sdr_notify::mail` talks with the server.

use std::sync::mpsc::{Receiver as Inbox, channel};

use perfect_sdr_notify::mail::{Letter, Security, Server, presets, send};

use super::ways::{ABOUT as OTHERS_ABOUT, HELP as OTHERS_HELP};
use crate::dialogs::Item;
use crate::station::*;
use crate::words::t;

pub const PROVIDER: &str = "Mail provider";
const HOST: &str = "Mail server";
const PORT: &str = "Mail port";
const SECURITY: &str = "Mail security";
const ACCOUNT: &str = "Mail account";
/// In the file with the other passwords.
pub const PASSWORD: &str = "Mail password";
pub const TOKEN: &str = "The password is a token";
const FROM: &str = "Mail from";
const TO: &str = "Mail to";
const TEST: &str = "Test letter";
const RESULTS: &str = "Results";
const LOG: &str = "What the server said";

const OWN: &str = "Own server";
const SECURITIES: [(&str, Security); 4] = [
    ("Automatic", Security::Auto),
    ("TLS", Security::Tls),
    ("STARTTLS", Security::StartTls),
    ("None", Security::None),
];

pub const OPTIONS: [(&str, &str); 2] = [(PROVIDER, OWN), (SECURITY, "Automatic")];
pub const TEXTS: [(&str, &str); 6] = [
    (HOST, ""),
    (PORT, "587"),
    (ACCOUNT, ""),
    (PASSWORD, ""),
    (FROM, ""),
    (TO, ""),
];

/// Seconds between two letters, so that a busy band does not fill the mailbox.
const GAP: f64 = 60.0;
/// So many lines of the talk with the server are kept.
const KEPT: usize = 60;
/// More alarms than these are only counted.
const TOLD: usize = 100;

pub const HELP: &[(&str, &str)] = &[
    (
        PROVIDER,
        "Whose mail account sends the alarms. Most want a password that you make for one app in the settings of your account.",
    ),
    (
        HOST,
        "The name of the server for outgoing mail, such as smtp.example.com. Your provider calls it SMTP server.",
    ),
    (PORT, "Mostly 587 or 465."),
    (
        SECURITY,
        "How the connection is protected. Automatic fits nearly always. Without protection the password only goes to a server on this computer.",
    ),
    (
        ACCOUNT,
        "The name you sign in with, mostly your e-mail address. Empty if the server wants none.",
    ),
    (
        PASSWORD,
        "Kept in a file on this device that only you can read, and sent only to the mail server.",
    ),
    (
        TOKEN,
        "Outlook and some others take an OAuth token instead of a password. The app cannot renew it.",
    ),
    (FROM, "Your own address. Empty means the account."),
    (
        TO,
        "Who gets the alarms. Separate several addresses with commas.",
    ),
    (
        TEST,
        "Sends an e-mail now, to see whether everything is right.",
    ),
    (
        RESULTS,
        "How the last e-mail went. Show has every line of the server, without your password.",
    ),
    (LOG, "What the app and the mail server told each other."),
];

pub const ABOUT: &[(&str, &str)] = &[
    (PROVIDER, "Most want a password made for one app."),
    (
        PASSWORD,
        "Kept on this device, in a file only you can read.",
    ),
    (FROM, "Empty means the account."),
    (TO, "Several with commas between them."),
];

/// Of all the ways of an alarm.
pub fn help() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    OTHERS_HELP.iter().chain(HELP)
}

pub fn about() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    OTHERS_ABOUT.iter().chain(ABOUT)
}

type Sent = (Vec<String>, Result<(), String>);

/// The letters.
#[derive(Default)]
pub struct Post {
    /// Titles and texts that no letter has yet.
    waiting: Vec<(String, String)>,
    /// How many more there were.
    more: usize,
    answer: Option<Inbox<Sent>>,
    /// When the last one was sent.
    last: Option<f64>,
    log: Vec<String>,
    result: Option<Result<f64, String>>,
    shown: bool,
    /// Another time between two letters, for a test.
    #[cfg(test)]
    pub gap: Option<f64>,
}

impl Post {
    pub fn add(&mut self, title: &str, text: &str) {
        match self.waiting.len() < TOLD {
            true => self.waiting.push((title.into(), text.into())),
            false => self.more += 1,
        }
    }

    fn gap(&self) -> f64 {
        #[cfg(test)]
        if let Some(gap) = self.gap {
            return gap;
        }
        GAP
    }

    /// Subject and text of a letter about everything that waits.
    fn take(&mut self) -> Option<(String, String)> {
        let all = std::mem::take(&mut self.waiting);
        let more = std::mem::take(&mut self.more);
        let subject = match &all[..] {
            [] => return None,
            [(title, _)] => t(title.clone()).to_string(),
            _ => t(format!("{} alarms", all.len() + more)).to_string(),
        };
        let lines = all
            .into_iter()
            .map(|(title, text)| t(format!("{title}. {text}")).to_string());
        let mut lines: Vec<_> = lines.collect();
        if more > 0 {
            lines.push(t(format!("And {more} more")).to_string());
        }
        Some((subject, lines.join("\n")))
    }
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        PROVIDER => Some([vec![OWN], presets().map(|p| p.0).to_vec()].concat()),
        SECURITY => Some(SECURITIES.map(|s| s.0).to_vec()),
        _ => None,
    }
}

pub fn items(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    let mut all = vec![("E-mail", Heading), (PROVIDER, Options)];
    if way == OWN {
        all.extend([
            (HOST, Text("smtp.example.com")),
            (PORT, Text("587")),
            (SECURITY, Options),
        ]);
    }
    all.extend([
        (ACCOUNT, Text("you@example.com")),
        (PASSWORD, Text("")),
        (TOKEN, Check),
        (FROM, Text("Like the account")),
        (TO, Text("you@example.com")),
        (
            TEST,
            State(
                |_| String::new(),
                |s| {
                    s.cluster
                        .alerts
                        .telling
                        .post
                        .answer
                        .is_none()
                        .then_some(("Send", Station::test_mail))
                },
            ),
        ),
        (
            RESULTS,
            State(Station::mail_words, |s| {
                let post = &s.cluster.alerts.telling.post;
                let turn: fn(&mut Station) = |s| {
                    let post = &mut s.cluster.alerts.telling.post;
                    post.shown = !post.shown;
                };
                let label = if post.shown { "Hide" } else { "Show" };
                (!post.log.is_empty()).then_some((label, turn))
            }),
        ),
        (LOG, State(Station::mail_log, |_| None)),
    ]);
    all
}

impl Station {
    fn mail_server(&self) -> Result<Server, String> {
        let text = |name| self.text(name).trim().to_string();
        let chosen = self.option(PROVIDER);
        let known = presets().into_iter().find(|p| p.0 == chosen);
        let (host, port, security) = match known {
            Some((_, host, port)) => (host.into(), port, Security::Auto),
            None => {
                let port = text(PORT).parse();
                let port =
                    port.map_err(|_| "The port of the mail server is a number such as 587")?;
                let security = SECURITIES.iter().find(|s| s.0 == self.option(SECURITY));
                (text(HOST), port, security.map_or(Security::Auto, |s| s.1))
            }
        };
        if host.is_empty() {
            return Err("Enter the name of the mail server first".into());
        }
        // Tests reach only this computer.
        if cfg!(test) && host != "127.0.0.1" {
            return Err("There is no mail in a test".into());
        }
        Ok(Server {
            host,
            port,
            security,
            user: text(ACCOUNT),
            password: self.text(PASSWORD).into(),
            token: self.is_on(TOKEN),
        })
    }

    fn mail_letter(&self, subject: String, text: String) -> Result<Letter, String> {
        let from = [FROM, ACCOUNT].map(|n| self.text(n).trim());
        let from = from.into_iter().find(|f| !f.is_empty());
        let from = from.ok_or("Enter your e-mail address first")?;
        let to = self.text(TO).split([',', ';']).map(str::trim);
        let to: Vec<String> = to.filter(|a| !a.is_empty()).map(Into::into).collect();
        if to.is_empty() {
            return Err("Enter who gets the e-mail first".into());
        }
        Ok(Letter {
            from: from.into(),
            to,
            subject,
            text,
        })
    }

    fn post(&mut self) -> &mut Post {
        &mut self.cluster.alerts.telling.post
    }

    fn post_letter(&mut self, subject: String, text: String) {
        let ready = self
            .mail_server()
            .and_then(|server| Ok((server, self.mail_letter(subject, text)?)));
        let (server, letter) = match ready {
            Ok(ready) => ready,
            Err(e) => {
                self.post().result = Some(Err(e.clone()));
                return self.say(format!("No e-mail was sent: {e}"));
            }
        };
        let (sender, inbox) = channel();
        std::thread::spawn(move || {
            let mut log = Vec::new();
            let done = send(&server, &letter, &mut log);
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send((log, done));
        });
        self.post().answer = Some(inbox);
    }

    pub fn test_mail(&mut self) {
        if self.post().answer.is_some() {
            return;
        }
        let text = "This is how Perfect SDR tells you about an alarm.";
        self.post_letter(t("Test of the alarms").into(), t(text).into());
    }

    /// Sends what waits, but no more than one letter in a minute.
    pub(super) fn follow_post(&mut self, now: f64) {
        let post = self.post();
        if let Some((log, done)) = post.answer.as_ref().and_then(|a| a.try_recv().ok()) {
            post.answer = None;
            post.log = log;
            let first = post.log.len().saturating_sub(KEPT);
            post.log.drain(..first);
            post.result = Some(done.clone().map(|()| now));
            match done {
                Ok(()) => self.say("The e-mail is sent"),
                Err(e) => self.complain("alarms", format!("The e-mail was not sent: {e}")),
            }
        }
        let post = self.post();
        let soon = post
            .last
            .is_some_and(|last| (0.0..post.gap()).contains(&(now - last)));
        if post.answer.is_some() || soon {
            return;
        }
        if let Some((subject, text)) = post.take() {
            post.last = Some(now);
            self.post_letter(subject, text);
        }
    }

    fn mail_words(&self) -> String {
        let post = &self.cluster.alerts.telling.post;
        match (&post.answer, &post.result) {
            (Some(_), _) => "Sending".into(),
            (None, None) => "Nothing was sent yet".into(),
            (None, Some(Ok(time))) => format!("Sent at {} UTC", &clock_at(*time)[..5]),
            (None, Some(Err(e))) => e.clone(),
        }
    }

    fn mail_log(&self) -> String {
        let post = &self.cluster.alerts.telling.post;
        match post.shown {
            true => crate::words::raw(post.log.join("\n")).into(),
            false => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_alarms_together() {
        let mut post = Post::default();
        assert_eq!(post.take(), None);
        post.add("Q1ABC on 20 m", "14.025 MHz CW");
        let one = post.take().unwrap();
        assert_eq!(one.0, "Q1ABC on 20 m");
        assert_eq!(one.1, "Q1ABC on 20 m. 14.025 MHz CW");
        for i in 0..TOLD + 5 {
            post.add(&format!("Q{i}ABC"), "x");
        }
        let (subject, text) = post.take().unwrap();
        assert_eq!(subject, format!("{} alarms", TOLD + 5));
        assert_eq!(text.lines().count(), TOLD + 1);
        assert!(text.ends_with("And 5 more"));
        assert_eq!(post.take(), None);
    }
}
