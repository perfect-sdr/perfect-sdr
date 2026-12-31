// SPDX-License-Identifier: MPL-2.0

//! The lists of the screen "Online logs": what is not at a service yet, what it did not want, what is only there, what
//! was deleted here, what is confirmed, and what was done when.

use perfect_sdr_logbook::new_id;

use super::*;
use crate::phone::log::joined;
use crate::records::Ask;
use crate::words::raw;

/// Which list the screen shows.
pub const LIST: &str = "Online log list";
pub const NOT_THERE: &str = "Not there yet";
pub const REFUSED: &str = "Refused";
pub const ONLY_THERE: &str = "Only there";
pub const DELETED: &str = "Deleted here";
pub const CONFIRMED: &str = "Confirmed";
pub const HISTORY: &str = "History";
pub const TQSL_SAYS: &str = "TQSL says";
pub const ALL: &[&str] = &[
    NOT_THERE, REFUSED, ONLY_THERE, DELETED, CONFIRMED, HISTORY, TQSL_SAYS,
];
/// Nobody reads more on a screen, and every line has to be made each time.
const SHOWN: usize = 500;

/// The lists that make sense for a service.
pub fn of(service: Service) -> impl Iterator<Item = &'static str> {
    ALL.iter().copied().filter(move |list| match *list {
        NOT_THERE | REFUSED => service.can_send(),
        ONLY_THERE => service.can_confirm() || service.can_give(),
        DELETED => service.can_remove(),
        CONFIRMED => service.can_confirm(),
        TQSL_SAYS => service == Service::Lotw && service.can_send(),
        _ => true,
    })
}

/// What the person can do with one line.
#[derive(Clone, PartialEq, Debug)]
pub enum Do {
    Send(String),
    /// It never goes to this service.
    KeepHere(String),
    Add(usize),
    RemoveThere(String),
    /// It stays there, and nobody asks again.
    KeepThere(String),
    Card(String),
}

impl Do {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Send(_) => "Send",
            Self::KeepHere(_) => "Do not send",
            Self::Add(_) => "Add",
            Self::RemoveThere(_) => "Delete there",
            Self::KeepThere(_) => "Leave it there",
            Self::Card(_) => "Show card",
        }
    }
}

pub struct Line {
    /// The callsign, or for [`HISTORY`] and [`TQSL_SAYS`] a sentence.
    pub name: String,
    /// Whether the name is no text of the app, so that nobody translates it.
    pub is_foreign: bool,
    pub about: String,
    /// The reason, or how far it is.
    pub note: String,
    pub deeds: Vec<Do>,
    /// The contact in the logbook.
    pub contact: Option<String>,
}

impl Line {
    pub fn shown_name(&self) -> String {
        match self.is_foreign {
            true => raw(&self.name).to_string(),
            false => self.name.clone(),
        }
    }
}

/// Where a service stands, for the list of all of them.
pub struct Standing {
    pub service: Service,
    pub set_up: bool,
    pub words: String,
    pub trouble: bool,
}

/// What a question in the middle of the window is about.
#[derive(Clone, PartialEq)]
pub enum Question {
    /// Many contacts to one service.
    Send(Service, String),
    /// Contacts that are gone here.
    Remove(Service, String),
}

/// What the services need to delete a contact.
pub(super) fn brief(entry: &Entry) -> Option<Box<Entry>> {
    let mut services = Service::ALL.into_iter().filter(|s| s.can_remove());
    let was_sent =
        services.any(|s| matches!(upload::state(s, entry), State::There | State::Changed));
    was_sent.then(|| {
        let needed = [
            "CALL",
            "QSO_DATE",
            "TIME_ON",
            "BAND",
            "FREQ",
            "MODE",
            "SUBMODE",
            "STATION_CALLSIGN",
        ];
        let mut brief = entry.clone();
        brief.fields.retain(|name, _| {
            needed.contains(&name.as_str()) || name.starts_with("APP_PERFECTSDR_ONLINE_")
        });
        Box::new(brief)
    })
}

fn title_of(contact: &Entry) -> String {
    contact.get("CALL").to_string()
}

fn about(contact: &Entry) -> String {
    let mode = contact.mode();
    joined([
        contact.date(),
        contact.time(),
        contact.get("BAND").to_string(),
        mode.to_string(),
    ])
}

fn same(a: &Entry, b: &Entry) -> bool {
    ["CALL", "QSO_DATE", "TIME_ON", "BAND", "MODE"]
        .iter()
        .all(|name| a.get(name).eq_ignore_ascii_case(b.get(name)))
}

impl OnlineLogs {
    /// Remembers contacts that were sent and are not in the logbook any more.
    pub(super) fn note_gone(&mut self, before: &[Row]) {
        let there: BTreeSet<&str> = self.rows.iter().map(|r| r.id.as_str()).collect();
        for access in &mut self.all {
            let count = access.gone.len();
            // It can come back, from another device or with a backup.
            access.gone.retain(|id, _| !there.contains(id.as_str()));
            access.removing.retain(|id| access.gone.contains_key(id));
            let mut changed = count != access.gone.len();
            // An empty logbook is more likely one that cannot be read.
            if access.service.can_remove() && !there.is_empty() {
                for row in before.iter().filter(|r| r.call == access.account.call) {
                    let state = row.states[at(access.service)];
                    if matches!(state, State::There | State::Changed)
                        && !there.contains(row.id.as_str())
                        && let Some(brief) = &row.brief
                    {
                        access.gone.insert(row.id.clone(), (**brief).clone());
                        changed = true;
                    }
                }
            }
            self.unsaved |= changed;
        }
    }
}

impl Station {
    pub(super) fn note_online(&mut self, service: Service, call: &str, words: &str) {
        if let Some(access) = self.online.get_mut(service, call) {
            access.note(words.into());
            self.online.unsaved = true;
        }
    }

    // Deleting there

    /// Starts deleting at a service. `i` is the place of its access.
    pub(super) fn start_removing(&mut self, i: usize, account: Account) {
        let access = &self.online.all[i];
        let service = access.service;
        let item = |id: &String| {
            let contact = access.gone.get(id)?.clone();
            Some(Upload {
                id: id.clone(),
                contact,
            })
        };
        let items = access.removing.iter().filter_map(item).collect();
        self.start_job(
            Kind::Remove,
            service,
            account,
            items,
            move |web, account, items, tell, wanted| {
                let mut each = |id: &str, answer| {
                    tell.send(News::Told(id.into(), answer)).is_ok()
                        && wanted.load(Ordering::Relaxed)
                };
                let end = upload::remove(&web, service, &account, &items, &mut each);
                let _ = tell.send(News::Sent(end, String::new()));
            },
        );
    }

    /// Gives back 1 if the contact is gone there now.
    pub(super) fn note_removed(
        &mut self,
        service: Service,
        call: &str,
        id: &str,
        answer: Answer,
    ) -> usize {
        self.online.unsaved = true;
        let Some(access) = self.online.get_mut(service, call) else {
            return 0;
        };
        access.removing.remove(id);
        match answer {
            Answer::Refused(why) => {
                let call = access.gone.get(id).map(|c| c.get("CALL").to_string());
                let call = call.unwrap_or_default();
                access.note(format!("{call} is still there: {why}"));
                0
            }
            _ => {
                access.gone.remove(id);
                1
            }
        }
    }

    /// Deletes contacts at a service that were deleted here before. Without ids all of them.
    pub fn remove_online(
        &mut self,
        service: Service,
        call: &str,
        ids: Option<&[String]>,
    ) -> Result<usize, String> {
        if self.is_test(service) {
            return Err("Turn off the test account first".into());
        }
        let access = self.online_access(service, call)?;
        access.account.can_send(service)?;
        let wanted = |id: &&String| ids.is_none_or(|ids| ids.contains(id));
        let ids: BTreeSet<String> = access.gone.keys().filter(wanted).cloned().collect();
        if ids.is_empty() {
            return Err("Nothing that was deleted here is there".into());
        }
        let count = ids.len();
        access.sending.end();
        access.removing.extend(ids);
        self.follow_online_logs();
        Ok(count)
    }

    /// Leaves contacts at a service that are deleted here. Without ids all of them.
    pub fn leave_online(
        &mut self,
        service: Service,
        call: &str,
        ids: Option<&[String]>,
    ) -> Result<(), String> {
        let access = self.online_access(service, call)?;
        access
            .gone
            .retain(|id, _| ids.is_some_and(|ids| !ids.contains(id)));
        self.online.unsaved = true;
        self.follow_online_logs();
        Ok(())
    }

    // What the services have

    /// Notes in the contacts what was confirmed. `is_all` says that `found` is all the service has, confirmed or not.
    pub(super) fn note_confirmed(
        &mut self,
        service: Service,
        call: &str,
        found: Confirmed,
        is_all: bool,
        changed: &mut HashMap<String, Entry>,
        today: &str,
    ) -> String {
        let first = self.first_callsign();
        let own = |e: &(&str, Entry)| made_as(&e.1, &first) == call;
        let entries: Vec<(&str, Entry)> = self.records.entries().filter(own).collect();
        let index = upload::Index::new(entries.iter().map(|(id, e)| (*id, e)));
        let by_id: HashMap<&str, &Entry> = entries.iter().map(|(id, e)| (*id, e)).collect();
        let mut new = BTreeSet::new();
        let mut loose: Vec<Loose> = Vec::new();
        for report in &found.contacts {
            let Some(id) = index.find(report) else {
                let why = match index.nearest(report) {
                    Some((_, why)) => why,
                    None => "There is no such contact in your logbook".into(),
                };
                let contact = report.clone();
                loose.push(Loose { contact, why });
                continue;
            };
            let mut entry = match changed.get(id) {
                Some(entry) => entry.clone(),
                None => by_id[id].clone(),
            };
            let before = entry.clone();
            // The inbox of eQSL has cards from others, which say nothing about what was sent.
            if is_all
                && service != Service::Eqsl
                && upload::state(service, &entry) == State::Missing
            {
                let sent = entry.clone();
                let number = report.get("APP_QRZLOG_LOGID");
                upload::note_sent(service, &mut entry, &sent, number, today);
            }
            if says_confirmed(service, report, is_all)
                && upload::confirm(service, &mut entry, report, today)
            {
                new.insert(id.to_string());
            }
            if entry != before {
                changed.insert(id.into(), entry);
            }
        }
        let unknown = loose.len();
        if let Some(access) = self.online.get_mut(service, call) {
            if !is_all {
                access.fetched_to = found.next;
                access.fetched_at = Some(now());
            }
            access.brought = Some((new.len(), unknown));
            // What came before stays, unless it is in the logbook by now or came again.
            if !is_all {
                let old = std::mem::take(&mut access.loose).into_iter();
                let is_new = |l: &Loose| !loose.iter().any(|n| same(&n.contact, &l.contact));
                let old = old.filter(|l| index.find(&l.contact).is_none() && is_new(l));
                let old: Vec<Loose> = old.collect();
                loose.extend(old);
            }
            loose.sort_by_key(|l| std::cmp::Reverse(upload::minutes(&l.contact)));
            loose.truncate(MOST_LOOSE);
            access.loose = loose;
            self.online.unsaved = true;
        }
        self.online.fetched = Some((service, found.contacts));
        let new = count(new.len(), "new confirmation");
        match unknown {
            0 => format!("{new} from {}", service.label()),
            n => format!("{new} from {}, {n} not in your logbook", service.label()),
        }
    }

    /// Adds contacts to the logbook that are only at the service. Without a number all of them.
    pub fn add_from_online(
        &mut self,
        service: Service,
        call: &str,
        only: Option<usize>,
    ) -> Result<String, String> {
        let access = self.online_access(service, call)?;
        let chosen: Vec<Loose> = match only {
            None => access.loose.clone(),
            Some(i) => access.loose.get(i).cloned().into_iter().collect(),
        };
        if chosen.is_empty() {
            return Err("There is nothing to add".into());
        }
        let today = date().replace('-', "");
        let (mut added, mut bad) = (Vec::new(), 0);
        let mut done = Vec::new();
        for one in chosen {
            let entry = from_service(service, call, &one.contact, &today);
            match entry.check() {
                Ok(()) => {
                    added.push((new_id(), entry));
                    done.push(one);
                }
                Err(_) => bad += 1,
            }
        }
        let mut words = format!("{} added", count(added.len(), "contact"));
        if bad > 0 {
            words += &format!(", {bad} cannot be read");
        }
        self.save_entries(added)?;
        let access = self.online_access(service, call)?;
        access.loose.retain(|l| !done.contains(l));
        access.note(words.clone());
        self.online.unsaved = true;
        Ok(words)
    }

    /// Marks a contact as one that never goes to this service.
    pub fn keep_from_online(&mut self, service: Service, id: &str) -> Result<(), String> {
        let mut entry = self.entry(id).ok_or("The contact is gone")?;
        upload::keep_from(service, &mut entry);
        self.save_entries(vec![(id.into(), entry)])?;
        self.follow_online_logs();
        Ok(())
    }

    // The screen

    pub fn online_service(&self) -> Service {
        self.shown_service().0
    }

    pub(crate) fn has_online_account(&self) -> bool {
        self.shown_service().1.is_some()
    }

    /// Keep the same readiness and confirmation checks as the individual lists.
    pub(crate) fn online_transfers(&self) -> Vec<crate::dialogs::Deed> {
        let service = self.online_service();
        let mut actions = Vec::new();
        if service.can_send() {
            actions.extend(self.unsent_deed());
        }
        if service.can_confirm() && self.can_fetch() {
            actions.push(("Fetch now", |s| s.press_fetch(Want::New)));
        }
        actions
    }

    pub(crate) fn last_online_event(&self) -> Option<(String, String)> {
        let (time, words) = self.shown_service().1?.history.first()?;
        Some((
            format!("{} {} UTC", date_at(*time), &clock_at(*time)[..5]),
            words.clone(),
        ))
    }

    /// The list on the screen, or the first one if the service has none like it.
    pub fn online_list(&self) -> &'static str {
        let service = self.online_service();
        let chosen = self.option(LIST);
        let found = of(service).find(|l| *l == chosen);
        found.or(of(service).next()).unwrap_or(HISTORY)
    }

    pub fn online_standings(&self) -> Vec<Standing> {
        let call = self.call_in_use();
        let one = |service: Service| {
            let Some(access) = self.online.get(service, &call) else {
                return Standing {
                    service,
                    set_up: false,
                    words: "Not set up".into(),
                    trouble: false,
                };
            };
            let open = self.online.open(access).count();
            let own = self.online.rows.iter().filter(|r| r.call == call);
            let confirmed = own.filter(|r| r.confirmed[at(service)]).count();
            let trouble = access.sending.is_stop() || access.fetching.is_stop();
            let working = self.online.job(service, &call);
            let mut words = Vec::new();
            match working {
                Some(j) if j.kind.is_fetching() => words.push("Fetching".to_string()),
                Some(j) => words.push(format!("{} of {}", j.done, j.items.len())),
                None if trouble => words.push("Problem".into()),
                None if service.can_send() => words.push(match open {
                    0 => "Everything is there".into(),
                    n => format!("{n} to send"),
                }),
                None => {}
            }
            if !access.refused.is_empty() {
                words.push(format!("{} refused", access.refused.len()));
            }
            if service.can_confirm() {
                words.push(format!("{confirmed} confirmed"));
            }
            Standing {
                service,
                set_up: true,
                words: words.join(", "),
                trouble,
            }
        };
        Service::ALL.into_iter().map(one).collect()
    }

    /// How many lines a list has.
    pub fn online_count(&self, list: &str) -> usize {
        let (service, access) = self.shown_service();
        let Some(access) = access else {
            return 0;
        };
        match list {
            NOT_THERE => self.online.open(access).count(),
            REFUSED => access.refused.len(),
            ONLY_THERE => access.loose.len(),
            DELETED => access.gone.len(),
            CONFIRMED => {
                let own = self.online.rows.iter();
                let own = own.filter(|r| r.call == access.account.call);
                own.filter(|r| r.confirmed[at(service)]).count()
            }
            HISTORY => access.history.len(),
            _ => access.words.lines().count(),
        }
    }

    /// The lines of a list, but not more than anybody reads.
    pub fn online_lines(&self, list: &str) -> Vec<Line> {
        let (service, access) = self.shown_service();
        let Some(access) = access else {
            return Vec::new();
        };
        let here = |id: &str, note: String, deeds: Vec<Do>| {
            let entry = self.entry(id)?;
            Some(Line {
                name: title_of(&entry),
                is_foreign: true,
                about: about(&entry),
                note,
                deeds,
                contact: Some(id.into()),
            })
        };
        // The newest first.
        let mut own: Vec<&Row> = match list {
            NOT_THERE => self.online.open(access).collect(),
            CONFIRMED => {
                let own = self.online.rows.iter();
                let own = own.filter(|r| r.call == access.account.call);
                own.filter(|r| r.confirmed[at(service)]).collect()
            }
            _ => Vec::new(),
        };
        own.sort_by(|a, b| b.at.total_cmp(&a.at));
        own.truncate(SHOWN);
        match list {
            NOT_THERE => {
                let waiting = self.online.waiting(access).map(|r| r.id.as_str());
                let waiting: BTreeSet<&str> = waiting.collect();
                let line = |r: &&Row| {
                    let note = match r.states[at(service)] {
                        _ if access.refused.contains_key(&r.id) => "Refused",
                        _ if waiting.contains(r.id.as_str()) => "Waits",
                        State::Changed => "Corrected here",
                        _ => "",
                    };
                    let id = || r.id.clone();
                    let deeds = vec![Do::Send(id()), Do::KeepHere(id())];
                    here(&r.id, note.into(), deeds)
                };
                own.iter().filter_map(line).collect()
            }
            CONFIRMED => {
                let line = |r: &&Row| {
                    let card = service == Service::Eqsl;
                    let deeds = card.then(|| Do::Card(r.id.clone())).into_iter().collect();
                    here(&r.id, String::new(), deeds)
                };
                own.iter().filter_map(line).collect()
            }
            REFUSED => {
                let refused = access.refused.iter().take(SHOWN);
                let line = |(id, (_, why)): (&String, &(String, String))| {
                    let deeds = vec![Do::Send(id.clone()), Do::KeepHere(id.clone())];
                    here(id, why.clone(), deeds)
                };
                refused.filter_map(line).collect()
            }
            ONLY_THERE => {
                let line = |(i, l): (usize, &Loose)| Line {
                    name: title_of(&l.contact),
                    is_foreign: true,
                    about: about(&l.contact),
                    note: l.why.clone(),
                    deeds: vec![Do::Add(i)],
                    contact: None,
                };
                let loose = access.loose.iter().enumerate().take(SHOWN);
                loose.map(line).collect()
            }
            DELETED => {
                let line = |(id, c): (&String, &Entry)| Line {
                    name: title_of(c),
                    is_foreign: true,
                    about: about(c),
                    note: match access.removing.contains(id) {
                        true => "Waits".into(),
                        false => String::new(),
                    },
                    deeds: vec![Do::RemoveThere(id.clone()), Do::KeepThere(id.clone())],
                    contact: None,
                };
                access.gone.iter().take(SHOWN).map(line).collect()
            }
            HISTORY => {
                let line = |(time, words): &(f64, String)| Line {
                    name: words.clone(),
                    is_foreign: false,
                    about: format!("{} {} UTC", date_at(*time), &clock_at(*time)[..5]),
                    note: String::new(),
                    deeds: Vec::new(),
                    contact: None,
                };
                access.history.iter().map(line).collect()
            }
            _ => {
                let line = |words: &str| Line {
                    name: words.to_string(),
                    is_foreign: true,
                    about: String::new(),
                    note: String::new(),
                    deeds: Vec::new(),
                    contact: None,
                };
                access.words.lines().map(line).collect()
            }
        }
    }

    /// What an empty list says.
    pub fn online_empty(&self, list: &str) -> &'static str {
        let (service, access) = self.shown_service();
        if access.is_none() {
            return "Not set up for this callsign yet.";
        }
        match list {
            NOT_THERE => "Everything is there.",
            REFUSED => "Nothing was refused.",
            ONLY_THERE if service.can_give() => {
                "Nothing known. Compare looks for contacts that are only there."
            }
            ONLY_THERE => "Every confirmation fits a contact in your logbook.",
            DELETED => "Contacts that you delete here after they were sent are listed here.",
            CONFIRMED => "Nothing is confirmed yet.",
            HISTORY => "Nothing was sent or fetched yet.",
            _ => "TQSL was not needed yet.",
        }
    }

    /// The buttons for a whole list.
    pub fn online_deeds(&self, list: &str) -> Vec<crate::dialogs::Deed> {
        let (service, access) = self.shown_service();
        let Some(access) = access else {
            return vec![("Set up", Station::set_up_shown)];
        };
        let mut deeds: Vec<crate::dialogs::Deed> = Vec::new();
        let full = self.online_count(list) > 0;
        match list {
            NOT_THERE => {
                deeds.extend(self.unsent_deed());
                if full {
                    deeds.push(("Save as file", Station::press_save_unsent));
                }
                if full
                    && service == Service::Lotw
                    && self.online.job(service, &access.account.call).is_none()
                {
                    deeds.push(("Only sign", Station::press_sign));
                }
            }
            REFUSED if full => deeds.push(("Try all again", |s| {
                let (service, call) = (s.shown_service().0, s.call_in_use());
                let ids = s.online.get(service, &call);
                let ids: Vec<String> =
                    ids.map_or(Vec::new(), |a| a.refused.keys().cloned().collect());
                let result = s.send_these(service, &ids).map(|_| ());
                s.or_say_online(result);
            })),
            ONLY_THERE => {
                if service.can_give() && self.can_fetch_from(service) {
                    deeds.push(("Compare", |s| s.press_fetch(Want::Log)));
                }
                if full {
                    deeds.push(("Add all", |s| s.press_add(None)));
                }
                if self
                    .online
                    .fetched
                    .as_ref()
                    .is_some_and(|f| f.0 == service && !f.1.is_empty())
                {
                    deeds.push(("Save what was fetched", Station::press_save_fetched));
                }
            }
            DELETED if full => {
                deeds.push(("Delete all there", |s| {
                    let (service, call) = (s.shown_service().0, s.call_in_use());
                    s.ask(Ask::Online(Question::Remove(service, call)));
                }));
                deeds.push(("Leave all there", |s| {
                    let (service, call) = (s.shown_service().0, s.call_in_use());
                    let result = s.leave_online(service, &call, None);
                    s.or_say_online(result);
                }));
            }
            CONFIRMED if self.can_fetch() => {
                deeds.push(("Fetch now", |s| s.press_fetch(Want::New)));
                deeds.push(("Fetch all again", |s| s.press_fetch(Want::All)));
            }
            _ => {}
        }
        if let Some(again) = self.online_deed() {
            deeds.push(again);
        }
        deeds
    }

    /// What goes on by itself with the chosen service.
    pub fn online_switches(&self) -> Vec<(&'static str, &'static str)> {
        let (service, i) = (self.online_service(), at(self.online_service()));
        let all = [
            (service.can_send(), "Send new contacts", SEND[i]),
            (service.can_confirm(), "Fetch once a day", FETCH[i]),
            (service.shows_on_air(), "Show when I am on the air", AIR[i]),
        ];
        let all = all.into_iter().filter(|s| s.0);
        all.map(|(_, name, key)| (name, key)).collect()
    }

    /// How it goes with the chosen service: what was fetched, what is on the air, and the trouble there is.
    pub fn online_facts(&self) -> Vec<(String, bool)> {
        let (service, access) = self.shown_service();
        let Some(access) = access else {
            return Vec::new();
        };
        let mut facts = Vec::new();
        if service.can_send() {
            facts.push((self.unsent_words(), false));
        }
        if service.can_confirm() {
            facts.push((self.confirmed_words(), false));
        }
        if service.shows_on_air() && self.is_on(AIR[at(service)]) {
            facts.push((format!("On the air: {}", self.on_air_words()), false));
        }
        if self.is_test(service) {
            facts.push(("The test account is on".into(), true));
        }
        if !access.sending.why.is_empty() || !access.fetching.why.is_empty() {
            facts.push((self.online_words(), true));
        }
        facts
    }

    pub fn choose_online(&mut self, service: Service) {
        self.set_option(WHICH, service.label());
        self.close_eqsl_card();
    }

    /// Shows the callsign and the picture of a card, or what there is to say instead.
    pub fn online_card(&self) -> Option<(&str, &super::extras::Card)> {
        let card = &self.online.card;
        card.of.as_ref().map(|of| (of.1.as_str(), card))
    }

    pub fn do_online(&mut self, what: Do) {
        let (service, call) = (self.shown_service().0, self.call_in_use());
        let result = match what {
            Do::Send(id) => self.send_these(service, &[id]).map(|_| ()),
            Do::KeepHere(id) => self.keep_from_online(service, &id),
            Do::Add(i) => return self.press_add(Some(i)),
            Do::RemoveThere(id) => self.remove_online(service, &call, Some(&[id])).map(|_| ()),
            Do::KeepThere(id) => self.leave_online(service, &call, Some(&[id])),
            Do::Card(id) => self.show_eqsl_card(&id),
        };
        self.or_say_online(result);
    }

    pub(super) fn or_say_online(&mut self, result: Result<(), String>) {
        if let Err(e) = result {
            self.say(e);
        }
    }

    fn press_add(&mut self, only: Option<usize>) {
        let (service, call) = (self.shown_service().0, self.call_in_use());
        let words = self.add_from_online(service, &call, only);
        self.say(words.unwrap_or_else(|e| e));
    }

    fn set_up_shown(&mut self) {
        self.open_settings(PAGE);
    }

    pub(super) fn press_send_all(&mut self) {
        let (service, call) = (self.shown_service().0, self.call_in_use());
        let access = self.online.get(service, &call);
        if access.is_some_and(|a| self.online.open(a).count() > MANY) {
            return self.ask(Ask::Online(Question::Send(service, call)));
        }
        let result = self.send_online(service, &call).map(|_| ());
        self.or_say_online(result);
    }

    /// What a question asks, and the word on its button.
    pub fn online_question(&self, question: &Question) -> (String, &'static str) {
        let count_of = |service, call: &str, gone: bool| {
            let access = self.online.get(service, call);
            access.map_or(0, |a| match gone {
                true => a.gone.len(),
                false => self.online.open(a).count(),
            })
        };
        match question {
            Question::Send(service, call) => (
                format!(
                    "Send {} to {}?",
                    count(count_of(*service, call, false), "contact"),
                    service.label()
                ),
                "Send",
            ),
            Question::Remove(service, call) => (
                format!(
                    "Delete {} at {}? That cannot be undone.",
                    count(count_of(*service, call, true), "contact"),
                    service.label()
                ),
                "Delete there",
            ),
        }
    }

    pub fn answer_online(&mut self, question: Question) -> Result<String, String> {
        let (count_of, word) = match question {
            Question::Send(service, call) => (self.send_online(service, &call)?, "to send"),
            Question::Remove(service, call) => {
                (self.remove_online(service, &call, None)?, "to delete")
            }
        };
        Ok(format!("{} {word}", count(count_of, "contact")))
    }

    /// The lines for other programs.
    pub fn online_list_state(&self, service: Service, list: &str) -> Value {
        let lines = self.online_lines(list).into_iter().enumerate();
        let line = |(i, l): (usize, Line)| json!({"number": i, "name": l.name, "about": l.about, "note": l.note, "contact": l.contact});
        json!({
            "service": service.label(), "list": list, "count": self.online_count(list),
            "lines": lines.map(line).collect::<Vec<_>>(),
        })
    }
}

/// Whether what came from the service confirms the contact, or only says that it is there.
fn says_confirmed(service: Service, report: &Entry, is_all: bool) -> bool {
    match service {
        _ if !is_all => true,
        Service::Eqsl => true,
        Service::Qrz => report.get("APP_QRZLOG_STATUS").eq_ignore_ascii_case("C"),
        _ => upload::is_confirmed(service, report),
    }
}

/// A contact as it comes into the logbook from a service.
fn from_service(service: Service, call: &str, found: &Entry, today: &str) -> Entry {
    let mut entry = found.clone();
    entry.fields.retain(|name, _| !name.starts_with("APP_"));
    if service == Service::Eqsl {
        // It is the card of the other station, which names its own report as the one it has sent.
        let theirs = entry.get("RST_SENT").to_string();
        let ours = entry.get("RST_RCVD").to_string();
        entry.set("RST_SENT", &ours);
        entry.set("RST_RCVD", &theirs);
        for name in ["QSL_SENT", "QSL_SENT_VIA", "QSLSDATE", "QSL_RCVD"] {
            entry.set(name, "");
        }
    }
    if entry.get("STATION_CALLSIGN").is_empty() {
        entry.set("STATION_CALLSIGN", call);
    }
    if service != Service::Eqsl {
        let sent = entry.clone();
        let number = found.get("APP_QRZLOG_LOGID");
        upload::note_sent(service, &mut entry, &sent, number, today);
    }
    if says_confirmed(service, found, true) {
        upload::confirm(service, &mut entry, found, today);
    }
    entry
}
