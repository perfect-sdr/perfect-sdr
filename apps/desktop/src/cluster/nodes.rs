// SPDX-License-Identifier: MPL-2.0

//! The nodes of the DX cluster: which there are, the own ones, what they are told when the app signs in, and how the
//! connections are.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use perfect_sdr_cluster::order;
use perfect_sdr_cluster::text::KeptNode;
use perfect_sdr_cluster::{
    First, KnownNode, Login, Node, Person, Software, State, built_in, read_nodes,
};

use super::alarms::CLEAR;
use super::parts::{Part, Press, Row};
use super::{ADDRESS, COMMANDS, LINE, Question, SKIMMERS, SWITCH};
use crate::cards;
use crate::config;
use crate::station::*;
use crate::words::raw;

/// The list that opens beside the switch.
pub const LIST: &str = "Cluster node";

const SSID: &str = "Cluster SSID";
pub const NEXT: &str = "Next SSID if the name is taken";
const SPOTS: &str = "First spots";
pub const MINE: &str = "First spots by my filter on the node";
const ANNOUNCEMENTS: &str = "First announcements";
const WWV: &str = "First WWV reports";
const WCY: &str = "First WCY reports";
pub const PERSON: &str = "Tell the node who I am";

/// Of the chosen node, of all without one, and of the node that is being changed. In the file with the other passwords.
pub const PASSWORD: &str = "Cluster password";
pub const USUAL_PASSWORD: &str = "Default cluster password";
pub const EDIT_PASSWORD: &str = "Node password";

// The page of one own node.
const TITLE: &str = "Node title";
const PLACE: &str = "Node address";
const USER: &str = "Node user name";
const CALL: &str = "Node callsign";
const EDIT_SSID: &str = "Node SSID";
/// The page with all of them.
const FIND: &str = "Find a node";

/// None of them is a setting.
pub const TYPED: [&str; 6] = [TITLE, PLACE, USER, CALL, EDIT_SSID, FIND];
pub const TEXTS: [&str; 8] = [
    TITLE,
    PLACE,
    USER,
    CALL,
    FIND,
    PASSWORD,
    USUAL_PASSWORD,
    EDIT_PASSWORD,
];
pub const OPTIONS: [(&str, &str); 6] = [
    (SSID, NONE),
    (SPOTS, NONE),
    (ANNOUNCEMENTS, NONE),
    (WWV, NONE),
    (WCY, NONE),
    (EDIT_SSID, NONE),
];

const NONE: &str = "None";
const SSIDS: [&str; 16] = [
    NONE, "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];
const SPOT_COUNTS: [&str; 6] = [NONE, "10", "25", "50", "100", "200"];
const COUNTS: [&str; 5] = [NONE, "5", "10", "25", "50"];

/// The newest list of public nodes.
pub const NEWEST: &str =
    "https://raw.githubusercontent.com/perfect-sdr/perfect-sdr/main/crates/cluster/data/nodes.txt";
/// So many nodes are shown before somebody wants to see all.
const SHOWN: usize = 6;
/// So many lines of the node are shown.
const LINES: usize = 14;

pub const HELP: &[(&str, &str)] = &[
    (
        LIST,
        "The node that is used first: spots of your own and commands go there. Own nodes are at the top of the list.",
    ),
    (
        SSID,
        "A number behind your callsign, as in Q1ABC-2. With it several programs can use the same node at a time.",
    ),
    (
        NEXT,
        "If somebody with your callsign is on the node already, the app signs in with the next number behind it.",
    ),
    (
        SPOTS,
        "Asks the node for this many earlier spots after signing in. They ring no alarm.",
    ),
    (
        MINE,
        "Asks only for the earlier spots that fit the filter you have set on the node (sh/mydx). Not every node knows that.",
    ),
    (
        ANNOUNCEMENTS,
        "Asks the node for this many earlier announcements after signing in.",
    ),
    (
        WWV,
        "Asks the node for this many earlier reports about the sun from WWV after signing in.",
    ),
    (
        WCY,
        "Asks the node for this many earlier reports about the sun from DK0WCY after signing in.",
    ),
    (
        PERSON,
        "Sends the name and the place from Callsign and place, and your grid locator. Everybody on the cluster can read them. Off by default.",
    ),
    (
        PASSWORD,
        "For the chosen node, if it wants one. Every address has its own. It is kept in a file on this device that only you can read, and sent without encryption, so never use one that opens something else.",
    ),
    (
        USUAL_PASSWORD,
        "For every node that asks for a password and has none of its own here.",
    ),
    (
        EDIT_PASSWORD,
        "The password of this node, if it wants one. It is sent without encryption.",
    ),
    (TITLE, "How you call this node in the list."),
    (
        PLACE,
        "Name or address of the node, with the port behind a colon.",
    ),
    (
        USER,
        "Only for a service that wants another name than a callsign, such as HamAlert.",
    ),
    (
        CALL,
        "Another callsign for this node. Empty means the one from the settings.",
    ),
    (
        EDIT_SSID,
        "The number behind the callsign on this node. None means the one for all nodes.",
    ),
    (
        FIND,
        "A part of the name, the country, the address or the software.",
    ),
    (
        "Connected too",
        "Stays connected to this node beside the chosen one. What several nodes send is listed once.",
    ),
    (
        "Load the newest list",
        "Loads the list of public nodes from the page of this program on GitHub. Nothing about you is sent.",
    ),
];

/// What the app knows about nodes.
#[derive(Default)]
pub struct Book {
    known: Vec<KnownNode>,
    question: Question,
    /// By address.
    pub passwords: BTreeMap<String, String>,
    /// The address whose password is in the field.
    shown: Option<String>,
    /// The own node that is being changed.
    open: Option<usize>,
    /// Whether all nodes are listed.
    all: bool,
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        SSID | EDIT_SSID => Some(SSIDS.to_vec()),
        SPOTS => Some(SPOT_COUNTS.to_vec()),
        ANNOUNCEMENTS | WWV | WCY => Some(COUNTS.to_vec()),
        _ => None,
    }
}

/// The list that was loaded last.
fn file() -> Option<PathBuf> {
    Some(config::folder()?.join("nodes.txt"))
}

/// A newer app has a newer list with it, so a loaded one counts only for the version that loaded it.
fn mark() -> String {
    format!("# Loaded by {}\n", crate::VERSION)
}

fn read_known() -> Vec<KnownNode> {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok());
    let loaded = text.filter(|t| t.starts_with(&mark()));
    let loaded = loaded.map(|t| read_nodes(&t)).filter(|n| !n.is_empty());
    loaded.unwrap_or_else(built_in)
}

/// A service with its own rules that only sends spots.
fn only_sends(node: &Node) -> bool {
    let address = node.login().address.to_lowercase();
    node.is_beacons() || address.contains("hamalert.org")
}

fn same_address(one: &str, other: &str) -> bool {
    one.trim().eq_ignore_ascii_case(other.trim())
}

impl Station {
    /// The nodes to be connected, the chosen one first.
    pub(super) fn wanted_nodes(&self, call: &str) -> Vec<Login> {
        let chosen = self.text(ADDRESS).trim();
        let own = &self.cluster.kept.nodes;
        let mut all = vec![self.login_for(chosen, call, true)];
        let others = own.iter().filter(|n| n.on && !n.address.is_empty());
        for node in others {
            if all.iter().all(|l| !same_address(&l.address, &node.address)) {
                all.push(self.login_for(node.address.trim(), call, false));
            }
        }
        all
    }

    fn login_for(&self, address: &str, call: &str, first: bool) -> Login {
        let nodes = &self.cluster.kept.nodes;
        let own = nodes.iter().find(|n| same_address(&n.address, address));
        let count = |name| self.option(name).parse().unwrap_or(0);
        let user = own.map(|n| n.user.trim()).filter(|u| !u.is_empty());
        let other = own.and_then(|n| n.call.as_deref()).map(str::trim);
        let call = user.or(other.filter(|c| !c.is_empty())).unwrap_or(call);
        let commands = self.text(COMMANDS).split(';').map(str::trim);
        let commands = commands.filter(|c| first && !c.is_empty());
        let person = match self.is_on(PERSON) {
            true => Person {
                name: self.text(cards::OWN[0].0).trim().into(),
                qth: self.text(cards::OWN[1].0).trim().into(),
                grid: self.text("Grid locator").trim().into(),
            },
            false => Person::default(),
        };
        Login {
            address: address.into(),
            call: call.into(),
            ssid: own
                .and_then(|n| n.ssid)
                .or_else(|| self.option(SSID).parse().ok()),
            password: self.node_password(address),
            commands: commands.map(Into::into).collect(),
            first: First {
                spots: count(SPOTS),
                mine: self.is_on(MINE),
                announcements: count(ANNOUNCEMENTS),
                wwv: count(WWV),
                wcy: count(WCY),
            },
            person,
            skimmers: self.is_on(SKIMMERS),
            next_ssid: self.is_on(NEXT),
        }
    }

    fn node_password(&self, address: &str) -> String {
        let own = self.cluster.book.passwords.get(&key(address));
        own.map_or_else(|| self.text(USUAL_PASSWORD), String::as_str)
            .into()
    }

    /// Spots and commands go to the first node that passes them on.
    pub(super) fn talking_node(&self) -> Result<&Node, String> {
        let nodes = &self.cluster.nodes;
        if nodes.is_empty() {
            return Err("The DX cluster is off".into());
        }
        let found = nodes.iter().find(|n| !only_sends(n));
        found.ok_or("Choose a node of the DX cluster, because this service only sends spots".into())
    }

    pub(super) fn follow_book(&mut self, now: f64) {
        if self.cluster.book.known.is_empty() {
            self.cluster.book.known = read_known();
        }
        if let Some(answer) = self.cluster.book.question.answered() {
            let done = answer.and_then(|text| self.take_list(&text));
            self.cluster.book.question.heard = Some(now);
            match done {
                Ok(count) => self.say(format!("{count} nodes loaded")),
                Err(e) => self.complain("cluster", format!("The list was not loaded: {e}")),
            }
        }
        self.apply_node(false);
        self.follow_password();
    }

    fn take_list(&mut self, text: &str) -> Result<usize, String> {
        let nodes = read_nodes(text);
        if nodes.is_empty() {
            return Err("the answer makes no sense".into());
        }
        if let Some(file) = file() {
            config::write_private(&file, &(mark() + text)).map_err(|e| e.to_string())?;
        }
        self.cluster.book.known = nodes;
        Ok(self.cluster.book.known.len())
    }

    /// Loads the newest list of public nodes.
    pub fn load_nodes(&mut self) {
        let book = &mut self.cluster.book;
        if book.question.answer.is_none() {
            book.question
                .ask(self.cluster.servers.nodes.clone(), now(), 0.0);
        }
    }

    /// The password in the field belongs to the address in the field.
    fn follow_password(&mut self) {
        if [ADDRESS, PASSWORD].iter().any(|f| self.editing == Some(*f)) {
            return;
        }
        let address = key(self.text(ADDRESS));
        let book = &mut self.cluster.book;
        let there = book.passwords.get(&address).cloned().unwrap_or_default();
        if book.shown.as_ref() != Some(&address) {
            book.shown = Some(address);
            self.texts.insert(PASSWORD, there);
        } else if self.text(PASSWORD) != there {
            let typed = self.text(PASSWORD).to_string();
            self.keep_password(&address, typed);
        }
    }

    fn keep_password(&mut self, address: &str, password: String) {
        if address.is_empty() {
            return;
        }
        // The same one can stand on both pages.
        let open = self.cluster.book.open;
        let open = open.and_then(|at| self.cluster.kept.nodes.get(at));
        if open.is_some_and(|n| key(&n.address) == address) {
            self.texts.insert(EDIT_PASSWORD, password.clone());
        }
        self.cluster.book.shown = None;
        let passwords = &mut self.cluster.book.passwords;
        match password.is_empty() {
            true => _ = passwords.remove(address),
            false => _ = passwords.insert(address.into(), password),
        }
    }

    /// The name of a node: the own title, or that in the list, or its address.
    fn node_title(&self, address: &str) -> String {
        let own = self.cluster.kept.nodes.iter();
        let own = own.map(|n| (&n.title, &n.address));
        let known = self.cluster.book.known.iter();
        let known = known.map(|n| (&n.title, &n.address));
        let mut all = own.chain(known);
        let found = all.find(|n| same_address(n.1, address) && !n.0.is_empty());
        found.map_or(address.trim(), |n| n.0.as_str()).into()
    }

    pub fn chosen_node_title(&self) -> String {
        match self.text(ADDRESS).trim() {
            "" => "None".into(),
            address => raw(self.node_title(address)).into(),
        }
    }

    pub fn use_node(&mut self, address: &str) {
        self.texts.insert(ADDRESS, address.trim().into());
        self.unsaved = true;
    }

    /// The names in the list beside the switch: own nodes, then the public ones.
    pub fn node_choices(&self) -> Vec<(String, String)> {
        let own = self.cluster.kept.nodes.iter();
        let own = own.map(|n| (raw(&n.title).to_string(), n.address.clone()));
        let is_own = |a: &str| {
            let mut own = self.cluster.kept.nodes.iter();
            own.any(|n| same_address(&n.address, a))
        };
        let known = self.cluster.book.known.iter();
        let known = known.filter(|n| !is_own(&n.address));
        let known = known.map(|n| (known_title(n), n.address.clone()));
        own.chain(known).collect()
    }

    /// Title and address of all nodes, the own ones first.
    pub fn known_nodes(&self) -> Vec<(String, String)> {
        let own = self.cluster.kept.nodes.iter();
        let own = own.map(|n| (n.title.clone(), n.address.clone()));
        let known = self.cluster.book.known.iter();
        own.chain(known.map(|n| (n.title.clone(), n.address.clone())))
            .collect()
    }

    pub fn is_chosen_node(&self, address: &str) -> bool {
        same_address(self.text(ADDRESS), address)
    }

    // One own node

    pub fn open_node(&mut self, at: usize) {
        self.apply_node(true);
        let Some(node) = self.cluster.kept.nodes.get(at).cloned() else {
            return;
        };
        self.cluster.book.open = Some(at);
        self.show_node(&node);
        self.open_node_page();
    }

    fn show_node(&mut self, node: &KeptNode) {
        let passwords = &self.cluster.book.passwords;
        let password = passwords.get(&key(&node.address)).cloned();
        for (name, text) in [
            (TITLE, node.title.clone()),
            (PLACE, node.address.clone()),
            (USER, node.user.clone()),
            (CALL, node.call.clone().unwrap_or_default()),
            (EDIT_PASSWORD, password.unwrap_or_default()),
        ] {
            self.texts.insert(name, text);
        }
        self.options.insert(EDIT_SSID, ssid_label(node.ssid));
    }

    /// Takes over what was typed and chosen for the node that is open.
    pub(super) fn apply_node(&mut self, at_once: bool) {
        let Some(at) = self.cluster.book.open else {
            return;
        };
        let typing = |f: &str| TYPED.contains(&f) || f == EDIT_PASSWORD;
        if self.editing.is_some_and(typing) && !at_once {
            return;
        }
        let Some(old) = self.cluster.kept.nodes.get(at).cloned() else {
            self.cluster.book.open = None;
            return;
        };
        let text = |name| self.text(name).trim().to_string();
        let mut node = old.clone();
        (node.address, node.user) = (text(PLACE), text(USER));
        node.call = Some(text(CALL).to_uppercase()).filter(|c| !c.is_empty());
        if self.option(EDIT_SSID) != ssid_label(old.ssid) {
            node.ssid = self.option(EDIT_SSID).parse().ok();
        }
        let title = text(TITLE);
        if !title.is_empty() && title != old.title {
            node.title = title;
        }
        let password = self.text(EDIT_PASSWORD).to_string();
        let kept = self.cluster.book.passwords.get(&key(&node.address));
        if kept.map_or("", String::as_str) != password {
            self.keep_password(&key(&node.address), password);
        }
        if node != old {
            // The chosen node stays the chosen one with another address.
            if self.is_chosen_node(&old.address) && !old.address.is_empty() {
                self.use_node(&node.address.clone());
                self.cluster.book.shown = None;
            }
            self.put_node(at, node);
        }
    }

    /// Puts a node in the place of another one. Its title becomes one that no other has.
    fn put_node(&mut self, at: usize, mut node: KeptNode) {
        let mut others = self.cluster.kept.nodes.clone();
        others.remove(at);
        let last = order::add(&mut others, node.clone());
        node.title = others[last].title.clone();
        self.cluster.kept.nodes[at] = node.clone();
        self.write_kept();
        if self.cluster.book.open == Some(at) {
            self.texts.insert(TITLE, node.title);
        }
    }

    pub fn add_node(&mut self) {
        let at = self.insert_node(KeptNode {
            title: "Own node".into(),
            ..KeptNode::default()
        });
        self.open_node(at);
    }

    fn insert_node(&mut self, node: KeptNode) -> usize {
        self.know_kept();
        let at = order::add(&mut self.cluster.kept.nodes, node);
        self.write_kept();
        at
    }

    /// Adds a node, or changes the one with this title.
    pub fn save_node(&mut self, title: &str, node: KeptNode, password: Option<String>) -> usize {
        self.know_kept();
        self.apply_node(true);
        let nodes = &self.cluster.kept.nodes;
        let address = node.address.clone();
        let at = match nodes.iter().position(|n| n.title == title) {
            Some(at) => {
                self.put_node(at, node);
                at
            }
            None => self.insert_node(node),
        };
        if let Some(password) = password {
            self.keep_password(&key(&address), password);
        }
        if self.cluster.book.open == Some(at) {
            let node = self.cluster.kept.nodes[at].clone();
            self.show_node(&node);
        }
        at
    }

    pub fn delete_node(&mut self, at: usize) {
        self.apply_node(true);
        self.cluster.book.open = None;
        if order::remove(&mut self.cluster.kept.nodes, at).is_some() {
            self.write_kept();
        }
    }

    pub fn move_node(&mut self, at: usize, up: bool) -> usize {
        self.apply_node(true);
        let nodes = &mut self.cluster.kept.nodes;
        let now = match up {
            true => order::up(nodes, at),
            false => order::down(nodes, at),
        };
        let open = &mut self.cluster.book.open;
        *open = open.map(|o| match o {
            o if o == at => now,
            o if o == now => at,
            o => o,
        });
        self.write_kept();
        now
    }

    /// Whether a node is connected beside the chosen one. A public one becomes an own one with that.
    pub fn connect_node_too(&mut self, address: &str) {
        self.know_kept();
        self.apply_node(true);
        let nodes = &mut self.cluster.kept.nodes;
        match nodes.iter_mut().find(|n| same_address(&n.address, address)) {
            Some(node) => {
                node.on = !node.on;
                self.write_kept();
            }
            None => {
                let title = self.node_title(address);
                self.insert_node(KeptNode {
                    title,
                    address: address.into(),
                    on: true,
                    ..KeptNode::default()
                });
            }
        }
    }

    // What is shown

    /// How the connection to a node is, and whether something is wrong.
    pub fn state_words(state: State) -> (String, bool) {
        match state {
            State::Connecting => ("Connecting".into(), false),
            State::SigningIn => ("Signing in".into(), false),
            State::Connected => ("Connected".into(), false),
            State::Waiting(why) => (format!("Tries again soon: {why}"), true),
            State::Refused(why) => (why, true),
        }
    }

    /// The state of each node, with its name if there are several.
    pub fn node_states(&self) -> Vec<(String, bool)> {
        let nodes = &self.cluster.nodes;
        if nodes.len() < 2 || !self.is_on(SWITCH) {
            return vec![self.cluster_words()];
        }
        let line = |n: &Node| {
            let (words, wrong) = Self::state_words(n.state());
            let title = raw(self.node_title(&n.login().address));
            (format!("{title}: {words}"), wrong)
        };
        nodes.iter().map(line).collect()
    }

    /// Who the app is connected to and with which name, for the line above the spots.
    pub fn connection_heading(&self) -> Option<String> {
        if !self.is_on(SWITCH) {
            return None;
        }
        let nodes = &self.cluster.nodes;
        let mut there = nodes.iter().filter(|n| n.state() == State::Connected);
        let Some(node) = there.next() else {
            return Some(self.cluster_words().0);
        };
        let title = raw(self.node_title(&node.login().address));
        let mut words = format!("{} on {title}", raw(node.name()));
        if let Some(software) = node.software() {
            words += &format!(", {}", software.label());
        }
        match there.count() {
            0 => Some(words),
            more => Some(format!("{words}, and {more} more")),
        }
    }

    /// Which software sends the spots of skimmers when it is asked.
    pub fn skimmer_hint(&self) -> String {
        let address = self.text(ADDRESS);
        let known = self.cluster.book.known.iter();
        let known = known.clone().find(|n| same_address(&n.address, address));
        let node = self.cluster.nodes.first();
        let software = node
            .and_then(Node::software)
            .or(known.and_then(|n| n.software));
        match software {
            _ if node.is_some_and(Node::is_beacons) => {
                "This server has nothing but skimmer spots.".into()
            }
            Some(Software::ArCluster) => {
                "AR-Cluster has one filter for everything. This switch replaces the one you have set there.".into()
            }
            Some(s) => format!("{} turns them on and off by itself.", s.label()),
            None => "Works with DXSpider, CC Cluster and AR-Cluster.".into(),
        }
    }

    /// The page with the connection and all nodes.
    pub fn node_parts(&self) -> Vec<Part> {
        let mut parts = vec![Part::Switch(SWITCH, SWITCH)];
        let states = self.node_states().into_iter();
        parts.extend(states.map(|(words, wrong)| Part::Words(words.into(), wrong)));
        let mut lines = self.cluster_lines();
        let said = lines.split_off(lines.len().saturating_sub(LINES));
        if !said.is_empty() {
            parts.push(Part::Lines(said));
        }
        if self.is_on(SWITCH) {
            parts.push(Part::Field("Send a command", LINE, "sh/dx 20"));
            parts.push(Part::Buttons(vec![
                Press::new("Send command", Self::send_typed_line).id("send line"),
            ]));
        }
        parts.push(Part::Heading("Chosen node"));
        parts.push(Part::words(self.chosen_node_title()));
        parts.push(Part::Field("Address of the node", ADDRESS, "name:port"));
        parts.push(Part::Field("Password, if it wants one", PASSWORD, "None"));
        self.own_node_parts(&mut parts);
        self.known_node_parts(&mut parts);
        parts.push(Part::Heading("After signing in"));
        parts.push(Part::Switch(SKIMMERS, SKIMMERS));
        parts.push(Part::words(self.skimmer_hint()));
        parts.push(Part::Choice(SPOTS, SPOTS));
        parts.push(Part::Switch("Only what fits my filter on the node", MINE));
        parts.push(Part::Choice(ANNOUNCEMENTS, ANNOUNCEMENTS));
        parts.push(Part::Choice(WWV, WWV));
        parts.push(Part::Choice(WCY, WCY));
        parts.push(Part::Field("Commands after signing in", COMMANDS, "None"));
        parts.push(Part::Heading("For all nodes"));
        parts.push(Part::Choice("Number behind the callsign (SSID)", SSID));
        parts.push(Part::Switch(NEXT, NEXT));
        parts.push(Part::Switch(
            "Tell the node my name, place and locator",
            PERSON,
        ));
        parts.push(Part::Switch(CLEAR, CLEAR));
        parts.push(Part::Field("Default password", USUAL_PASSWORD, "None"));
        parts
    }

    fn own_node_parts(&self, parts: &mut Vec<Part>) {
        parts.push(Part::Heading("Own nodes"));
        let nodes = self.cluster.kept.nodes.iter().enumerate();
        parts.extend(nodes.map(|(at, node)| {
            let title = raw(&node.title);
            let deed = |name: &str, picture, act: fn(&mut Station, usize)| {
                Press::new(format!("{name} {title}"), move |s| act(s, at))
                    .id(format!("{name} node {at}"))
                    .picture(picture)
            };
            let mut row = self.node_row(&title, &node.address, raw(&node.address).into(), node.on);
            row.id = format!("own node {at}").into();
            row.buttons = vec![
                deed("Change", "edit", Self::open_node),
                deed("Move up", "up", |s, at| _ = s.move_node(at, true)),
                deed("Move down", "down", |s, at| _ = s.move_node(at, false)),
                deed("Delete", "trash", Self::delete_node),
            ];
            Part::Row(row)
        }));
        parts.push(Part::Buttons(vec![
            Press::new("Add a node", Self::add_node).picture("plus"),
        ]));
    }

    fn known_node_parts(&self, parts: &mut Vec<Part>) {
        parts.push(Part::Heading("Public nodes"));
        parts.push(Part::Field("Find", FIND, "Name, country, software"));
        let book = &self.cluster.book;
        let wanted = self.text(FIND).trim().to_lowercase();
        let fits = |n: &&KnownNode| {
            let software = n.software.map_or("", Software::label);
            let skimmers = if n.skimmers { "skimmers" } else { "" };
            let texts = [&n.title, &n.country, &n.address, software, skimmers];
            texts.iter().any(|t| t.to_lowercase().contains(&wanted))
        };
        let found: Vec<_> = book.known.iter().filter(fits).collect();
        let most = match book.all || !wanted.is_empty() {
            true => found.len(),
            false => SHOWN,
        };
        let more = found.len().saturating_sub(most);
        if found.is_empty() {
            parts.push(Part::words("No node fits this."));
        }
        let own = &self.cluster.kept.nodes;
        parts.extend(found.into_iter().take(most).map(|n| {
            let same = own.iter().find(|o| same_address(&o.address, &n.address));
            let about = [
                raw(&n.country).to_string(),
                n.software.map_or(String::new(), |s| s.label().into()),
                if n.skimmers { "Skimmers" } else { "" }.into(),
            ];
            let about = about.into_iter().filter(|t| !t.is_empty());
            let about = about.collect::<Vec<_>>().join(", ");
            let on = same.is_some_and(|o| o.on);
            Part::Row(self.node_row(&raw(&n.title), &n.address, about, on))
        }));
        let mut buttons = Vec::new();
        if more > 0 {
            let label = format!("Show {more} more");
            buttons.push(Press::new(label, |s| s.cluster.book.all = true).id("all nodes"));
        }
        let asks = book.question.answer.is_some();
        let label = if asks {
            "Loading"
        } else {
            "Load the newest list"
        };
        buttons.push(
            Press::new(label, Self::load_nodes)
                .id("load nodes")
                .picture("in"),
        );
        parts.push(Part::Buttons(buttons));
    }

    fn node_row(&self, title: &str, address: &str, mut about: String, on: bool) -> Row {
        let mut nodes = self.cluster.nodes.iter();
        let node = nodes.find(|n| same_address(&n.login().address, address));
        if let Some(node) = node {
            about = format!("{}, {about}", Self::state_words(node.state()).0);
        }
        let chosen = self.is_chosen_node(address);
        let (used, other) = (address.to_string(), address.to_string());
        Row {
            id: format!("node {address}").into(),
            title: title.to_string().into(),
            about: about.into(),
            chosen,
            // The chosen one is connected anyway.
            switch: (!chosen && !address.is_empty()).then(|| {
                let turn: super::parts::Act = Rc::new(move |s| s.connect_node_too(&other));
                (format!("{title} connected too").into(), on, turn)
            }),
            open: Rc::new(move |s| s.use_node(&used)),
            buttons: Vec::new(),
        }
    }

    /// The page of the own node that is open.
    pub fn node_editor(&self) -> Vec<Part> {
        let open = self.cluster.book.open;
        let Some((at, node)) = open.and_then(|at| Some((at, self.cluster.kept.nodes.get(at)?)))
        else {
            return vec![Part::words("This node is deleted.")];
        };
        let address = node.address.clone();
        let mut parts = vec![
            Part::Field("Title", TITLE, "Own node"),
            Part::Field("Address of the node", PLACE, "name:port"),
        ];
        if !address.is_empty() {
            let used = address.clone();
            let mut buttons = vec![
                Press::new("Use this node", move |s| s.use_node(&used))
                    .on(self.is_chosen_node(&address)),
            ];
            if !self.is_chosen_node(&address) {
                let too = Press::new("Connected too", move |s| s.connect_node_too(&address));
                buttons.push(too.on(node.on));
            }
            parts.push(Part::Buttons(buttons));
        }
        parts.extend([
            Part::Heading("Signing in"),
            Part::Field("Callsign for this node", CALL, "Like everywhere"),
            Part::Choice("Number behind the callsign (SSID)", EDIT_SSID),
            Part::Field("User name", USER, "Only if it is no callsign"),
            Part::Field("Password", EDIT_PASSWORD, "None"),
            Part::Heading("Node"),
            Part::Buttons(vec![
                Press::new("Move up", move |s| _ = s.move_node(at, true)).picture("up"),
                Press::new("Move down", move |s| _ = s.move_node(at, false)).picture("down"),
                Press::new("Delete", move |s| {
                    s.delete_node(at);
                    s.close_node_page();
                })
                .picture("trash"),
            ]),
        ]);
        parts
    }
}

/// Addresses differ in nothing but large and small letters.
fn key(address: &str) -> String {
    address.trim().to_lowercase()
}

fn ssid_label(ssid: Option<u8>) -> &'static str {
    let ssid = ssid.map(|s| s.to_string());
    let found = SSIDS.iter().find(|s| Some(**s) == ssid.as_deref());
    found.unwrap_or(&NONE)
}

fn known_title(node: &KnownNode) -> String {
    match node.country.is_empty() || node.title.contains(&node.country) {
        true => raw(&node.title).into(),
        false => raw(format!("{}, {}", node.title, node.country)).into(),
    }
}
