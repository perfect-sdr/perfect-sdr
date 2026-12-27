// SPDX-License-Identifier: MPL-2.0

//! Alarms for wanted stations and the ways in which they are told, and the nodes of the cluster with their settings.

use gpui::SystemNotification;
use perfect_sdr_cluster::{Login, Rung, Spot, Ways};

use crate::screen::mhz;
use crate::station::*;

use super::{ADDRESS, COMMANDS, SKIMMERS};

/// Empties the list when another node is chosen.
pub const CLEAR: &str = "Clear spots with another node";

/// More alarms at a time are told together.
const SEVERAL: usize = 3;

#[derive(Default)]
pub struct Alerts {}

impl Station {
    /// The nodes to be connected, the chosen one first.
    pub(super) fn wanted_nodes(&self, call: &str) -> Vec<Login> {
        let own = self.text(COMMANDS).split(';').map(str::trim);
        vec![Login {
            address: self.text(ADDRESS).trim().into(),
            call: call.into(),
            commands: own.filter(|c| !c.is_empty()).map(Into::into).collect(),
            skimmers: self.is_on(SKIMMERS),
            ..Login::default()
        }]
    }

    /// Tells about stations somebody waits for.
    pub(super) fn ring(&mut self, news: Vec<(Spot, Rung)>) {
        let title = |s: &Spot| format!("{} on {}", s.call, s.band_name());
        if news.len() > SEVERAL {
            let calls: Vec<_> = news.iter().map(|s| s.0.call.as_str()).take(12).collect();
            let (title, text) = (format!("{} wanted stations", news.len()), calls.join(", "));
            return self.alert(&title, &text, &Ways::default());
        }
        for (spot, rung) in news {
            let ways = self
                .cluster
                .rules
                .all
                .get(rung.rule)
                .map(|r| r.ways.clone());
            let mut text = format!("{} MHz {}", mhz(spot.frequency), spot.mode);
            let country = self.spot_country(&spot);
            if !country.is_empty() {
                text += &format!(", {country}");
            }
            if let Some((_, reference)) = &spot.reference {
                text += &format!(", {reference}");
            }
            let text = format!("{}, heard by {}", text.trim_end(), spot.spotter);
            self.alert(&title(&spot), &text, &ways.unwrap_or_default());
        }
    }

    /// Tells something in the ways that were chosen for it.
    pub fn alert(&mut self, title: &str, text: &str, ways: &Ways) {
        #[cfg(test)]
        self.cluster.rung.push(format!("{title}. {text}"));
        self.say(format!("{title}. {text}"));
        if ways.notify {
            self.watch.news.push(SystemNotification {
                tag: format!("spot {title}").into(),
                title: title.to_string().into(),
                body: text.to_string().into(),
                actions: Vec::new(),
            });
        }
    }
}
