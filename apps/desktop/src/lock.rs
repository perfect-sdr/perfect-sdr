// SPDX-License-Identifier: MPL-2.0

//! Locks the whole program with a password, so that nobody else uses the station while its owner is away.
//!
//! Receiving and recording go on. What is being sent ends, and transmitting is not allowed any more. The switches that lock
//! a frequency are something else and stay as they are.
//!
//! Only a slow hash of the password is kept, in a file of its own beside the settings, together with the word that says
//! whether the program was locked: closing and opening it does not open the lock. This keeps people away from the window. It
//! does not protect the files of the computer: whoever can put a file into the folder for documents can open the lock, which
//! is also the way back for somebody who forgot the password.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui::{Context, Div, KeyDownEvent, Pixels, Point, Role, Stateful, Window, div, px, rgb};
use ring::pbkdf2;
use serde_json::{Value, json};

use crate::dialogs::Item;
use crate::phone::is_phone;
use crate::reader;
use crate::station::*;
use crate::tablet::{fits_ipad, is_tablet};
use crate::theme::*;
use crate::words::prelude::*;
use crate::{config, files, transceiver};

/// The page of the settings.
pub const PAGE: &str = "Program lock";
pub const OLD: &str = "Present lock password";
pub const NEW: &str = "New lock password";
pub const AGAIN: &str = "New lock password again";
/// Where the password is typed to open the lock.
pub const UNLOCK: &str = "Lock password";
/// They are never shown, kept or told to other programs.
pub const FIELDS: [&str; 4] = [OLD, NEW, AGAIN, UNLOCK];

/// Whether other programs may go on while it is locked.
pub const PROGRAMS: &str = "Other programs while locked";
pub const IDLE: &str = "Lock without use after";
pub const TIMES: &[&str] = &[
    "Never", "1 min", "5 min", "10 min", "15 min", "30 min", "60 min",
];
pub const OPTIONS: [(&str, &str); 1] = [(IDLE, TIMES[0])];
pub const KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd Shift L"
} else {
    "Ctrl Shift L"
};

pub const HELP: &[(&str, &str)] = &[
    (
        "Lock the program",
        "Covers the window until the password is typed. Receiving and recording go on, and planned things still happen. What you are sending \
         ends, and transmitting is not allowed any more until you allow it again. Another device that you allowed to transmit through this one keeps that.",
    ),
    (
        OLD,
        "Only needed to change or remove a password that is set already.",
    ),
    (
        NEW,
        "At least four letters or digits. The app keeps no copy of it, only a number worked out from it. Leave both fields empty to remove it.",
    ),
    (
        AGAIN,
        "The same once more, so that no mistake locks you out.",
    ),
    (
        IDLE,
        "Locks by itself when nobody has touched the mouse, the keys or the screen for so long. Not while something is sent.",
    ),
    (
        PROGRAMS,
        "Lets programs that control the app or the transceiver through it go on while it is locked. Without it they can change nothing until it is open. What you share with others goes on.",
    ),
];

/// How often the hash is worked out one after the other. Slow for somebody who tries many passwords.
const ROUNDS: u32 = if cfg!(test) { 1_000 } else { 600_000 };
const KIND: &str = "pbkdf2-sha256";
const SHORTEST: usize = 4;
/// So many wrong ones are free. After that each one makes the wait longer.
const FREE: u32 = 3;
const LONGEST_WAIT: u64 = 300;
/// The file that opens the lock without the password.
const WAY_BACK: &str = "unlock.txt";

/// A password as it is kept.
#[derive(Clone, Debug, PartialEq)]
struct Secret {
    rounds: NonZeroU32,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

impl Secret {
    fn new(password: &str) -> Result<Self, String> {
        let salt: [u8; 16] = ring::rand::generate(&ring::rand::SystemRandom::new())
            .map_err(|_| "This computer gives no random numbers")?
            .expose();
        let rounds = NonZeroU32::new(ROUNDS).unwrap_or(NonZeroU32::MIN);
        let mut hash = [0; 32];
        let way = pbkdf2::PBKDF2_HMAC_SHA256;
        pbkdf2::derive(way, rounds, &salt, password.as_bytes(), &mut hash);
        Ok(Self {
            rounds,
            salt: salt.to_vec(),
            hash: hash.to_vec(),
        })
    }

    fn fits(&self, password: &str) -> bool {
        let way = pbkdf2::PBKDF2_HMAC_SHA256;
        pbkdf2::verify(
            way,
            self.rounds,
            &self.salt,
            password.as_bytes(),
            &self.hash,
        )
        .is_ok()
    }

    fn write(&self) -> String {
        let (salt, hash) = (STANDARD.encode(&self.salt), STANDARD.encode(&self.hash));
        format!("{KIND} {} {salt} {hash}", self.rounds)
    }

    fn read(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let &[KIND, rounds, salt, hash] = &parts[..] else {
            return None;
        };
        let secret = Self {
            rounds: rounds.parse().ok()?,
            salt: STANDARD.decode(salt).ok()?,
            hash: STANDARD.decode(hash).ok()?,
        };
        // One with fewer letters would be easy to guess, one with more rounds would stop the app.
        let sound = secret.salt.len() >= 8 && secret.hash.len() == 32;
        (sound && secret.rounds.get() <= 10_000_000).then_some(secret)
    }
}

pub struct Lock {
    secret: Option<Secret>,
    on: bool,
    begun: bool,
    /// When somebody touched the app last, and where the mouse was.
    used: Instant,
    mouse: Point<Pixels>,
    /// Wrong passwords one after the other, and until when nothing is looked at.
    wrong: u32,
    wait: Option<Instant>,
    /// Said on the lock.
    words: String,
    /// The way back is shown.
    forgot: bool,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            secret: None,
            on: false,
            begun: false,
            used: Instant::now(),
            mouse: Point::default(),
            wrong: 0,
            wait: None,
            words: String::new(),
            forgot: false,
        }
    }
}

impl Lock {
    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn has_password(&self) -> bool {
        self.secret.is_some()
    }

    /// Somebody uses the app.
    pub fn touched(&mut self) {
        self.used = Instant::now();
    }

    #[cfg(test)]
    pub fn unused_for(&mut self, time: Duration) {
        self.used = Instant::now().checked_sub(time).unwrap();
    }
}

fn file() -> Option<PathBuf> {
    Some(config::folder()?.join("lock.txt"))
}

/// The file for somebody who forgot the password.
pub fn way_back() -> Option<PathBuf> {
    let folder = files::folder(files::Folder::Documents).ok()?;
    Some(folder.join(WAY_BACK))
}

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    FIELDS.into_iter().map(|f| (f, String::new()))
}

/// The page of the settings.
pub fn settings() -> Vec<(&'static str, Item)> {
    vec![
        (
            "Lock the program",
            Item::State(
                |s| match s.lock.has_password() {
                    true => format!("A password is set. {KEYS}"),
                    false => "Choose a password first".into(),
                },
                |s| {
                    let has = s.lock.has_password();
                    has.then_some(("Lock", Station::lock_program as fn(&mut Station)))
                },
            ),
        ),
        (IDLE, Item::Options),
        (PROGRAMS, Item::Check),
        ("Password", Item::Heading),
        (OLD, Item::Text("")),
        (NEW, Item::Text("")),
        (AGAIN, Item::Text("")),
        (
            "Keep this password",
            Item::State(
                |s| match s.lock.has_password() {
                    true => "Leave the new one empty to remove it".into(),
                    false => "There is none yet".into(),
                },
                |_| Some(("Save", Station::save_lock_password)),
            ),
        ),
        (
            "If you forget it",
            Item::State(|_| way_back_words(), |_| None),
        ),
    ]
}

fn way_back_words() -> String {
    if cfg!(target_os = "android") {
        return "Only deleting the data of the app in the settings of the device helps then, with everything that is not synced".into();
    }
    match way_back() {
        Some(path) => files::short(&format!("Make an empty file {}", path.display())),
        None => "Delete the file lock.txt in the folder of the settings".into(),
    }
}

impl Station {
    fn open_lock(&mut self) {
        if std::mem::replace(&mut self.lock.begun, true) {
            return;
        }
        let text = file().and_then(|path| std::fs::read_to_string(path).ok());
        let Some(text) = text else { return };
        self.lock.secret = text.lines().find_map(Secret::read);
        self.lock.on = self.lock.secret.is_some() && text.lines().any(|l| l == "locked");
        if self.lock.on {
            self.editing = Some(UNLOCK);
        }
    }

    fn keep_lock(&mut self) -> Result<(), String> {
        let path = file().ok_or("There is no home folder")?;
        let Some(secret) = &self.lock.secret else {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("Cannot delete {}: {e}", path.display()))
                }
                _ => Ok(()),
            };
        };
        let state = if self.lock.on { "locked" } else { "open" };
        let text = format!("{}\n{state}\n", secret.write());
        perfect_sdr_logbook::write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))
    }

    /// Enter in one of the fields.
    pub fn lock_typed(&mut self, field: &'static str) {
        match field {
            UNLOCK => self.unlock(),
            OLD => self.edit(NEW),
            NEW => self.edit(AGAIN),
            _ => self.save_lock_password(),
        }
    }

    /// Sets, changes or removes the password, as the fields say.
    pub fn save_lock_password(&mut self) {
        let result = self.changed_password();
        // What was right or wrong, it does not stay in a field.
        if result.is_ok() {
            for field in FIELDS {
                self.texts.insert(field, String::new());
            }
        }
        self.tell(result);
    }

    fn changed_password(&mut self) -> Result<String, String> {
        self.open_lock();
        if self.remote {
            return Err("Only the person can change the password, in the app".into());
        }
        if let Some(secret) = &self.lock.secret {
            if self.lock.wait.is_some_and(|until| Instant::now() < until) {
                return Err("Too many wrong passwords. Wait a little".into());
            }
            if !secret.fits(self.text(OLD)) {
                self.count_wrong();
                return Err("The present password is wrong".into());
            }
        }
        let new = self.text(NEW).to_string();
        if new != self.text(AGAIN) {
            return Err("The two new passwords are not the same".into());
        }
        let before = self.lock.secret.clone();
        let words = match new.is_empty() {
            true if before.is_none() => return Err("Type a new password twice".into()),
            true => {
                self.lock.secret = None;
                "The lock has no password any more"
            }
            false if new.chars().count() < SHORTEST => {
                return Err(format!("At least {SHORTEST} letters or digits"));
            }
            false => {
                self.lock.secret = Some(Secret::new(&new)?);
                "The password is set"
            }
        };
        if let Err(e) = self.keep_lock() {
            self.lock.secret = before;
            return Err(e);
        }
        (self.lock.wrong, self.lock.wait) = (0, None);
        Ok(words.into())
    }

    /// Covers the window. Without a password it shows where to choose one.
    pub fn lock_program(&mut self) {
        self.open_lock();
        if self.lock.on {
            return;
        }
        if !self.lock.has_password() {
            self.open_settings(PAGE);
            return self.say("Choose a password for the lock first");
        }
        // One from the last time would open it at once.
        if let Some(path) = way_back().filter(|p| p.exists())
            && let Err(e) = std::fs::remove_file(&path)
        {
            return self.complain("lock", format!("Cannot delete {}: {e}", path.display()));
        }
        self.end_transmitting();
        self.lock.on = true;
        self.lock.words.clear();
        self.lock.forgot = false;
        self.texts.insert(UNLOCK, String::new());
        self.close_all_over();
        self.edit(UNLOCK);
        self.notice = None;
        if let Err(e) = self.keep_lock() {
            self.complain("lock", e);
        }
    }

    /// Ends what is being sent, in every way there is, and takes back that it is allowed.
    fn end_transmitting(&mut self) {
        self.end_talk();
        self.stop_tools();
        self.stop_macro();
        self.stop_ft8();
        self.stop_outgoing();
        self.stop_sending();
        self.stop_over();
        self.allow_air(false);
        if self.is_on(transceiver::send::ALLOWED) {
            self.toggle(transceiver::send::ALLOWED);
        }
    }

    /// Nothing lies over the lock, and nothing opens behind it.
    fn close_all_over(&mut self) {
        (self.menu, self.popup, self.hint, self.dialog) = (None, None, None, None);
        self.search.close();
        self.question = None;
        self.dragging = None;
    }

    fn count_wrong(&mut self) {
        self.lock.wrong += 1;
        if self.lock.wrong >= FREE {
            let doubled = 5_u64 << (self.lock.wrong - FREE).min(8);
            let wait = Duration::from_secs(doubled.min(LONGEST_WAIT));
            self.lock.wait = Some(Instant::now() + wait);
        }
    }

    /// Opens the lock if the typed password is right.
    pub fn unlock(&mut self) {
        let typed = std::mem::take(self.texts.entry(UNLOCK).or_default());
        if !self.lock.on || self.remote || typed.is_empty() {
            return;
        }
        if let Some(until) = self.lock.wait {
            let left = until.saturating_duration_since(Instant::now()).as_secs();
            if left > 0 {
                self.lock.words = format!("Too many wrong passwords. Wait {left} s");
                return;
            }
        }
        if !self.lock.secret.as_ref().is_some_and(|s| s.fits(&typed)) {
            self.count_wrong();
            self.lock.words = "This password is wrong".into();
            log::warn!(target: "lock", "A wrong password was typed");
            return;
        }
        self.open_up();
    }

    fn open_up(&mut self) {
        self.lock.on = false;
        (self.lock.wrong, self.lock.wait) = (0, None);
        self.lock.words.clear();
        self.lock.touched();
        self.editing = None;
        if let Err(e) = self.keep_lock() {
            self.complain("lock", e);
        }
    }

    pub fn follow_lock(&mut self) {
        self.open_lock();
        if !self.ticks.is_multiple_of(40) {
            return;
        }
        if self.lock.on {
            if let Some(path) = way_back().filter(|p| p.is_file())
                && std::fs::remove_file(&path).is_ok()
            {
                log::warn!(target: "lock", "The lock was opened with the file {WAY_BACK}");
                self.lock.secret = None;
                self.open_up();
                self.say("The lock is open and has no password any more");
            }
            return;
        }
        // Somebody who talks for a long time is there.
        if self.is_transmitting() {
            self.lock.touched();
        }
        let time = self.option(IDLE).split(' ').next();
        let minutes = time.and_then(|t| t.parse::<u64>().ok());
        if let Some(minutes) = minutes
            && self.lock.has_password()
            && self.lock.used.elapsed() >= Duration::from_secs(minutes * 60)
        {
            self.lock_program();
        }
    }

    /// Notes that somebody moves the mouse, and says whether the lock is over the window.
    pub fn is_locked_window(&mut self, window: &Window) -> bool {
        let mouse = window.mouse_position();
        if self.lock.mouse != mouse {
            self.lock.mouse = mouse;
            self.lock.touched();
        }
        self.lock.on
    }

    /// The keys of the lock. Returns whether nothing else may have this one.
    pub fn lock_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        self.lock.touched();
        let key = &event.keystroke;
        if !self.lock.on {
            let locks = key.modifiers.secondary(cx)
                && key.modifiers.shift
                && key.key.eq_ignore_ascii_case("l");
            if locks {
                self.lock_program();
            }
            return locks;
        }
        if self.remote {
            return true;
        }
        self.editing = Some(UNLOCK);
        match key.key.as_str() {
            "enter" => self.unlock(),
            "escape" => _ = self.texts.insert(UNLOCK, String::new()),
            "tab" => {}
            _ => self.edit_key(UNLOCK, event, cx),
        }
        self.editing = Some(UNLOCK).filter(|_| self.lock.on);
        true
    }

    /// Why other programs get no answer, if they get none.
    pub fn refuses_programs(&self) -> Option<&'static str> {
        (self.lock.on && !self.is_on(PROGRAMS))
            .then_some("The program is locked. Only the person can open it, with the password")
    }

    /// Everything of the main window while it is locked.
    pub fn locked_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        self.close_all_over();
        let size = window.viewport_size();
        let insets = window.insets().safe_area;
        (self.phone.on, self.tablet.on) = (is_phone(size), is_tablet(size));
        set_phone(self.phone.on);
        set_tablet(self.tablet.on);
        set_desk(!fits_ipad());
        self.window = (
            f32::from(size.width),
            f32::from(size.height - insets.top - insets.bottom),
        );
        self.take_picture(None);
        self.note_main_window(window, cx);
        reader::begin(window, cx);
        let focus = self.focus.clone();
        self.follow_focus(&focus, 0, window, cx);
        let still = [
            self.radios.iter().any(|r| r.running).then_some("Receiving"),
            self.recording
                .iter()
                .any(Option::is_some)
                .then_some("Recording"),
        ];
        let still: Vec<&str> = still.into_iter().flatten().collect();
        let still = match still.is_empty() {
            true => "Nothing is received".into(),
            false => format!("{} goes on", still.join(", ")),
        };
        let forgot = self.lock.forgot.then(way_back_words);
        let words = self.lock.words.clone();
        let content = column()
            .w_full()
            .max_w(px(360.0))
            .px(px(20.0))
            .gap(px(12.0))
            .child(
                bold("The program is locked")
                    .text_size(px(20.0))
                    .line_height(px(28.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(dim(format!("{} UTC \u{b7} {still}", &clock()[..5])))
            .child(self.field(UNLOCK, "Password", cx))
            .when(!words.is_empty(), |d| {
                d.child(
                    div()
                        .id("lock words")
                        .text_color(rgb(hue().transmit_text))
                        .announced(words.clone())
                        .silent(words),
                )
            })
            .child(
                row()
                    .gap(px(10.0))
                    .child(button("unlock", "Unlock", MAIN).on_click(Self::act(cx, |s| {
                        s.unlock();
                        s.editing = Some(UNLOCK).filter(|_| s.lock.on);
                    })))
                    .child(
                        button("forgot", "Forgot the password", false).on_click(Self::act(
                            cx,
                            |s| s.lock.forgot = !s.lock.forgot,
                        )),
                    ),
            )
            .children(forgot.map(|way| {
                dim(format!("{way}. The lock then opens within a second and has no password any more. Nothing else is lost."))
            }));
        div()
            .id("locked")
            .part(Role::Group, "Perfect SDR")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let focus = this.focus.clone();
                if !this.steer(&focus, event, window, cx) {
                    this.lock_key(event, cx);
                    cx.notify();
                    if cfg!(target_os = "android") {
                        cx.stop_propagation();
                    }
                }
            }))
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(rgb(hue().background))
            .text_color(rgb(hue().text))
            .font_family(theme().font.clone())
            .text_size(px(normal()))
            .line_height(px(if touch() { 20.0 } else { 18.0 }))
            .child(self.touches(cx))
            .pt(insets.top)
            .pb(insets.bottom.max(window.insets().ime.bottom))
            .child(content)
            .children(
                crate::screen::behind_system_bars(insets.top, insets.bottom)
                    .into_iter()
                    .flatten(),
            )
    }

    /// For other programs.
    pub fn lock_state(&self) -> Value {
        json!({
            "locked": self.lock.on,
            "password_is_set": self.lock.has_password(),
            "locks_after": self.option(IDLE),
            "other_programs_while_locked": self.is_on(PROGRAMS),
        })
    }
}

/// A window with a part of the app while it is locked.
pub fn covered() -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(hue().background))
        .text_color(rgb(hue().text_dim))
        .font_family(theme().font.clone())
        .child("The program is locked")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_a_hash_with_salt() {
        let secret = Secret::new("open sesame").unwrap();
        assert!(secret.fits("open sesame") && !secret.fits("open sesame ") && !secret.fits(""));
        let line = secret.write();
        assert!(!line.contains("sesame"), "{line}");
        assert_eq!(Secret::read(&line), Some(secret.clone()));
        // The same password looks different every time.
        assert_ne!(Secret::new("open sesame").unwrap().hash, secret.hash);
        for wrong in [
            "",
            "locked",
            "pbkdf2-sha256 0 AAAAAAAAAAAAAAAA AAAA",
            "md5 1000 AAAAAAAAAAAAAAAA AAAA",
            &line.replace(" 1000 ", " 4000000000 "),
        ] {
            assert_eq!(Secret::read(wrong), None, "{wrong}");
        }
    }
}
