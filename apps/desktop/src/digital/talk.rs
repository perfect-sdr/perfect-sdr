// SPDX-License-Identifier: MPL-2.0

//! The talk with one station: what it said at the left, the own words at the right, and below it what is sent.

use gpui::{AnyElement, Context, Div, IntoElement, SharedString, div, px};

use super::contact::QTH;
use super::jobs::Job;
use super::kit::*;
use super::log::{Line, Who};
use super::stations::{kind_and_way, said_words, sender};
use super::*;
use crate::ft8::talk::Part;

/// Lines of a bubble, and the pause in seconds after which a new one begins.
const LINES: usize = 10;
const PAUSE: f64 = 60.0;
/// Packets that are drawn.
const PACKETS_SHOWN: usize = 60;

/// Who says to be the sender of a line, such as Q1ABC in "Q2XYZ de Q1ABC".
fn sender_of(line: &str) -> Option<&str> {
    let mut calls = words::calls(line).into_iter();
    let said = |at: &std::ops::Range<usize>| {
        let before = line[..at.start].trim_end().to_ascii_lowercase();
        before.ends_with(" de") || before == "de"
    };
    calls.rfind(said).map(|at| &line[at])
}

/// The lines of a talk in groups: from whom to where each bubble goes.
pub(super) fn groups(lines: &[&Line]) -> Vec<std::ops::Range<usize>> {
    let mut all: Vec<std::ops::Range<usize>> = Vec::new();
    let mut from: Option<&str> = None;
    for (i, line) in lines.iter().enumerate() {
        let sender = sender_of(&line.text);
        let is_same = match (from, sender) {
            (Some(from), Some(sender)) => from.eq_ignore_ascii_case(sender),
            _ => true,
        };
        let fits = i > 0
            && lines[i - 1].who == line.who
            && line.time - lines[i - 1].time < PAUSE
            && is_same
            && all.last().is_some_and(|g| g.len() < LINES);
        from = if fits { sender.or(from) } else { sender };
        match all.last_mut().filter(|_| fits) {
            Some(group) => group.end = i + 1,
            None => all.push(i..i + 1),
        }
    }
    all
}

pub(super) fn clock_short(time: f64) -> String {
    clock_at(time)[..5].into()
}

impl Station {
    /// The bubbles of an FT8 contact.
    pub fn quick_talk(&self, cx: &mut Context<Self>) -> Div {
        let talk = self.ft8_talk();
        let next = self.ft8_next();
        let is_out = next.as_ref().is_some_and(|n| n.is_out);
        let last_own = talk.iter().rposition(|p| p.from.is_none());
        let mut length = 0;
        let mut all: Vec<Div> = Vec::new();
        for (i, part) in talk.iter().enumerate() {
            let sends = is_out && last_own == Some(i);
            length += 1;
            all.push(quick_bubble(part, sends));
        }
        if let Some(next) = next {
            let words = match next.is_out {
                true => next.then.to_string(),
                false => next.words,
            };
            let head = match next.is_out {
                true => "By itself".to_string(),
                false => format!("{}, {}", next.about, raw(&next.text)),
            };
            length += 1;
            all.push(bubble(Whose::Next, head, div().child(words)));
        }
        let empty = all.is_empty().then(|| {
            let words = match self.ft8_partner() {
                Some(_) => "Press Answer, and the contact goes on by itself.",
                None => "Press a station to answer it, or call everybody.",
            };
            dim(words).p(px(tight(4.0)))
        });
        self.follow_end("ft8 talk", (1, length));
        let list = column()
            .id("ft8 talk")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(tight(10.0)))
            .gap(px(tight(7.0)))
            .children(empty)
            .children(all);
        talk_ground().child(self.scrolls("ft8 talk", list, cx))
    }

    /// Keeps the newest line in sight, unless somebody has gone back to read something.
    pub(super) fn follow_end(&self, name: &'static str, key: (u64, usize)) {
        let handle = self.scrolled.of(name);
        let before = self.digital.stuck.replace(key);
        let hidden = handle.max_offset().y;
        let is_low = hidden + handle.offset().y < px(60.0);
        if before.0 != key.0 || before.1 != key.1 && is_low {
            handle.scroll_to_bottom();
        }
    }

    /// Whose signal is read: the callsign with what is known about it, or what to do.
    pub fn contact_words(&self) -> [String; 2] {
        let text = |name: &str| self.text(name).trim().to_string();
        let call = text("Call").to_uppercase();
        if call.is_empty() {
            return Default::default();
        }
        let parts = [text("Name"), text(QTH), text("Grid").to_uppercase()];
        let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        let about = match parts.is_empty() {
            true => raw(self.known_call(&call).country).to_string(),
            false => raw(parts.join(", ")).to_string(),
        };
        [call, about]
    }

    /// The packets of the chosen station, and what was sent to it.
    pub fn packet_talk(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.digital.packets_of.as_deref();
        let is_of = |h: &&HeardPacket| chosen.is_none_or(|c| sender(h) == c);
        let mut all: Vec<(f64, Div)> = Vec::new();
        for heard in self.packets_heard().iter().rev().filter(is_of) {
            let from = sender(heard);
            let to = match heard.report.as_ref().map(|r| &r.kind) {
                Some(PacketKind::Message { to, .. }) => format!(", to {}", raw(to.trim())),
                _ => String::new(),
            };
            let time = seconds(heard);
            let head = format!("{}{to}, {}", raw(from), clock_short(time));
            let said = match &heard.report {
                Some(r) if matches!(r.kind, PacketKind::Message { .. }) => raw(&r.text).to_string(),
                _ => said_words(heard),
            };
            all.push((time, bubble(Whose::Theirs, head, div().child(said))));
            if all.len() == PACKETS_SHOWN {
                break;
            }
        }
        for own in self.digital.posted.iter() {
            // What went to everybody is in every talk.
            if chosen.is_some_and(|c| !own.to.is_empty() && own.to != c) {
                continue;
            }
            let to = match own.to.as_str() {
                "" => "to everybody".to_string(),
                to => format!("to {}", raw(to)),
            };
            let head = format!("You, {to}, {}", clock_short(own.time));
            all.push((
                own.time,
                bubble(Whose::Own, head, div().child(raw(&own.text))),
            ));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let empty = all
            .is_empty()
            .then(|| dim("Press a station to read what it sent and to write to it."));
        self.follow_end("packets", (2, all.len()));
        let list = column()
            .id("packets")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(tight(10.0)))
            .gap(px(tight(7.0)))
            .children(empty)
            .children(all.into_iter().map(|a| a.1));
        self.scrolls("packets", list, cx).into_any_element()
    }

    /// Name and place of the chosen station of the packets, with the button that turns the antenna there.
    pub fn packet_head(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.digital.packets_of.as_deref();
        let home = self.sky.home();
        let mut heard = self.packets_heard().iter().rev();
        let placed = |h: &&HeardPacket| h.report.as_ref().is_some_and(|r| r.place.is_some());
        let last = heard.find(|h| Some(sender(h).as_str()) == chosen && placed(h));
        let about = last.map(|h| {
            let (kind, way) = kind_and_way(h, home);
            let parts: Vec<_> = [kind, way].into_iter().filter(|p| !p.is_empty()).collect();
            parts.join(", ")
        });
        let turn = last.and_then(|h| self.turn_to_packet(h, home, cx));
        let everybody = chosen.is_some().then(|| {
            small_chip("everybody", "Everybody", false).on_click(Self::act(cx, |s| {
                s.digital.packets_of = None;
                s.texts.insert(crate::outgoing::TO, String::new());
            }))
        });
        let title: SharedString = chosen.map_or("Everybody".into(), raw);
        row()
            .flex_1()
            .min_w_0()
            .gap(px(tight(8.0)))
            .child(heading(title))
            .child(dim(about.unwrap_or_default()).flex_1().min_w_0().truncate())
            .children(turn)
            .children(everybody)
    }

    /// Who is worked in FT8, and the rest in smaller letters.
    pub fn quick_head(&self) -> Div {
        let partner = self.ft8_partner();
        let (title, about) = match &partner {
            Some(call) => (raw(call), self.ft8_place_words(call)),
            None => ("Contact".into(), String::new()),
        };
        row()
            .flex_1()
            .min_w_0()
            .gap(px(tight(8.0)))
            .child(heading(title))
            .child(dim(about).flex_1().min_w_0().truncate())
    }

    /// The name of the station and of the place, for the title of a page on a phone.
    pub fn talk_title(&self) -> SharedString {
        let title = match self.job() {
            Job::Quick => self.ft8_partner(),
            Job::Places => self.digital.packets_of.clone(),
            _ => Some(self.contact_words()[0].clone()).filter(|c| !c.is_empty()),
        };
        title.map_or("Talk".into(), raw)
    }

    /// How clear the chosen signal is, in words and in bars.
    pub fn signal_words(&self) -> (usize, String) {
        let reading = self.reading_of(self.digital.tabs.chosen().id);
        let Some(text) = reading.map(|r| &r.text).filter(|t| t.is_locked) else {
            return (0, "No signal here".into());
        };
        let lit = match text.quality {
            q if q > 0.85 => 4,
            q if q > 0.7 => 3,
            q if q > 0.5 => 2,
            _ => 1,
        };
        let words = if lit > 2 {
            "Clear signal"
        } else {
            "Weak signal"
        };
        match text.snr {
            Some(snr) => (lit, format!("{words}, {snr:.0} dB")),
            None => (lit, words.into()),
        }
    }

    /// What the messages go out with, for the line below the talk.
    pub fn sent_by(&self) -> String {
        use crate::outgoing::Way;
        if self.job() == Job::Quick {
            return self.ft8_way_words();
        }
        match self.outgoing_way() {
            Way::Test => "Nothing leaves the antenna, it becomes a recording".into(),
            Way::Air => format!("Sends with the SDR, {}", self.power_words()),
            Way::Radio => format!(
                "Sends with the transceiver, {:.0} %",
                self.value(Slider::Sent)
            ),
        }
    }

    /// Whether the last own bubble is still being sent.
    pub(super) fn is_text_out(&self) -> bool {
        self.is_outgoing() && self.digital.on_own_screen
    }

    /// The head of a bubble of a typed talk.
    pub(super) fn bubble_head(&self, lines: &[&Line], sends: bool) -> SharedString {
        let time = clock_short(lines[0].time);
        if lines[0].who == Who::Sent {
            return match sends {
                true => "You, sending now".into(),
                false => format!("You, {time}").into(),
            };
        }
        let call = lines.iter().find_map(|l| sender_of(&l.text));
        let call = call.map(str::to_uppercase);
        match call {
            Some(call) => format!("{}, {time}", raw(call)).into(),
            None => format!("Somebody, {time}").into(),
        }
    }
}

fn quick_bubble(part: &Part, sends: bool) -> Div {
    let time = clock_at(part.time);
    let (whose, who) = match (&part.from, sends) {
        (Some(call), _) => (Whose::Theirs, format!("{}, {time}", raw(call))),
        (None, true) => (Whose::Sending, "You, sending now".to_string()),
        (None, false) => (Whose::Own, format!("You, {time}")),
    };
    let head = format!("{who}, {}", raw(&part.text));
    bubble(whose, head, div().child(part.words.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bubble_ends_with_the_speaker_and_after_a_pause() {
        let line = |time: f64, who: Who| Line {
            time,
            who,
            text: "CQ".into(),
        };
        let all = [
            line(0.0, Who::Heard),
            line(5.0, Who::Heard),
            line(9.0, Who::Sent),
            line(12.0, Who::Heard),
            line(100.0, Who::Heard),
        ];
        let all: Vec<_> = all.iter().collect();
        assert_eq!(groups(&all), [0..2, 2..3, 3..4, 4..5]);
        let said = |text: &str| Line {
            time: 0.0,
            who: Who::Heard,
            text: text.into(),
        };
        let all = [
            said("CQ de Q1ABC Q1ABC"),
            said("name is Ada"),
            said("Q1ABC de Q2XYZ k"),
        ];
        let all: Vec<_> = all.iter().collect();
        assert_eq!(groups(&all), [0..2, 2..3]);
    }
}
