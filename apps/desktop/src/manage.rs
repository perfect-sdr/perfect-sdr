// SPDX-License-Identifier: MPL-2.0

//! What the owner of a remote station looks after from the app: who else may use it, what everybody reads who connects,
//! what it has written down, its name, receivers and Tailscale, and a new start.
//!
//! It stands on the Stations screen, see `stations.rs`, and goes over the line of `away.rs`. The screen is made like the one of
//! the public page, see `public_view.rs`: facts on top, the parts at the left, and nothing that opens or closes.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};
use perfect_sdr_engine::usb;
use perfect_sdr_remote::Rights;
use serde_json::{Value, json};

use crate::manage_kit::*;
use crate::new_station::{Computer, Plug};
use crate::phone::kit::two_lines;
use crate::public_view::Managed;
use crate::records::Ask;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// In the search and in the help.
pub const PAGE: &str = "Manage a station";
pub const WELCOME: &str = "Welcome text of the station";
/// The name of somebody new.
pub const NEW: &str = "New person at the station";
/// What the info button explains.
pub const PEOPLE: &str = "People at the station";

pub const NAME: &str = "Name of the station";
/// The address of one more receiver.
pub const RADIOS: &str = "Receivers of the station";
pub const TAILSCALE: &str = "Tailscale at the station";

/// What a station is told to use every receiver on USB with.
const ALL: &str = "all";

/// What the owner sees at once.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Part {
    #[default]
    Overview,
    Receivers,
    People,
    Public,
    Journal,
}

impl Part {
    pub const ALL: [(Part, &str); 5] = [
        (Part::Overview, "Overview"),
        (Part::Receivers, "Receivers"),
        (Part::People, "People"),
        (Part::Public, "Public page"),
        (Part::Journal, "Journal"),
    ];

    fn picture(self) -> &'static str {
        match self {
            Part::Overview => "station",
            Part::Receivers => "radio",
            Part::People => "own",
            Part::Public => "nav",
            Part::Journal => "log",
        }
    }
}

const RIGHTS: [(&str, &str); 3] = [
    ("tunes", "Move the band"),
    ("records", "Recordings"),
    ("transmits", "Transmit"),
];

#[derive(Default)]
pub struct Manage {
    /// The station that is open.
    pub open: Option<String>,
    /// The form for a new one is open instead.
    pub adds: bool,
    /// What the guide for a new one is told: the computer beside the radio, and how the radio is connected to it.
    pub computer: Computer,
    pub plug: Plug,
    pub part: Part,
    /// On a phone: whether a part is shown, and not their list.
    pub inside: bool,
    /// Whether the fields have what the station has said.
    filled: bool,
    /// Tailscale at the station, as it will be after a restart.
    tailscale: bool,
    /// The receivers it will use after a restart, and those that were just taken away.
    pub radios: Vec<String>,
    gone: Vec<String>,
    /// Those of somebody new.
    rights: NewRights,
    pub page: crate::public_page::PublicPage,
}

/// What somebody new will be allowed to do.
struct NewRights(Rights);

impl Default for NewRights {
    /// Tuning moves the band for everybody, and who transmits answers for it. So these are chosen on purpose.
    fn default() -> Self {
        Self(Rights {
            tunes: false,
            records: false,
            transmits: false,
        })
    }
}

fn toggled(rights: Rights, key: &str) -> Rights {
    let mut told = rights.json();
    told[key] = json!(told[key] != true);
    Rights::read(&told)
}

impl Station {
    /// Whether a station is on the screen, so that it has to be asked how it is.
    pub fn manages(&self) -> bool {
        self.manage.open.is_some() && self.sees_stations()
    }

    /// Opens this station, with the part that was open last.
    pub fn open_station(&mut self, address: &str) {
        if self.manage.open.as_deref() != Some(address) {
            self.manage = Manage {
                open: Some(address.into()),
                part: self.manage.part,
                inside: self.manage.inside,
                ..Default::default()
            };
        }
        self.manage.adds = false;
        self.editing = None;
        self.choose_station_place(Some(address.into()));
    }

    /// Opens the screen with a station, the one that was open last or the first one.
    pub fn show_manage(&mut self) {
        self.show_stations();
        // Whoever asks for the station itself gets the first one, past the cards of all of them.
        if self.manage.open.is_none() {
            let known = self.known_stations();
            if let Some(first) = known.iter().find(|k| k.is_saved) {
                self.open_station(&first.address);
            }
        }
        if self.manage.open.is_none() {
            self.say("Add a remote station first");
        }
    }

    pub fn show_station_part(&mut self, part: Part) {
        self.manage.part = part;
        self.manage.inside = true;
        self.manage.page.inside = false;
        self.show_manage();
    }

    /// Fills in what the station has said, once. Runs with every refresh.
    pub fn follow_manage(&mut self) {
        self.choose_first_station();
        if self.manage.filled || self.manage.open.is_none() {
            return;
        }
        let station = self.told().map(|t| t.0["station"].clone());
        if let Some(welcome) = station.as_ref().and_then(|s| s["welcome"].as_str()) {
            self.texts.insert(WELCOME, welcome.into());
            self.manage.filled = true;
        }
        if let Some(page) = station.as_ref().map(|s| &s["page"]) {
            if self.manage.filled && page.is_object() {
                self.fill_page(page);
            }
        }
        let setup = station.map(|s| s["setup"].clone()).unwrap_or_default();
        if self.manage.filled && setup.is_object() {
            let radios = setup["radios"].as_array().into_iter().flatten();
            let radios = radios.filter_map(Value::as_str).map(String::from);
            self.manage.radios = radios.collect();
            self.texts.insert(RADIOS, String::new());
            let name = setup["name"].as_str().unwrap_or_default();
            self.texts.insert(NAME, name.into());
            self.manage.tailscale = setup["tailscale"] == true;
        }
    }

    pub fn save_setup(&mut self) {
        // Without any the station would take all of them.
        if self.manage.radios.is_empty() {
            return self.say("The station needs a receiver. Choose at least one");
        }
        let with = json!({
            "name": self.text(NAME).trim(),
            "radios": self.manage.radios,
            "tailscale": self.manage.tailscale,
        });
        self.ask_away("The station starts again", "setup", with);
    }

    pub fn save_welcome(&mut self) {
        let with = json!({"text": self.text(WELCOME).trim()});
        self.ask_away("The station has changed it", "welcome", with);
    }

    pub fn add_person(&mut self) {
        let name = self.text(NEW).trim().to_string();
        if name.is_empty() {
            return self.edit(NEW);
        }
        let with = json!({"name": name, "rights": self.manage.rights.0.json()});
        self.ask_away(
            "Send this person the code. It stands beside the name",
            "add_user",
            with,
        );
        self.texts.insert(NEW, String::new());
        self.manage.rights = NewRights::default();
    }

    pub fn remove_person(&mut self, name: &str) -> Result<String, String> {
        self.ask_away(
            "This person has no access any more",
            "remove_user",
            json!({"name": name}),
        );
        Ok(String::new())
    }

    /// The button beside a station whose password is known.
    pub fn manage_button(&self, i: usize, address: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let address = address.to_string();
        button(("manage station", i), "Manage", false)
            .flex_none()
            .on_click(Self::act(cx, move |s| {
                s.show_stations();
                s.open_station(&address);
            }))
    }

    fn right_chips(
        id: (&'static str, usize),
        name: &str,
        rights: Rights,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, Rights) + Clone + 'static,
    ) -> Div {
        let told = rights.json();
        let chips = RIGHTS.iter().enumerate().map(|(n, (key, label))| {
            let new = toggled(rights, key);
            let press = press.clone();
            button((id.0, id.1 * RIGHTS.len() + n), *label, told[key] == true)
                .flex_none()
                .h(px(tap(32.0)))
                .named(format!("{label}, {name}"))
                .on_click(Self::act(cx, move |s| press(s, new)))
        });
        let chips: Vec<_> = chips.collect();
        row().flex_wrap().gap(px(6.0)).children(chips)
    }

    fn person(&self, i: usize, user: &Value, cx: &mut Context<Self>) -> Div {
        let name = user["name"].as_str().unwrap_or_default().to_string();
        let code = user["code"].as_str().unwrap_or_default().to_string();
        let shown = raw(&name);
        let (changed, gone) = (name.clone(), name.clone());
        let head = row()
            .w_full()
            .gap(px(8.0))
            .child(two_lines(shown.clone(), raw(&code)))
            .child(
                button(("copy code", i), "Copy the code", false)
                    .flex_none()
                    .named(format!("Copy the code, {shown}"))
                    .on_click(Self::act(cx, move |s| {
                        s.copy = Some(code.clone());
                        s.say("The code is copied. It goes where the password is asked for");
                    })),
            )
            .child(
                row()
                    .id(("remove person", i))
                    .flex_none()
                    .justify_center()
                    .size(px(tap(34.0)))
                    .cursor_pointer()
                    .child(icon("trash", 17.0, hue().text_soft))
                    .named(format!("Remove, {shown}"))
                    .on_click(Self::act(cx, move |s| {
                        s.ask(Ask::RemovePerson(gone.clone()))
                    })),
            );
        let rights = Rights::read(&user["rights"]);
        let chips = Self::right_chips(("right", i), &shown, rights, cx, move |s, rights| {
            let with = json!({"name": changed, "rights": rights.json()});
            s.ask_away("The station has changed it", "change_user", with);
        });
        column()
            .w_full()
            .py(px(6.0))
            .gap(px(6.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(head)
            .child(chips)
    }

    /// Whether there is a newer version for the station, and the button for it. Nothing for one that belongs to an app.
    fn update_line(&self, told: &Value, cx: &mut Context<Self>) -> Option<Div> {
        if let Some(why) = told["by_hand"].as_str() {
            return Some(
                row()
                    .w_full()
                    .child(dim(why.to_string()).flex_1().min_w_0()),
            );
        }
        told["looks"].as_bool()?;
        let newer = told["newer"].as_str();
        let (looks, installs) = (told["looks"] == true, told["installs"] == true);
        let words = match (told["problem"].as_str(), newer) {
            _ if installs => match told["megabytes"].as_u64() {
                None | Some(0) => "Installs the new version, which takes a few minutes".into(),
                Some(there) => format!("Loading, {there} MB"),
            },
            _ if looks => "Looking".into(),
            (Some(problem), _) => problem.to_string(),
            (_, Some(version)) => format!("{version} is available"),
            _ => "This is the newest version".into(),
        };
        let deed = (!looks && !installs).then(|| match newer {
            Some(_) => button("update station", "Update", MAIN).on_click(Self::act(cx, |s| {
                s.ask_away(
                    "The station installs it and starts again",
                    "update",
                    Value::Null,
                )
            })),
            None => button("look station", "Look now", false).on_click(Self::act(cx, |s| {
                s.ask_away("Looking", "look_for_update", Value::Null)
            })),
        });
        Some(
            row()
                .w_full()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(words))
                .children(deed.map(|d| d.flex_none())),
        )
    }

    /// Its name and Tailscale. Nothing if they are not to be changed from here.
    fn setup_lines(&self, told: &Value, cx: &mut Context<Self>) -> Option<Div> {
        if !told.is_object() {
            return None;
        }
        let page = told["tailscale_sign_in"].as_str();
        // It comes from another computer.
        let page = page.filter(|p| p.starts_with("https://")).map(String::from);
        let state = match (
            told["tailscale_address"].as_str(),
            told["tailscale_problem"].as_str(),
        ) {
            _ if told["tailscale"] != true => None,
            _ if page.is_some() => Some("Sign in to let the station into your network".into()),
            (Some(address), _) => Some(format!("Reached from everywhere at {address}")),
            (_, Some(problem)) => Some(problem.to_string()),
            _ => Some("Connecting".to_string()),
        };
        let field = |name: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            column()
                .w_full()
                .gap(px(4.0))
                .child(self.label(name, name, cx))
                .child(self.field(name, hint, cx))
        };
        let tailscale = row()
            .w_full()
            .gap(px(8.0))
            .child(
                button("station tailscale", "Tailscale", self.manage.tailscale)
                    .flex_none()
                    .pressed(self.manage.tailscale)
                    .on_click(Self::act(cx, |s| {
                        s.manage.tailscale = !s.manage.tailscale;
                    })),
            )
            .children(state.map(|s| div().flex_1().min_w_0().child(dim(s))))
            .children(page.map(|page| {
                button("station sign in", "Sign in", MAIN)
                    .flex_none()
                    .on_click(Self::act(cx, move |s| s.shared.open = Some(page.clone())))
            }));
        Some(
            sheet("Name and Tailscale")
                .child(field(NAME, "Remote station", cx))
                .child(
                    column()
                        .w_full()
                        .gap(px(4.0))
                        .child(self.label(TAILSCALE, TAILSCALE, cx))
                        .child(tailscale),
                ),
        )
    }

    /// What the fields of the station say that it does not know yet, by their names.
    fn setup_changes(&self) -> Vec<&'static str> {
        let Some(setup) = self.told().map(|t| &t.0["station"]["setup"]) else {
            return Vec::new();
        };
        if !setup.is_object() || !self.manage.filled {
            return Vec::new();
        }
        let radios = setup["radios"].as_array().into_iter().flatten();
        let radios: Vec<&str> = radios.filter_map(Value::as_str).collect();
        let mut all = Vec::new();
        if setup["name"].as_str().unwrap_or_default() != self.text(NAME).trim() {
            all.push("Name");
        }
        if radios != self.manage.radios {
            all.push("Receivers");
        }
        if (setup["tailscale"] == true) != self.manage.tailscale {
            all.push("Tailscale");
        }
        all
    }

    /// Forgets what was chosen for the station and not saved.
    fn discard_setup(&mut self) {
        self.manage.filled = false;
        self.manage.gone.clear();
        self.follow_manage();
    }

    /// What the open station is called.
    pub fn open_station_name(&self) -> String {
        let Some(address) = self.manage.open.clone() else {
            return String::new();
        };
        let told = self.places().into_iter().find(|p| p.0 == address);
        let known = self
            .known_stations()
            .into_iter()
            .find(|k| k.address == address);
        told.map(|t| t.1)
            .or(known.map(|k| k.name))
            .unwrap_or_else(|| crate::stations::station_title("", &address))
    }

    /// What a part is now, for the list at the left. Already translated.
    fn station_part_words(&self, part: Part, told: Option<&Value>) -> String {
        let count = |of: &Value| of.as_array().map_or(0, Vec::len);
        let address = self.manage.open.clone().unwrap_or_default();
        match (part, told) {
            (Part::Overview, _) => {
                let radio = self.device_at(&address).and_then(|d| self.radio(d));
                let state = match radio {
                    Some(radio) if let Some(problem) = radio.problem() => problem,
                    Some(radio) if radio.is_connected() => "Connected",
                    Some(_) => "Connecting",
                    None => "Not connected",
                };
                t(state).to_string()
            }
            (Part::Receivers, _) => {
                let radios = self.radios_of(&address);
                let names: Vec<String> = radios
                    .iter()
                    .map(|r| crate::together::told_radio(r).0)
                    .collect();
                match names.is_empty() {
                    true => t("Which receivers it uses").to_string(),
                    false => names.join(", "),
                }
            }
            (Part::People, Some(told)) => match count(&told["users"]) {
                0 => t("Only you").to_string(),
                n => t(&format!("{n} others may use it")).to_string(),
            },
            (Part::Public, Some(told)) => match (&told["page"], told["page"]["on"] == true) {
                (Value::Null, _) => t("Set at the station itself").to_string(),
                (_, false) => t("Off").to_string(),
                (page, true) => match count(&page["listeners"]) {
                    0 => t("On, nobody listens now").to_string(),
                    n => t(&format!("On, {n} listen now")).to_string(),
                },
            },
            (Part::Journal, Some(told)) => {
                let last = told["lines"].as_array().and_then(|l| l.first());
                let last = last.and_then(|l| l["text"].as_str());
                last.map_or_else(|| t("Nothing yet").to_string(), String::from)
            }
            _ => String::new(),
        }
    }

    /// The screen of the open station, or of its public page.
    pub fn manage_screen(&self, cx: &mut Context<Self>) -> Managed {
        let told = self
            .told()
            .map(|t| &t.0["station"])
            .filter(|t| t.is_object());
        let problem = self.away_problem().map(str::to_string);
        if let (Part::Public, None, Some(told)) = (self.manage.part, &problem, told) {
            if let Some(page) = self.page_screen(&told["page"], &told["moving"], cx) {
                return page;
            }
        }
        let address = self.manage.open.clone().unwrap_or_default();
        let known = self.known_stations().into_iter().enumerate();
        let known = known.into_iter().find(|(_, k)| k.address == address);
        let device = self.device_at(&address);
        let radio = device.and_then(|d| self.radio(d));
        let line = match radio {
            Some(radio) if let Some(problem) = radio.problem() => t(problem).to_string(),
            Some(radio) if radio.is_connected() => match self.carries_words(radio.device) {
                Some(words) => t(&words).to_string(),
                None => t("Connected").to_string(),
            },
            Some(_) => t("Connecting").to_string(),
            None => t("Not connected").to_string(),
        };
        let version = told.and_then(|t| t["version"].as_str()).unwrap_or("?");
        let began = told.and_then(|t| t["began"].as_f64());
        let update = told.map(|t| &t["update"]);
        let newer = update.and_then(|u| u["newer"].as_str());
        let state: (SharedString, Option<u32>) = match (&problem, told, newer) {
            (Some(problem), ..) => (raw(t(problem)), Some(hue().transmit_text)),
            (None, None, _) => ("Asking the station".into(), None),
            (None, Some(_), Some(newer)) => {
                (format!("{newer} is available").into(), Some(hue().mark))
            }
            (None, Some(_), None) => ("Everything is fine".into(), Some(FINE)),
        };
        let shown = address.trim_start_matches("station://").to_string();
        let mut all = vec![("Address", raw(shown), None), ("Line", raw(line), None)];
        if told.is_some() {
            all.push(("Version", raw(format!("Perfect SDR {version}")), None));
            if let Some(began) = began {
                let since = format!("{} {} UTC", date_at(began), &clock_at(began)[..5]);
                all.push(("Runs since", raw(since), None));
            }
        }
        all.push(("Condition", state.0, state.1));
        let chosen = self.manage.part;
        let mut parts: Vec<Stateful<Div>> = Part::ALL
            .into_iter()
            .map(|(part, label)| {
                let on = !phone() && part == chosen;
                let about = raw(self.station_part_words(part, told));
                if !phone() {
                    return crate::tablet::chip(("station part", part as usize), label, on)
                        .on_click(Self::act(cx, move |s| s.show_station_part(part)));
                }
                part_line(
                    ("station part", part as usize),
                    part.picture(),
                    label,
                    about,
                    on,
                )
                .on_click(Self::act(cx, move |s| s.show_station_part(part)))
            })
            .collect();
        let recordings = match phone() {
            true => part_line(
                "recordings there",
                "folder",
                "Recordings",
                "What it has recorded, and what it will",
                false,
            ),
            false => crate::tablet::chip("recordings there", "Recordings", false),
        };
        parts.push(recordings.on_click(Self::act(cx, |s| {
            s.choose_station_place(s.manage.open.clone());
            s.show_recordings();
        })));
        let mut deeds = Vec::new();
        if told.is_some_and(|t| t["restarts"] == true) && problem.is_none() {
            deeds.push(
                button("restart station", "Restart", false)
                    .on_click(Self::act(cx, |s| {
                        s.ask_away("The station starts again", "restart", Value::Null)
                    }))
                    .into_any_element(),
            );
        }
        let connection = known.map(|(i, mut known)| {
            known.name = self.open_station_name();
            sheet("This station")
                .flex_none()
                .child(self.station_line(i, known, false, cx))
                .children(self.station_radios(i, &address, cx))
        });
        let alone = |words: SharedString, color: Option<u32>| {
            let words = div()
                .w_full()
                .when_some(color, |d, color| d.text_color(rgb(color)))
                .child(words);
            sheet("Managing it")
                .flex_none()
                .child(words)
                .into_any_element()
        };
        let mut cards: Vec<AnyElement> = Vec::new();
        let mut bar = None;
        match (problem, told) {
            (Some(problem), _) => {
                cards.extend(connection.map(|c| c.into_any_element()));
                cards.push(alone(raw(t(&problem)), Some(hue().transmit_text)));
            }
            (None, None) => {
                cards.extend(connection.map(|c| c.into_any_element()));
                let is_asked = self.told().is_none();
                let why = match is_asked {
                    true => "Asking the station",
                    false => "Only its owner can manage a station, and it has to be up to date",
                };
                cards.push(alone(why.into(), None));
            }
            (None, Some(told)) => {
                let by_hand = "This is set at the station itself, in its app or its file";
                let has_setup = told["setup"].is_object();
                match chosen {
                    Part::Overview => {
                        cards.extend(connection.map(|c| c.into_any_element()));
                        let version = sheet("Version")
                            .child(two_lines(
                                format!("Perfect SDR {version}"),
                                match began {
                                    Some(began) => format!(
                                        "Runs since {} {} UTC",
                                        date_at(began),
                                        &clock_at(began)[..5]
                                    ),
                                    None => String::new(),
                                },
                            ))
                            .children(self.update_line(&told["update"], cx));
                        let welcome = sheet(self.label("Welcome text", WELCOME, cx))
                            .child(self.welcome_line(cx));
                        let mut both = vec![version];
                        both.extend(self.setup_lines(&told["setup"], cx));
                        cards.push(beside_each_other(both).into_any_element());
                        cards.push(welcome.flex_none().into_any_element());
                    }
                    Part::Receivers => cards.push(match has_setup {
                        true => self.receiver_lines(&told["setup"], cx).into_any_element(),
                        false => alone(by_hand.into(), None),
                    }),
                    Part::People => {
                        cards.push(self.people_lines(&told["users"], cx).into_any_element())
                    }
                    Part::Public => cards.push(alone(by_hand.into(), None)),
                    Part::Journal => {
                        cards.push(Self::journal_lines(&told["lines"]).into_any_element())
                    }
                }
                if has_setup && matches!(chosen, Part::Overview | Part::Receivers) {
                    let changed: Vec<String> = self
                        .setup_changes()
                        .into_iter()
                        .map(|c| t(c).to_string())
                        .collect();
                    bar = Some(save_bar(
                        raw(changed.join(", ")),
                        button("discard setup", "Discard", Lit::No)
                            .named("Discard what is not saved")
                            .on_click(Self::act(cx, Self::discard_setup)),
                        button("save setup", "Save and restart", MAIN)
                            .on_click(Self::act(cx, Self::save_setup)),
                    ));
                }
            }
        }
        Managed {
            back: "\u{2039} My stations".into(),
            title: raw(self.open_station_name()),
            deeds,
            facts: facts(all),
            problems: Vec::new(),
            parts,
            cards,
            bar,
        }
    }

    fn welcome_line(&self, cx: &mut Context<Self>) -> Div {
        row()
            .w_full()
            .gap(px(8.0))
            .child(div().flex_1().min_w_0().child(self.field(
                WELCOME,
                "Everybody reads it who connects",
                cx,
            )))
            .child(
                button("save welcome", "Save", false)
                    .flex_none()
                    .on_click(Self::act(cx, Self::save_welcome)),
            )
    }

    /// Who else may use it, and the line for somebody new.
    fn people_lines(&self, users: &Value, cx: &mut Context<Self>) -> Div {
        let users = users.as_array().into_iter().flatten().enumerate();
        let users: Vec<Div> = users.map(|(i, u)| self.person(i, u, cx)).collect();
        let new = column()
            .w_full()
            .gap(px(6.0))
            .child(
                row()
                    .w_full()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(self.field(
                        NEW,
                        "Name of somebody new",
                        cx,
                    )))
                    .child(
                        button("add person", "Add", MAIN)
                            .flex_none()
                            .on_click(Self::act(cx, Self::add_person)),
                    ),
            )
            .child(Self::right_chips(
                ("new right", 0),
                "Name of somebody new",
                self.manage.rights.0,
                cx,
                |s, rights| s.manage.rights = NewRights(rights),
            ));
        sheet(self.label("Who else may use it", PEOPLE, cx))
            .flex_none()
            .children(users)
            .child(bold("Somebody new").pt(px(8.0)))
            .child(new)
    }

    fn journal_lines(lines: &Value) -> Div {
        let lines = lines.as_array().into_iter().flatten();
        let lines = lines.map(|line| {
            let time = line["time"].as_f64().unwrap_or(0.0);
            row()
                .w_full()
                .items_start()
                .gap(px(10.0))
                .text_size(px(small()))
                .child(
                    dim(SharedString::from(clock_at(time)[..5].to_string()))
                        .flex_none()
                        .w(px(40.0)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(raw(line["text"].as_str().unwrap_or_default())),
                )
        });
        let lines: Vec<Div> = lines.collect();
        let words = match lines.is_empty() {
            true => "The station has written down nothing yet",
            false => "What the station has written down, UTC",
        };
        sheet(words).flex_none().children(lines)
    }

    /// The receivers that are plugged in there and those it was told of, each with a switch.
    fn receiver_lines(&self, setup: &Value, cx: &mut Context<Self>) -> Div {
        let all = self.takes_all();
        let line = |name: SharedString, about: SharedString| {
            row()
                .w_full()
                .min_h(px(tap(50.0)))
                .px(px(12.0))
                .gap(px(12.0))
                .rounded(px(9.0))
                .bg(rgb(hue().button))
                .child(two_lines(name, about))
        };
        let mut rows = Vec::new();
        for (i, (address, name, is_there)) in self.receivers_there(setup).into_iter().enumerate() {
            let is_usb = usb::is_address(&address);
            let on = self.manage.radios.contains(&address) || all && is_usb && is_there;
            let about = match (is_usb, is_there) {
                (true, true) => format!("{}, USB", raw(&address)),
                (true, false) => format!("{}, not plugged in", raw(&address)),
                _ => format!("{}, network", raw(&address)),
            };
            let told = if on { "In use" } else { "Not in use" };
            rows.push(
                line(raw(&name), about.into()).child(
                    button(("station receiver", i), told, on)
                        .flex_none()
                        .pressed(on)
                        .when(!on, |b| b.bg(rgb(hue().panel)))
                        .named(format!("{told}, {}, {address}", raw(&name)))
                        .on_click(Self::act(cx, move |s| s.toggle_station_radio(&address))),
                ),
            );
        }
        let none = rows.is_empty().then(|| {
            dim("This station does not say what is plugged in. A newer version of it does")
        });
        let every = line(
            "Every receiver on USB".into(),
            "Also one that is plugged in later. Not if another program needs one of them".into(),
        )
        .child(
            button("station takes all", if all { "On" } else { "Off" }, all)
                .flex_none()
                .pressed(all)
                .when(!all, |b| b.bg(rgb(hue().panel)))
                .named("Every receiver on USB")
                .on_click(Self::act(cx, Self::toggle_takes_all)),
        );
        let new = row()
            .w_full()
            .gap(px(8.0))
            .child(div().flex_1().min_w_0().child(self.field(
                RADIOS,
                "Such as 192.168.1.20:1234 or sdr://192.168.1.20:5555",
                cx,
            )))
            .child(
                button("add station receiver", "Add", false)
                    .flex_none()
                    .on_click(Self::act(cx, Self::add_station_radio)),
            );
        sheet(self.label("Which receivers it uses", RADIOS, cx))
            .flex_none()
            .children(rows)
            .children(none)
            .child(every)
            .child(bold("A receiver in the network of the station").pt(px(8.0)))
            .child(new)
    }

    /// Address, name and whether it is there, of all that can be chosen.
    pub fn receivers_there(&self, setup: &Value) -> Vec<(String, String, bool)> {
        let plugged = setup["plugged"].as_array().into_iter().flatten();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let mut all: Vec<_> = plugged
            .map(|p| (text(&p["address"]), text(&p["name"]), true))
            .collect();
        for address in self.manage.radios.iter().chain(&self.manage.gone) {
            if address != ALL && all.iter().all(|a| a.0 != *address) {
                let name = match usb::is_address(address) {
                    true => usb::describe(address).0,
                    false => "Network receiver",
                };
                all.push((address.clone(), crate::words::t(name).to_string(), false));
            }
        }
        all
    }

    fn takes_all(&self) -> bool {
        self.manage.radios.iter().any(|r| r == ALL)
    }

    /// Those on USB that are plugged in at the station now.
    fn plugged_there(&self) -> Vec<String> {
        let told = self.told().map(|t| &t.0["station"]["setup"]["plugged"]);
        let plugged = told.and_then(Value::as_array).into_iter().flatten();
        let address = |p: &Value| p["address"].as_str().map(String::from);
        plugged.filter_map(address).collect()
    }

    pub fn toggle_takes_all(&mut self) {
        match self.takes_all() {
            // What it used until now stays in use.
            true => {
                self.manage.radios.retain(|r| r != ALL);
                for radio in self.plugged_there() {
                    self.choose_station_radio(radio);
                }
            }
            false => {
                self.manage.radios.retain(|r| !usb::is_address(r));
                self.manage.radios.insert(0, ALL.into());
            }
        }
    }

    fn choose_station_radio(&mut self, radio: String) {
        self.manage.gone.retain(|r| *r != radio);
        if !self.manage.radios.contains(&radio) {
            self.manage.radios.push(radio);
        }
    }

    pub fn toggle_station_radio(&mut self, radio: &str) {
        if self.takes_all() && usb::is_address(radio) {
            self.toggle_takes_all();
        }
        match self.manage.radios.iter().position(|r| r == radio) {
            Some(place) => {
                self.manage.radios.remove(place);
                // It stays in the list, to be chosen again.
                self.manage.gone.push(radio.into());
            }
            None => self.choose_station_radio(radio.into()),
        }
    }

    /// Takes the typed address into the list.
    pub fn add_station_radio(&mut self) {
        let typed = self.text(RADIOS).trim().to_string();
        if typed.is_empty() {
            return self.edit(RADIOS);
        }
        if !typed.contains(':') || typed.contains(char::is_whitespace) {
            return self.say("This is no address. Write it like 192.168.1.20:1234");
        }
        self.choose_station_radio(typed);
        self.texts.insert(RADIOS, String::new());
        self.editing = None;
    }

    /// For other programs, which never see the codes.
    pub fn manage_command(&mut self, given: &Value) -> Result<Value, String> {
        let list = json!({"action": "list", "station": given["station"]});
        self.away_command(&list)?;
        let name = given["name"].as_str().unwrap_or_default().trim();
        let known = self.told().map(|t| t.0["station"]["users"].clone());
        let known = known.unwrap_or_default();
        let known = known.as_array().into_iter().flatten();
        let mut rights = known
            .filter(|u| u["name"] == name)
            .map(|u| u["rights"].clone())
            .next()
            .unwrap_or_else(|| NewRights::default().0.json());
        for (key, _) in RIGHTS {
            if let Some(on) = given[key].as_bool() {
                rights[key] = json!(on);
            }
        }
        let person = || match name.is_empty() {
            true => Err("This needs the name of the person"),
            false => Ok(json!({"name": name, "rights": rights})),
        };
        let action = given["action"].as_str().unwrap_or("list");
        if action != "list" {
            self.forget_last();
        }
        let changed = "The station has changed it";
        match action {
            "list" => {}
            "welcome" => {
                let text = given["text"].as_str().ok_or("This needs the text")?;
                self.ask_away(changed, "welcome", json!({"text": text}));
            }
            "add" => self.ask_away(changed, "add_user", person()?),
            "change" => self.ask_away(changed, "change_user", person()?),
            "remove" => self.ask_away(changed, "remove_user", person()?),
            "restart" => self.ask_away("The station starts again", "restart", Value::Null),
            "setup" => {
                let mut with = json!({});
                for key in ["name", "radios", "tailscale"] {
                    if !given[key].is_null() {
                        with[key] = given[key].clone();
                    }
                }
                self.ask_away("The station starts again", "setup", with);
            }
            "look_for_update" => self.ask_away("Looking", "look_for_update", Value::Null),
            "update" => self.ask_away(
                "The station installs it and starts again",
                "update",
                Value::Null,
            ),
            _ => return Err(
                "action is list, welcome, add, change, remove, setup, restart, look_for_update or update"
                    .into(),
            ),
        }
        let told = self.away_command(&json!({"action": "list"}))?;
        let mut answer = json!({"about": told["now"]["station"]});
        for key in ["station", "address", "loading", "problem", "last"] {
            answer[key] = told[key].clone();
        }
        Ok(answer)
    }
}
