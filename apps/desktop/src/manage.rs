// SPDX-License-Identifier: MPL-2.0

//! What the owner of a remote station looks after from the app: who else may use it, what everybody reads who connects,
//! what it has written down, its name, receivers and Tailscale, and a new start.
//!
//! It stands below the station on the page Remote access, and goes over the line of `away.rs`.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};
use perfect_sdr_remote::Rights;
use serde_json::{Value, json};

use crate::phone::kit::two_lines;
use crate::records::Ask;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// In the search and in the help.
pub const PAGE: &str = "Manage a station";
pub const WELCOME: &str = "Welcome text of the station";
/// The name of somebody new.
pub const NEW: &str = "New person at the station";
/// What the info button explains.
pub const PEOPLE: &str = "People at the station";

pub const NAME: &str = "Name of the station";
/// Its receivers, with spaces between them.
pub const RADIOS: &str = "Receivers of the station";
pub const TAILSCALE: &str = "Tailscale at the station";

/// Lines of the journal that are shown.
const LINES: usize = 12;
const RIGHTS: [(&str, &str); 3] = [
    ("tunes", "Move the band"),
    ("records", "Recordings"),
    ("transmits", "Transmit"),
];

#[derive(Default)]
pub struct Manage {
    /// The station whose lines are open.
    open: Option<String>,
    /// Whether the fields have what the station has said.
    filled: bool,
    /// Tailscale at the station, as it will be after a restart.
    tailscale: bool,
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
    /// Whether the lines of a station are on the screen.
    pub fn manages(&self) -> bool {
        self.manage.open.is_some() && self.is_remote_open()
    }

    /// Opens the lines of this station, or closes them.
    fn press_manage(&mut self, address: &str) {
        if self.manage.open.as_deref() == Some(address) {
            self.manage.open = None;
            return;
        }
        self.manage = Manage {
            open: Some(address.into()),
            ..Default::default()
        };
        self.choose_station_place(Some(address.into()));
    }

    /// Opens the page with the first station that is known.
    pub fn show_manage(&mut self) {
        self.show_remote();
        match self.places().into_iter().next() {
            Some((address, _)) if self.manage.open.is_none() => self.press_manage(&address),
            Some(_) => {}
            None => self.say("Add a remote station first"),
        }
    }

    /// Fills in what the station has said, once. Runs with every refresh.
    pub fn follow_manage(&mut self) {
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
            let radios: Vec<&str> = radios.filter_map(Value::as_str).collect();
            self.texts.insert(RADIOS, radios.join(" "));
            let name = setup["name"].as_str().unwrap_or_default();
            self.texts.insert(NAME, name.into());
            self.manage.tailscale = setup["tailscale"] == true;
        }
    }

    pub fn save_setup(&mut self) {
        let radios = self.text(RADIOS).replace([',', ';'], " ");
        let radios: Vec<&str> = radios.split_whitespace().collect();
        let with = json!({
            "name": self.text(NAME).trim(),
            "radios": radios,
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
        let on = self.manage.open.as_deref() == Some(address);
        let address = address.to_string();
        button(("manage station", i), "Manage", on)
            .flex_none()
            .on_click(Self::act(cx, move |s| s.press_manage(&address)))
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
            return Some(row().w_full().child(dim(why.to_string())));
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

    /// Its name, receivers and Tailscale. Nothing if they are not to be changed from here.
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
            column()
                .w_full()
                .gap(px(8.0))
                .child(field(NAME, "Remote station", cx))
                .child(field(
                    RADIOS,
                    "all, or addresses with spaces between them",
                    cx,
                ))
                .child(
                    column()
                        .w_full()
                        .gap(px(4.0))
                        .child(self.label(TAILSCALE, TAILSCALE, cx))
                        .child(tailscale),
                )
                .child(
                    row().w_full().child(
                        button("save setup", "Save and restart", false)
                            .flex_none()
                            .on_click(Self::act(cx, Self::save_setup)),
                    ),
                ),
        )
    }

    /// Everything about the station whose lines are open. Nothing for the others.
    pub fn manage_lines(&self, address: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.manage.open.as_deref() != Some(address) {
            return None;
        }
        let page = column()
            .w_full()
            .pl(px(34.0))
            .pr(px(12.0))
            .py(px(6.0))
            .gap(px(8.0));
        let told = self.told().map(|t| &t.0["station"]);
        if let Some(problem) = self.away_problem() {
            let problem = div()
                .text_color(rgb(hue().transmit_text))
                .child(problem.to_string());
            return Some(page.child(problem).into_any_element());
        }
        let Some(told) = told else {
            return Some(page.child(dim("Asking the station")).into_any_element());
        };
        if !told.is_object() {
            let why = "Only its owner can manage a station, and it has to be up to date";
            return Some(page.child(dim(why)).into_any_element());
        }
        let began = told["began"].as_f64().unwrap_or(0.0);
        let version = told["version"].as_str().unwrap_or_default();
        let facts = row()
            .w_full()
            .gap(px(8.0))
            .child(two_lines(
                format!("Perfect SDR {version}"),
                format!(
                    "Runs since {} {} UTC",
                    date_at(began),
                    &clock_at(began)[..5]
                ),
            ))
            .children((told["restarts"] == true).then(|| {
                button("restart station", "Restart", false)
                    .flex_none()
                    .on_click(Self::act(cx, |s| {
                        s.ask_away("The station starts again", "restart", Value::Null)
                    }))
            }));
        let update = self.update_line(&told["update"], cx);
        let setup = self.setup_lines(&told["setup"], cx);
        let welcome = column()
            .w_full()
            .gap(px(4.0))
            .child(self.label("Welcome text", WELCOME, cx))
            .child(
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
                    ),
            );
        let public = self.page_lines(&told["page"], &told["moving"], cx);
        let users = told["users"].as_array().into_iter().flatten().enumerate();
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
        let lines = told["lines"].as_array().into_iter().flatten().take(LINES);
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
        let journal = (!lines.is_empty()).then(|| {
            column()
                .w_full()
                .gap(px(3.0))
                .child(dim("What the station has written down, UTC"))
                .children(lines)
        });
        Some(
            page.child(facts)
                .children(update)
                .child(welcome)
                .child(self.label("Who else may use it", PEOPLE, cx))
                .children(users)
                .child(new)
                .children(public)
                .children(setup)
                .children(journal)
                .into_any_element(),
        )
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
