// SPDX-License-Identifier: MPL-2.0

//! The alarms for DX spots and the nodes of the cluster for other programs. They are actions of the tool `spots`.

use perfect_sdr_cluster::text::{self, Kept};
use serde_json::{Value, json};

use super::Given;
use crate::cluster::{alarms::QUICK, ways};
use crate::station::Station;

/// The actions, for the description of the tool.
pub const ACTIONS: [&str; 17] = [
    "alarms",
    "save_alarm",
    "delete_alarm",
    "switch_alarm",
    "copy_alarm",
    "move_alarm",
    "silence",
    "test_alarms",
    "test_way",
    "test_mail",
    "nodes",
    "save_node",
    "delete_node",
    "move_node",
    "choose_node",
    "connect_node_too",
    "load_nodes",
];

impl Station {
    /// Does what is asked for, or returns nothing if the action is another one.
    pub(super) fn alarm_command(&mut self, given: &Given) -> Result<Option<Value>, String> {
        let action = given.text("action")?;
        let Some(action) = action.as_deref().filter(|a| ACTIONS.contains(a)) else {
            return Ok(None);
        };
        let title = given.text("title")?;
        let needed = || title.clone().ok_or(format!("{action} needs title"));
        let definition = given.text("definition")?;
        let definition = || {
            definition
                .clone()
                .ok_or(format!("{action} needs definition"))
        };
        let up = match given.text("to")?.as_deref() {
            None | Some("up") => true,
            Some("down") => false,
            Some(_) => return Err("to must be up or down".into()),
        };
        match action {
            "save_alarm" => {
                let text = definition()?;
                self.save_defined_alarm(title.as_deref(), &text)?;
            }
            "delete_alarm" => {
                let at = self.alarm_called(&needed()?)?;
                self.delete_alarm(at);
            }
            "switch_alarm" => {
                let at = self.alarm_called(&needed()?)?;
                self.switch_alarm(at);
            }
            "copy_alarm" => {
                let at = self.alarm_called(&needed()?)?;
                self.copy_alarm(at);
            }
            "move_alarm" => {
                let at = self.alarm_called(&needed()?)?;
                self.move_alarm(at, up);
            }
            "silence" => self.silence(match given.whole("minutes")? {
                None => ways::UNTIL_ON,
                Some(0) => ways::NOT_SILENT,
                Some(15) => "15 min",
                Some(60) => "1 h",
                Some(_) => return Err("minutes must be 0, 15 or 60".into()),
            }),
            "test_alarms" => {
                let line = given.text("line")?.ok_or("test_alarms needs line")?;
                let rung = self.try_line(&line)?.into_iter();
                let rung = rung.map(|(title, why)| json!({"title": title, "why": why}));
                return Ok(Some(json!({"would_ring": rung.collect::<Vec<_>>()})));
            }
            "test_way" => self.test_alarm(),
            "test_mail" => self.test_mail(),
            "save_node" => {
                let (kept, wrong) = text::read(&definition()?);
                let mut nodes = kept.nodes.into_iter();
                let node = nodes.next().ok_or_else(|| match wrong.is_empty() {
                    true => "There is no node in the definition".to_string(),
                    false => wrong.join(". "),
                })?;
                let title = title.unwrap_or_else(|| node.title.clone());
                self.save_node(&title, node, given.text("password")?);
            }
            "delete_node" => {
                let at = self.node_called(&needed()?)?;
                self.delete_node(at);
            }
            "move_node" => {
                let at = self.node_called(&needed()?)?;
                self.move_node(at, up);
            }
            "choose_node" | "connect_node_too" => {
                let title = needed()?;
                let all = self.known_nodes();
                let same = |n: &&(String, String)| n.0 == title || n.1 == title;
                let found = all.iter().find(same).map(|n| n.1.clone());
                let address = found.ok_or(format!("There is no node {title}"))?;
                match action {
                    "choose_node" => self.use_node(&address),
                    _ => self.connect_node_too(&address),
                }
            }
            "load_nodes" => self.load_nodes(),
            _ => {}
        }
        Ok(Some(match action.contains("node") {
            true => self.nodes_json(),
            false => self.alarms_json(),
        }))
    }

    fn save_defined_alarm(&mut self, title: Option<&str>, definition: &str) -> Result<(), String> {
        if let Some(title) = title {
            // It can get another title.
            let at = self.alarm_called(title)?;
            let (kept, wrong) = text::read(definition);
            let mut rules = kept.rules.into_iter();
            let rule = rules.next().ok_or_else(|| match wrong.is_empty() {
                true => "There is no alarm in the definition".to_string(),
                false => wrong.join(". "),
            })?;
            self.replace_alarm(at, rule);
            return Ok(());
        }
        self.read_alarms(definition, true).map(|_| ())
    }

    fn alarm_called(&self, title: &str) -> Result<usize, String> {
        let mut rules = self.cluster.kept.rules.iter();
        let at = rules.position(|r| r.title == title);
        at.ok_or(format!("There is no alarm {title}"))
    }

    fn node_called(&self, title: &str) -> Result<usize, String> {
        let mut nodes = self.cluster.kept.nodes.iter();
        let at = nodes.position(|n| n.title == title);
        at.ok_or(format!("There is no own node {title}"))
    }

    fn alarms_json(&mut self) -> Value {
        let text = self.alarms_text();
        let rules = self.cluster.kept.rules.iter();
        let titles = rules.map(|r| json!({"title": r.title, "on": r.on}));
        json!({
            "alarms": titles.collect::<Vec<_>>(),
            "on_the_screen": QUICK,
            "active": self.cluster.rules.active(),
            "silent": self.silence_words(),
            "definition": text,
        })
    }

    fn nodes_json(&self) -> Value {
        let states = self.cluster.nodes.iter().map(|n| {
            json!({
                "address": n.login().address, "signed_in_as": n.name(),
                "state": Self::state_words(n.state()).0, "software": n.software().map(|s| s.label()),
            })
        });
        let known = self.known_nodes();
        let known = known
            .iter()
            .map(|(title, address)| json!({"title": title, "address": address}));
        let own = text::write(&Kept {
            nodes: self.cluster.kept.nodes.clone(),
            ..Kept::default()
        });
        json!({
            "chosen": self.text(crate::cluster::ADDRESS),
            "connected": states.collect::<Vec<_>>(),
            "definition": own,
            "nodes": known.collect::<Vec<_>>(),
        })
    }
}
