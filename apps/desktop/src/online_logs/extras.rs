// SPDX-License-Identifier: MPL-2.0

//! What only some online logbooks can do: signing with TQSL, showing where one is on the air, and cards as pictures.

use gpui::RenderImage;
use perfect_sdr_logbook::write_safely;
use perfect_sdr_rig::{Connection, Mode};
use perfect_sdr_upload::OnAir;

use super::*;
use crate::files::{self, Folder};
use crate::sstv::rendered;

/// HamQTH forgets it after a minute.
const HAM_QTH_AGAIN: f64 = 30.0;
/// Nobody says how often HRDLog wants it.
const HRD_LOG_AGAIN: f64 = 180.0;
/// Somebody who turns the dial must not become a flood of messages.
const CALM: f64 = 5.0;
const HRD_LOG_CALM: f64 = 30.0;
/// After an error.
const LATER: f64 = 300.0;

/// What one service shows at the moment.
struct Shows {
    service: Service,
    at: f64,
    now: OnAir,
    news: Option<Receiver<Result<(), Halt>>>,
    /// Empty if all is well.
    why: String,
    stopped: bool,
}

/// Where one is on the air, as far as others can see it.
#[derive(Default)]
pub struct Air(Vec<Shows>);

impl Air {
    pub fn forget(&mut self, service: Service) {
        self.0.retain(|s| s.service != service);
    }

    fn get(&self, service: Service) -> Option<&Shows> {
        self.0.iter().find(|s| s.service == service)
    }
}

/// A card that came through eQSL.
#[derive(Default)]
pub struct Card {
    /// The contact, and its callsign.
    pub of: Option<(String, String)>,
    pub picture: Option<Arc<RenderImage>>,
    /// What there is to say instead of the picture.
    pub words: String,
    news: Option<Receiver<Result<Vec<u8>, Halt>>>,
}

/// Whether it is time to tell a service again.
fn is_due(service: Service, passed: f64, moved: bool) -> bool {
    match service {
        Service::HamQth => passed >= HAM_QTH_AGAIN || moved && passed >= CALM,
        Service::HrdLog => passed >= HRD_LOG_AGAIN || moved && passed >= HRD_LOG_CALM,
        // It keeps the last one.
        _ => moved && passed >= CALM,
    }
}

impl Station {
    // LoTW

    /// The station locations in TQSL for the callsign in use.
    pub fn tqsl_locations(&self) -> Vec<upload::Location> {
        let call = self.call_in_use();
        let all = config::home().map(|h| upload::locations(&h));
        let mut all = all.unwrap_or_default();
        all.retain(|l| l.call == call);
        all
    }

    pub(super) fn location_words(&self) -> String {
        let all = self.tqsl_locations();
        if all.is_empty() {
            return "None for this callsign".into();
        }
        let name = |l: &upload::Location| match l.grid.is_empty() {
            true => l.name.clone(),
            false => format!("{} ({})", l.name, l.grid),
        };
        all.iter().map(name).collect::<Vec<_>>().join(", ")
    }

    /// Goes through the locations and ends with none, where each contact finds its own.
    pub(super) fn next_location(&mut self) {
        let Some((field, _)) = FIELDS[at(Service::Lotw)][2] else {
            return;
        };
        let all = self.tqsl_locations();
        let now = all.iter().position(|l| l.name == self.text(field).trim());
        let next = match now {
            None => all.first(),
            Some(i) => all.get(i + 1),
        };
        let name = next.map_or(String::new(), |l| l.name.clone());
        self.texts.insert(field, name);
        self.follow_online_logs();
    }

    pub(super) fn tqsl_words(&self) -> String {
        match upload::find_tqsl(self.text(TQSL)) {
            Some(path) => path.display().to_string(),
            None => "Not found".into(),
        }
    }

    pub fn use_tqsl(&mut self, path: &Path) {
        self.texts.insert(TQSL, path.display().to_string());
        self.follow_online_logs();
        if upload::find_tqsl(self.text(TQSL)).is_none() {
            self.say("This is not TQSL");
        }
    }

    /// A new file in the folder for documents.
    fn new_file(name: &str, ending: &str) -> Result<PathBuf, String> {
        let folder = files::folder(Folder::Documents)?;
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot write {}: {e}", folder.display()))?;
        Ok(files::free(&folder, &files::clean(name), ending))
    }

    fn unsent(&self, service: Service, call: &str) -> Vec<Upload> {
        let Some(access) = self.online.get(service, call) else {
            return Vec::new();
        };
        let ids: Vec<String> = self.online.open(access).map(|r| r.id.clone()).collect();
        self.uploads(ids)
    }

    /// Saves what is not at the service yet, as the service would get it.
    pub fn save_unsent(&mut self, service: Service, call: &str) -> Result<String, String> {
        let account = self.online_access(service, call)?.account.clone();
        let items = self.unsent(service, call);
        if items.is_empty() {
            return Err("Everything is there".into());
        }
        let name = format!("{} to send {}", service.label(), date());
        let path = Self::new_file(&name, "adi")?;
        let text = upload::as_file(&account, &items);
        write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!(
            "{} in {}",
            count(items.len(), "contact"),
            path.display()
        ))
    }

    pub(super) fn press_save_unsent(&mut self) {
        let (service, call) = (self.shown_service().0, self.call_in_use());
        let words = self.save_unsent(service, &call);
        self.say(words.unwrap_or_else(|e| e));
    }

    /// Saves what was fetched last as it came.
    pub fn save_fetched(&mut self, service: Service) -> Result<String, String> {
        let fetched = self.online.fetched.as_ref();
        let fetched = fetched.filter(|f| f.0 == service && !f.1.is_empty());
        let (_, contacts) = fetched.ok_or("Nothing was fetched since the start")?;
        let name = format!("{} {}", service.label(), date());
        let path = Self::new_file(&name, "adi")?;
        let created = format!(
            "{} {}",
            date().replace('-', ""),
            clock_at(now()).replace(':', "")
        );
        let text = perfect_sdr_logbook::adif::export(contacts, env!("CARGO_PKG_VERSION"), &created);
        write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!(
            "{} in {}",
            count(contacts.len(), "contact"),
            path.display()
        ))
    }

    pub(super) fn press_save_fetched(&mut self) {
        let words = self.save_fetched(self.shown_service().0);
        self.say(words.unwrap_or_else(|e| e));
    }

    /// Signs what is not at LoTW yet, without sending it.
    pub fn sign_for_lotw(&mut self, call: &str) -> Result<(), String> {
        let service = Service::Lotw;
        self.online_access(service, call)?;
        let access = self.online.get(service, call).ok_or("It is gone")?;
        let account = self.whole_account(access);
        account.can_send(service)?;
        if self.online.jobs.iter().any(|j| j.service == service) {
            return Err("TQSL is busy".into());
        }
        let items = self.unsent(service, call);
        if items.is_empty() {
            return Err("Everything is there".into());
        }
        let path = Self::new_file(&format!("LoTW {call} {}", date()), "tq8")?;
        self.start_job(
            Kind::Sign,
            service,
            account,
            items,
            move |web, account, items, tell, _| {
                let result = upload::sign(&web, &account, &items, &path);
                let _ = tell.send(News::Signed(result, path));
            },
        );
        Ok(())
    }

    pub(super) fn press_sign(&mut self) {
        let result = self.sign_for_lotw(&self.call_in_use());
        self.or_say_online(result);
    }

    pub(super) fn note_signed(
        &mut self,
        call: &str,
        result: Result<String, Halt>,
        file: &Path,
    ) -> String {
        let words = match result {
            Ok(said) => {
                if let Some(access) = self.online.get_mut(Service::Lotw, call) {
                    access.words = said;
                }
                format!(
                    "Signed in {}. Send it to LoTW yourself, because TQSL counts these contacts as sent now",
                    file.display()
                )
            }
            Err(Halt::Stop(why) | Halt::Later(why, _)) => why,
        };
        self.note_online(Service::Lotw, call, &words);
        words
    }

    // Pages and fetching

    pub(super) fn open_online_website(&mut self) {
        self.shared.open = Some(self.shown_service().0.website().into());
    }

    /// Whether everything the service has can be asked for now.
    pub(super) fn can_fetch_from(&self, service: Service) -> bool {
        let access = self.shown_service().1;
        access.is_some_and(|a| self.online.job(service, &a.account.call).is_none())
    }

    pub(super) fn press_fetch_since(&mut self) {
        match day(self.text(SINCE)) {
            Ok(day) => self.press_fetch(Want::Since(day)),
            Err(e) => self.say(e),
        }
    }

    // On the air

    /// What the connected transceiver does.
    fn on_air_now(&self) -> Option<OnAir> {
        let status = &self.transceiver.status;
        if !self.is_on(crate::transceiver::SWITCH) || status.connection != Connection::Connected {
            return None;
        }
        let mode = status.mode.as_ref();
        let name = mode.map_or("", |m| match m.like {
            Some(Mode::Lsb | Mode::Usb) => "SSB",
            Some(Mode::Cw) => "CW",
            Some(Mode::Am) => "AM",
            Some(Mode::Fm | Mode::Wfm) => "FM",
            None => &m.name,
        });
        let mut entry = Entry::default();
        entry.set_mode(name);
        Some(OnAir {
            hz: status.frequency.filter(|hz| *hz > 0.0)?,
            mode: entry.get("MODE").into(),
            radio: status.name.clone().unwrap_or("Perfect SDR".into()),
        })
    }

    pub(super) fn follow_on_air(&mut self) {
        for shows in &mut self.online.air.0 {
            let Some(news) = &shows.news else { continue };
            let end = match news.try_recv() {
                Ok(end) => end,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => Err(Halt::Later("It broke off".into(), None)),
            };
            shows.news = None;
            (shows.why, shows.stopped) = match end {
                Ok(()) => (String::new(), false),
                Err(Halt::Stop(why)) => (why, true),
                Err(Halt::Later(why, _)) => (why, false),
            };
        }
        let now_on = self.on_air_now();
        let call = self.call_in_use();
        for service in Service::ALL.into_iter().filter(|s| s.shows_on_air()) {
            let access = self.online.get(service, &call);
            let account = access.map(|a| self.whole_account(a));
            let (Some(account), Some(now_on), true) =
                (account, &now_on, self.is_on(AIR[at(service)]))
            else {
                self.online.air.forget(service);
                continue;
            };
            // Nobody wants to see somebody on the air at the account for trying things out.
            if account.test {
                continue;
            }
            if let Some(shows) = self.online.air.get(service) {
                let moved = shows.now != *now_on;
                let passed = now() - shows.at;
                let waits = shows.news.is_some() || shows.stopped;
                let hurt = !shows.why.is_empty() && passed < LATER;
                if waits || hurt || !(is_due(service, passed, moved) || !shows.why.is_empty()) {
                    continue;
                }
            }
            let (tell, news) = channel();
            let (web, wanted) = (self.web(), now_on.clone());
            std::thread::spawn(move || {
                let _ = tell.send(upload::on_air(&web, service, &account, &wanted));
            });
            self.online.air.forget(service);
            self.online.air.0.push(Shows {
                service,
                at: now(),
                now: now_on.clone(),
                news: Some(news),
                why: String::new(),
                stopped: false,
            });
        }
    }

    pub(super) fn on_air_words(&self) -> String {
        let service = self.shown_service().0;
        if !self.is_on(AIR[at(service)]) {
            return "Off".into();
        }
        match self.online.air.get(service) {
            Some(shows) if !shows.why.is_empty() => shows.why.clone(),
            Some(shows) => format!("{:.4} MHz {}", shows.now.hz / 1e6, shows.now.mode),
            None => "No transceiver is connected".into(),
        }
    }

    // Cards

    /// Where the card of a contact is kept once it was fetched.
    fn card_file(entry: &Entry) -> Result<PathBuf, String> {
        let name = format!(
            "{} {} {} {}",
            entry.get("CALL"),
            entry.date(),
            entry.time().replace(':', ""),
            entry.get("BAND")
        );
        let folder = files::folder(Folder::Pictures)?.join("eQSL cards");
        Ok(folder.join(files::clean(&name)))
    }

    /// Shows the card that came through eQSL for a contact. It is fetched only once, as eQSL wants it.
    pub fn show_eqsl_card(&mut self, id: &str) -> Result<(), String> {
        let entry = self.entry(id).ok_or("The contact is gone")?;
        if !upload::is_confirmed(Service::Eqsl, &entry) {
            return Err("eQSL has no card for this contact".into());
        }
        let of = Some((id.to_string(), entry.get("CALL").to_string()));
        let file = Self::card_file(&entry)?;
        let kept = ENDINGS.iter().map(|e| file.with_extension(e));
        if let Some(bytes) = kept.into_iter().find_map(|f| std::fs::read(f).ok()) {
            self.online.card = Card {
                of,
                ..Card::default()
            };
            self.show_card_file(&bytes);
            return Ok(());
        }
        if self.online.card.news.is_some() {
            return Err("Another card is on its way".into());
        }
        let call = made_as(&entry, &self.first_callsign());
        let access = self.online_access(Service::Eqsl, &call)?;
        let account = access.account.clone();
        account.can_confirm(Service::Eqsl)?;
        let (tell, news) = channel();
        let web = self.web();
        std::thread::spawn(move || {
            let _ = tell.send(upload::card_picture(&web, &account, &entry));
        });
        self.online.card = Card {
            of,
            picture: None,
            words: "The card is on its way".into(),
            news: Some(news),
        };
        Ok(())
    }

    fn show_card_file(&mut self, bytes: &[u8]) {
        let card = &mut self.online.card;
        match image::load_from_memory(bytes) {
            Ok(image) => {
                card.picture = Some(rendered(image.to_rgb8()));
                card.words.clear();
            }
            Err(_) => card.words = "The card is saved, but the app cannot show it".into(),
        }
    }

    pub(super) fn follow_card(&mut self) {
        let Some(news) = &self.online.card.news else {
            return;
        };
        let end = match news.try_recv() {
            Ok(end) => end,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Halt::Later("eQSL broke off".into(), None)),
        };
        self.online.card.news = None;
        let bytes = match end {
            Ok(bytes) => bytes,
            Err(Halt::Stop(why) | Halt::Later(why, _)) => {
                self.online.card.words = why;
                return;
            }
        };
        self.show_card_file(&bytes);
        let id = self.online.card.of.as_ref().map(|c| c.0.clone());
        let entry = id.and_then(|id| self.entry(&id));
        let Some(file) = entry.and_then(|e| Self::card_file(&e).ok()) else {
            return;
        };
        let ending = match &bytes[..] {
            [0x89, ..] => ENDINGS[0],
            [0xff, ..] => ENDINGS[1],
            _ => ENDINGS[2],
        };
        let kept = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                write_safely(&file.with_extension(ending), &bytes).map_err(|e| e.to_string())
            });
        if let Err(e) = kept {
            self.say(format!("The card is not saved: {e}"));
        }
    }

    pub fn close_eqsl_card(&mut self) {
        self.online.card = Card::default();
    }
}

const ENDINGS: [&str; 3] = ["png", "jpg", "gif"];

/// A day as the services want it, from what a person types.
pub fn day(text: &str) -> Result<String, String> {
    let mut entry = Entry::default();
    entry.set_date(text.trim())?;
    Ok(entry.date())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_others_no_more_often_than_needed() {
        assert!(is_due(Service::HamQth, 31.0, false) && !is_due(Service::HamQth, 10.0, false));
        assert!(is_due(Service::HamQth, 6.0, true) && !is_due(Service::HamQth, 2.0, true));
        assert!(!is_due(Service::HrdLog, 20.0, true) && is_due(Service::HrdLog, 200.0, false));
        assert!(!is_due(Service::Wavelog, 9000.0, false) && is_due(Service::Wavelog, 6.0, true));
    }

    #[test]
    fn reads_a_day() {
        assert_eq!(day(" 2026-01-31 ").as_deref(), Ok("2026-01-31"));
        assert!(day("yesterday").is_err() && day("").is_err());
    }
}
