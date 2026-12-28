// SPDX-License-Identifier: MPL-2.0

//! Contacts on their way to other programs, and what the app adds to those that come from there.
//!
//! What is new is seen from the logbook itself, as for the online logs, so it does not matter how a contact got into it.
//! `log_tools.rs` hears the other programs.

use std::net::{IpAddr, SocketAddr};

use perfect_sdr_logbook::link::is_own_address;
use perfect_sdr_logbook::tell::{Change, Form, Sender, Target, Watch, own_id, packet, targets};
use perfect_sdr_logbook::{Activity, Contact as Entry};
use serde_json::{Value, json};

use crate::records::{plural, today};
use crate::station::*;

pub const SENDS: &str = "Send contacts to other programs";
pub const TO: &str = "Addresses for sent contacts";
pub const FORM: &str = "Form of sent contacts";
pub const ADDS: &str = "Add my station to contacts from other programs";
pub const GRID: &str = "Grid of a received contact";
const OF_PROGRAM: &str = "From the program";
const OF_CALLBOOK: &str = "From the callbook";
/// Empty means at all addresses.
pub const LISTEN_AT: &str = "Address to listen at";

pub const TEXTS: [&str; 2] = [TO, LISTEN_AT];
pub const OPTIONS: [(&str, &str); 2] = [(FORM, "N1MM"), (GRID, OF_PROGRAM)];

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        FORM => Some(Form::ALL.map(Form::label).to_vec()),
        GRID => Some(vec![OF_PROGRAM, OF_CALLBOOK]),
        _ => None,
    }
}

/// More changes than this at once are an import, a backup or a change of many. Nobody wants to get these one by one.
const MOST: usize = 25;

/// How long to wait for the callbook, in seconds.
const PATIENT: f64 = 600.0;

/// Programs that only send. All others could take a contact back and send it again.
const ONLY_SEND: [&str; 4] = ["WSJT-X", "JTDX", "MSHV", "JTALERT"];

/// How it goes with one of the addresses.
struct Line {
    target: Target,
    sender: Result<Sender, String>,
    sent: usize,
    /// When something was sent last, and what.
    last: Option<(f64, String)>,
    problem: String,
}

/// A contact that is to get its grid from the callbook, and the one that it has from the program.
struct Awaited {
    id: String,
    call: String,
    grid: String,
    since: f64,
}

#[derive(Default)]
pub struct Forward {
    watch: Watch,
    /// The state of the logbook that was looked at last.
    seen: Option<u64>,
    lines: Vec<Line>,
    /// Why the addresses cannot be used.
    problem: String,
    /// How many contacts were too many the last time.
    left_out: usize,
    awaited: Vec<Awaited>,
}

/// One address, for the screen and for other programs.
pub struct Sent {
    pub to: String,
    pub form: &'static str,
    pub count: usize,
    pub last: Option<(f64, String)>,
    pub problem: String,
}

fn same_computer(one: IpAddr, other: IpAddr) -> bool {
    one == other || is_own_address(one) && is_own_address(other)
}

/// Whether a program that sent this contact must not get it back. Programs send from another port than the one at which
/// they listen, so all that is known is on which computer it runs.
fn is_echo(target: SocketAddr, (from, program): (SocketAddr, &str)) -> bool {
    let program = program.to_uppercase();
    let only_sends = ONLY_SEND.iter().any(|p| program.starts_with(p));
    target == from || !only_sends && same_computer(target.ip(), from.ip())
}

impl Station {
    // Sending

    /// Tells the other programs what has changed in the logbook since the last time. `from` is the program that has just
    /// changed something.
    pub fn forward_contacts(&mut self, from: Option<(SocketAddr, &str)>) {
        if !self.is_on(SENDS) {
            if self.log.forward.seen.is_some() || !self.log.forward.lines.is_empty() {
                let awaited = std::mem::take(&mut self.log.forward.awaited);
                self.log.forward = Forward {
                    awaited,
                    ..Forward::default()
                };
            }
            return;
        }
        self.follow_targets();
        let state = self.records.changes;
        if self.log.forward.seen == Some(state) {
            return;
        }
        // A logbook that cannot be read at the moment is not an empty one.
        let mut watch = std::mem::take(&mut self.log.forward.watch);
        let changes = self.store().map(|store| watch.changes(store.all()));
        self.log.forward.watch = watch;
        let Ok(changes) = changes else {
            return;
        };
        self.log.forward.seen = Some(state);
        if changes.is_empty() {
            return;
        }
        if changes.len() > MOST {
            self.log.forward.left_out = changes.len();
            return;
        }
        self.log.forward.left_out = 0;
        for (id, change) in changes {
            let entry = self.entry(&id).unwrap_or_default();
            self.forward_change(&id, &change, &entry, from);
        }
    }

    fn forward_change(
        &mut self,
        id: &str,
        change: &Change,
        entry: &Entry,
        from: Option<(SocketAddr, &str)>,
    ) {
        let created = format!("{} {}", today(), clock().replace(':', ""));
        let made = (env!("CARGO_PKG_VERSION"), created.as_str());
        let words = match change {
            Change::New => format!("{}, new", entry.get("CALL")),
            Change::Changed(_) => format!("{}, changed", entry.get("CALL")),
            Change::Deleted(old) => format!("{}, deleted", old.call),
        };
        for i in 0..self.log.forward.lines.len() {
            let target = self.log.forward.lines[i].target.clone();
            if self.is_listened_at(target.address)
                || from.is_some_and(|f| is_echo(target.address, f))
            {
                continue;
            }
            let Some(text) = packet(target.form, id, change, entry, made) else {
                continue;
            };
            let line = &mut self.log.forward.lines[i];
            let Ok(sender) = &line.sender else { continue };
            match sender.send(&text) {
                Ok(()) => {
                    line.sent += 1;
                    line.last = Some((now(), words.clone()));
                    line.problem.clear();
                }
                Err(e) => {
                    log::warn!(target: "programs", "{e}");
                    line.problem = e;
                }
            }
        }
    }

    /// Takes over the addresses that were typed, and looks who is not there.
    fn follow_targets(&mut self) {
        for line in &mut self.log.forward.lines {
            if line.sender.as_ref().is_ok_and(Sender::nobody_there) {
                line.problem = format!("No program listens at {}", line.target.address);
            }
        }
        // Not after every letter that is typed.
        if self.editing == Some(TO) {
            return;
        }
        let usual = Form::ALL
            .into_iter()
            .find(|f| f.label() == self.option(FORM));
        let wanted = targets(self.text(TO), usual.unwrap_or(Form::N1mm));
        let forward = &mut self.log.forward;
        let wanted = match wanted {
            Ok(wanted) => {
                forward.problem.clear();
                wanted
            }
            Err(e) => {
                forward.problem = e;
                Vec::new()
            }
        };
        if forward.lines.iter().map(|l| &l.target).eq(&wanted) {
            return;
        }
        let mut before = std::mem::take(&mut forward.lines);
        for target in wanted {
            let line = match before.iter().position(|l| l.target == target) {
                Some(place) => before.swap_remove(place),
                None => Line {
                    sender: Sender::new(target.address),
                    target,
                    sent: 0,
                    last: None,
                    problem: String::new(),
                },
            };
            forward.lines.push(line);
        }
    }

    /// Whether this app itself listens there. It would get its own contacts back.
    fn is_listened_at(&self, address: SocketAddr) -> bool {
        self.log.listens_at(address.port())
            && (is_own_address(address.ip()) || address.ip().is_multicast())
    }

    pub fn sent_contacts(&self) -> Vec<Sent> {
        let sent = |line: &Line| {
            let port = line.target.address.port();
            let problem = match &line.sender {
                Err(e) => e.clone(),
                Ok(_) if self.is_listened_at(line.target.address) => format!(
                    "This app itself listens on port {port}. Choose another port, or take it out of the ports above"
                ),
                Ok(_) => line.problem.clone(),
            };
            Sent {
                to: line.target.address.to_string(),
                form: line.target.form.label(),
                count: line.sent,
                last: line.last.clone(),
                problem,
            }
        };
        self.log.forward.lines.iter().map(sent).collect()
    }

    /// How it goes with sending, without what there is to say about a single address.
    pub fn forward_words(&self) -> String {
        let forward = &self.log.forward;
        if !self.is_on(SENDS) {
            return "Off".into();
        }
        if !forward.problem.is_empty() {
            return forward.problem.clone();
        }
        if forward.lines.is_empty() {
            return "Type an address first, such as 127.0.0.1:12060".into();
        }
        let sends = "Every new contact is sent".to_string();
        match forward.left_out {
            0 => sends,
            count => format!(
                "{sends}. {} at once were too many and were not sent",
                plural(count, "contact")
            ),
        }
    }

    /// For other programs.
    pub fn forward_state(&self) -> Value {
        let one = |s: Sent| {
            let (when, what) = s.last.unzip();
            json!({
                "to": s.to, "form": s.form, "sent": s.count, "last": what,
                "last_utc": when.map(|t| format!("{} {}", date_at(t), clock_at(t))),
                "problem": s.problem,
            })
        };
        let all: Vec<Value> = self.sent_contacts().into_iter().map(one).collect();
        json!({"state": self.forward_words(), "to": all})
    }

    // What is added to received ones

    /// Completes a new contact from another program: with the own station, and with what the callbook knows.
    pub fn complete_received(&mut self, id: &str, entry: &mut Entry) {
        if self.is_on(ADDS) {
            self.add_station(entry);
        }
        let grid = entry.get("GRIDSQUARE").to_string();
        self.complete_entry(id, entry);
        if self.option(GRID) != OF_CALLBOOK || grid.is_empty() {
            return;
        }
        let call = entry.get("CALL").to_string();
        match self.grid_in_callbook(&call) {
            Some(grid) => entry.set("GRIDSQUARE", &grid),
            None => self.log.forward.awaited.push(Awaited {
                id: id.into(),
                call,
                grid,
                since: now(),
            }),
        }
    }

    /// The grid that the callbook has for this callsign, if it was asked already.
    fn grid_in_callbook(&self, call: &str) -> Option<String> {
        if !self.is_on(crate::lookup::ITSELF) {
            return None;
        }
        let mut entry = Entry::default();
        entry.set("CALL", call);
        self.facts_of(call).person?.complete(&mut entry);
        Some(entry.get("GRIDSQUARE").to_string()).filter(|g| !g.is_empty())
    }

    /// Puts in the grids from the callbook, whose answers come later than the contacts.
    pub fn follow_awaited_grids(&mut self) {
        let mut done = Vec::new();
        for awaited in std::mem::take(&mut self.log.forward.awaited) {
            let Some(grid) = self.grid_in_callbook(&awaited.call) else {
                if now() - awaited.since < PATIENT {
                    self.log.forward.awaited.push(awaited);
                }
                continue;
            };
            // What somebody has corrected meanwhile stays.
            let entry = self.entry(&awaited.id);
            let entry = entry.filter(|e| e.get("GRIDSQUARE") == awaited.grid);
            if let Some(mut entry) = entry.filter(|_| grid != awaited.grid) {
                let before = entry.clone();
                entry.set("GRIDSQUARE", &grid);
                entry.compare_with(&before);
                done.push((awaited.id, entry));
            }
        }
        if !done.is_empty()
            && let Err(e) = self.save_entries(done)
        {
            self.complain("programs", e);
        }
    }

    /// Fills in what a contact that is made in this app would have about the own station, as far as it is empty.
    fn add_station(&self, new: &mut Entry) {
        let own = self.new_entry(new.get("CALL"));
        let given = |name: &str| new.get(name).to_uppercase();
        let call = given("STATION_CALLSIGN");
        if !call.is_empty() && call != own.get("STATION_CALLSIGN") {
            return;
        }
        // Whoever is on the way with the other program is not at the place that this app knows.
        let square = |grid: &str| grid.chars().take(4).collect::<String>().to_uppercase();
        let (there, here) = (
            square(&given("MY_GRIDSQUARE")),
            square(own.get("MY_GRIDSQUARE")),
        );
        let elsewhere = !there.is_empty() && there != here;
        let is_reference = |name: &str| {
            let activities = Activity::ALL;
            name.starts_with("MY_SIG") || activities.iter().any(|a| a.fields().1 == name)
        };
        let has_reference = new.fields.keys().any(|name| is_reference(name));
        // The sun of today says nothing about a contact of last week.
        let is_now = new.began().is_some_and(|t| (now() as i64 - t).abs() < 3600);
        let mut more = Vec::new();
        for (name, text) in &own.fields {
            let fits = match name.as_str() {
                "STATION_CALLSIGN" | "OPERATOR" | "OWNER_CALLSIGN" | "TX_PWR" | "MY_RIG"
                | "MY_ANTENNA" => true,
                "SFI" | "A_INDEX" | "K_INDEX" => is_now,
                name if is_reference(name) => !elsewhere && !has_reference,
                name => name.starts_with("MY_") && !elsewhere,
            };
            if fits && new.get(name).is_empty() {
                more.push((name.clone(), text.clone()));
            }
        }
        new.fields.extend(more);
    }

    /// The id that a contact has here. A program that got one from this app knows it by another form of its id.
    pub fn id_of_received(&self, id: String) -> String {
        let own = own_id(&id).filter(|own| self.entry(own).is_some());
        own.filter(|_| self.entry(&id).is_none()).unwrap_or(id)
    }
}

/// Takes over what a program has changed. Programs know frequency and time less exactly, so what differs only by that
/// stays as it is here.
pub fn take_over(entry: &mut Entry, new: Entry) {
    for (name, text) in new.fields {
        let old = entry.get(&name);
        let same = match name.as_str() {
            "FREQ" | "FREQ_RX" => match (old.parse::<f64>(), text.parse::<f64>()) {
                (Ok(old), Ok(new)) => (old - new).abs() < 10.5e-6,
                _ => false,
            },
            "TIME_ON" => !old.is_empty() && text.strip_prefix(old) == Some("00"),
            _ => false,
        };
        if !same {
            entry.set(&name, &text);
        }
    }
}

pub const HELP: &[(&str, &str)] = &[
    (
        SENDS,
        "Tells other programs over UDP about every contact that is new, changed or deleted in this logbook, wherever it was made. Nothing is sent when the app starts, and nothing if more than 25 contacts change at once, as after an import. A contact from another program does not go back to the computer it came from, or it would go round and round; only what WSJT-X, JTDX, MSHV and JTAlert send is passed on there too.",
    ),
    (
        TO,
        "The address and port of each program, with a space between them, such as 127.0.0.1:12060 192.168.1.5:2333. 127.0.0.1 is this computer. Write /ADIF or /N1MM behind one that needs another form than the others. It must not be a port on which this app listens.",
    ),
    (
        FORM,
        "N1MM tells of new, changed and deleted contacts, usually on port 12060. ADIF is a plain text with every field of the contact, usually on port 2333, but only new contacts can be told with it.",
    ),
    (
        ADDS,
        "Fills in what a contact made in this app would have about your station, such as callsign and grid, but only where the other program left it empty. If you were at another place there, nothing about your place is added.",
    ),
    (
        GRID,
        "Many programs only know the first four letters of a grid, but they have it from the station itself. The callbook often knows it better, but only that of the home. Without an answer the grid of the program stays.",
    ),
    (
        LISTEN_AT,
        "Empty means at all addresses of this computer. Type one of them, such as 192.168.1.5, to hear only what is sent to it.",
    ),
];

/// What to set in the other programs: a name and what to do there.
pub const GUIDE: &[(&str, &str)] = &[
    (
        "From WSJT-X, JTDX and MSHV",
        "Settings, Reporting: UDP server 127.0.0.1, port 2237.",
    ),
    (
        "From JTAlert",
        "Settings, Logging, Last QSO API: switch the transmission on and set port 2333. Its choices for HRD do not reach this app. Use either WSJT-X or JTAlert.",
    ),
    (
        "From N1MM",
        "Config, Configure Ports, Broadcast Data: switch on Contacts and set 127.0.0.1:12060.",
    ),
    (
        "To Log4OM",
        "Settings, Software integration, Connections: add an inbound UDP connection of the kind N1MM on port 12060 or ADIF on port 2333. Type the same port here, and take it out of the ports of this app.",
    ),
    (
        "To Ham Radio Deluxe",
        "Logbook, Configure, QSO Forwarding: switch on UDP Receive, with port 12060 for N1MM or 2333 for ADIF. Type the same port here, and take it out of the ports of this app.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_nothing_back() {
        let at = |text: &str| text.parse::<SocketAddr>().unwrap();
        let echo = |target, from, program| is_echo(at(target), (at(from), program));
        assert!(echo("127.0.0.1:12060", "127.0.0.1:50000", "Log4OM"));
        assert!(echo("192.0.2.5:2333", "192.0.2.5:50000", "ADIF"));
        assert!(!echo("192.0.2.6:2333", "192.0.2.5:50000", "ADIF"));
        assert!(!echo("127.0.0.1:2333", "192.0.2.5:50000", "N1MM"));
        // These take no contacts, unless the address is their own.
        assert!(!echo("127.0.0.1:2333", "127.0.0.1:50000", "WSJT-X"));
        assert!(!echo("127.0.0.1:2333", "127.0.0.1:50000", "JTAlertX"));
        assert!(echo("127.0.0.1:50000", "127.0.0.1:50000", "WSJT-X"));
    }

    #[test]
    fn keeps_what_is_more_exact() {
        let entry = |fields: &[(&str, &str)]| {
            let mut entry = Entry::default();
            for (name, text) in fields {
                entry.set(name, text);
            }
            entry
        };
        let old = [("FREQ", "14.074123"), ("TIME_ON", "2146"), ("NAME", "Eva")];
        let mut same = entry(&old);
        take_over(
            &mut same,
            entry(&[("FREQ", "14.07412"), ("TIME_ON", "214600")]),
        );
        assert_eq!(same, entry(&old));
        let new = [("FREQ", "14.0742"), ("TIME_ON", "214630"), ("NAME", "Ada")];
        take_over(&mut same, entry(&new));
        assert_eq!(same, entry(&new));
    }
}
