// SPDX-License-Identifier: MPL-2.0

//! Everything a node says, its announcements and its reports about the sun, and talking to it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Bounds, Context, Div, Pixels, Stateful, canvas, div, px, rgb, uniform_list};
use perfect_sdr_cluster::{Bulletin, Node, Software, Topic};

use crate::reader::Rows;
use crate::station::*;
use crate::theme::*;
use crate::themes;
use crate::words::prelude::*;
use crate::words::raw;

use super::LINE;

/// What the DX spots screen shows in the place of the list.
pub const VIEW: &str = "DX spots view";
pub const SPOTS: &str = "Spots";
pub const ANNOUNCEMENTS: &str = "Announcements";
pub const SUN: &str = "Sun";
pub const CONSOLE: &str = "Console";
/// The spots on a map of the world.
pub const WORLD: &str = "World map";
/// The list with all its columns, and the band maps as large as the window lets them be.
pub const TABLE: &str = "Table";
pub const BAND_MAP: &str = "Band map";
pub const VIEWS: [&str; 7] = [SPOTS, TABLE, BAND_MAP, WORLD, ANNOUNCEMENTS, SUN, CONSOLE];
/// Those that have a button of their own above the list. The others are behind the three dots.
pub const USUAL_VIEWS: [&str; 4] = [SPOTS, TABLE, BAND_MAP, WORLD];
/// What is said to everybody on the cluster.
pub const ANNOUNCE: &str = "Announcement text";

/// So many commands are remembered.
const HISTORY: usize = 50;
/// So many announcements have a line.
const LISTED: usize = 200;

pub const HELP: &[(&str, &str)] = &[
    (
        VIEW,
        "Spots is the list of stations in plain words. Table has the same stations with all columns, for those who know them. Band map shows each band from its lower to its upper end. World map shows where the stations are. Announcements are what people say to everybody on the cluster. Sun has the reports of the stations WWV and DK0WCY about the sun and the magnetic field of the earth. Console shows everything the node says and takes commands.",
    ),
    (
        CONSOLE,
        "The last 1,000 lines of the node. Type a command below or press one of the ready ones. Arrow up brings back what you sent before.",
    ),
    (
        SUN,
        "SFI is the strength of the sun on 10.7 cm; from about 100 on the high bands open. A and K say how disturbed the magnetic field of the earth is, lower is better. R are the sunspots.",
    ),
    (
        ANNOUNCE,
        "Goes with your callsign to everybody who is connected to this node, or to all nodes in the world. Use the second one only for what concerns everybody.",
    ),
];

#[derive(Default)]
struct Folded {
    /// The node, the number of its lines and the letters in a line.
    from: (String, u64, usize),
    lines: Rc<Vec<String>>,
}

#[derive(Default)]
pub struct Console {
    /// The position of the node that is shown.
    node: usize,
    /// What was sent, the last at the end, and which of it stands in the line now.
    history: Vec<String>,
    at: Option<usize>,
    /// Somebody has to say once more that an announcement goes to everybody.
    pub sure: bool,
    /// The last line has to come into sight.
    to_end: Cell<bool>,
    folded: RefCell<Folded>,
    /// The size of the part with the lines.
    place: Rc<Cell<Bounds<Pixels>>>,
}

/// Cuts lines that are too long for the screen, between words if that is possible.
fn folded(lines: Vec<String>, letters: usize) -> Vec<String> {
    let mut all = Vec::with_capacity(lines.len());
    for line in lines {
        let mut rest = line.trim_end();
        while let Some((end, _)) = rest.char_indices().nth(letters) {
            let space = rest[..end].rfind(' ').filter(|s| *s > end / 3);
            let (first, second) = rest.split_at(space.unwrap_or(end));
            all.push(first.to_string());
            rest = second.trim_start();
        }
        all.push(rest.to_string());
    }
    all
}

/// Commands that only ask for something, in the words of the software of a node.
fn ready_commands(software: Option<Software>) -> &'static [&'static str] {
    match software {
        Some(Software::CcCluster) => &[
            "sh/dx/20",
            "sh/mydx/20",
            "sh/ann",
            "sh/wwv",
            "sh/wcy",
            "sh/users",
            "help",
        ],
        Some(Software::ArCluster) => &[
            "show/dx/20",
            "show/announce/10",
            "show/wwv/10",
            "show/wcy/10",
            "show/users",
            "help",
        ],
        _ => &[
            "sh/dx 20",
            "sh/mydx 20",
            "sh/announcement 10",
            "sh/wwv 10",
            "sh/wcy 10",
            "sh/users",
            "help",
        ],
    }
}

impl Station {
    /// The node whose console is open, otherwise the chosen one.
    pub fn console_node(&self) -> Option<&Node> {
        let nodes = &self.cluster.nodes;
        nodes.get(self.cluster.console.node).or(nodes.first())
    }

    pub fn choose_console(&mut self, node: usize) {
        self.cluster.console.node = node;
        self.cluster.console.to_end.set(true);
    }

    /// A button for each node if there are several.
    pub fn console_nodes(&self, cx: &mut Context<Self>) -> Option<Div> {
        let nodes = &self.cluster.nodes;
        let chosen = self.cluster.console.node.min(nodes.len().max(1) - 1);
        let chips = nodes.iter().enumerate().map(|(i, node)| {
            let name = match node.name() {
                name if name.is_empty() => node.login().address.clone(),
                name => name,
            };
            button(("node", i), raw(name), i == chosen)
                .on_click(Self::act(cx, move |s| s.choose_console(i)))
        });
        let row = row().flex_none().flex_wrap().gap(px(6.0)).children(chips);
        (nodes.len() > 1).then_some(row)
    }

    /// Everything the node said. The end is in sight, unless somebody has scrolled up.
    pub fn console_lines(&self, cx: &mut Context<Self>) -> Div {
        let console = &self.cluster.console;
        let size = either(11.5, small());
        let width = f32::from(console.place.get().size.width) - 20.0;
        // The letters of a font for tables are about as wide as this.
        let letters = ((width / (size * 0.61)) as usize).max(30);
        let from = self.console_node().map(|n| {
            let address = n.login().address.clone();
            (address, n.line_count(), letters)
        });
        let from = from.unwrap_or_default();
        let news = console.folded.borrow().from != from;
        if news {
            let lines = self.console_node().map(Node::lines).unwrap_or_default();
            let lines = Rc::new(folded(lines, letters));
            *console.folded.borrow_mut() = Folded { from, lines };
        }
        let lines = console.folded.borrow().lines.clone();
        let rows = Rows::of("console", lines.len());
        let handle = rows.scroll();
        let follows = news && handle.is_scrolled_to_end() != Some(false);
        if console.to_end.take() || follows {
            handle.scroll_to_bottom();
        }
        let empty = lines.is_empty().then(|| match self.is_on(super::SWITCH) {
            true => "The node has said nothing yet.",
            false => "Turn on the DX cluster first",
        });
        let high = (size * 1.45).round();
        let line = move |_, text: &String| {
            div()
                .h(px(high))
                .line_height(px(high))
                .whitespace_nowrap()
                .child(raw(text))
        };
        let list = uniform_list(
            "console",
            lines.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                rows.lines(&lines, range, line)
            }),
        )
        .track_scroll(&handle);
        let place = console.place.clone();
        column()
            .relative()
            .flex_1()
            .min_h(px(80.0))
            .p(px(10.0))
            .rounded(px(tight(10.0)))
            .bg(rgb(hue().input))
            .text_size(px(size))
            .when_some(themes::even_font(), |d, font| d.font_family(font))
            .child(
                canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .children(empty.map(dim))
            .child(list.flex_1().min_h_0())
    }

    /// Ready commands for the software of the node.
    pub fn console_chips(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let software = self.console_node().and_then(Node::software);
        let chips = ready_commands(software).iter().map(|command| {
            button(*command, raw(command), false)
                .flex_none()
                .on_click(Self::act(cx, |s| {
                    let done = s.send_to_node(command);
                    s.or_say(done);
                }))
        });
        chips.collect()
    }

    /// Sends a command to the node of the console and remembers it.
    pub fn send_to_node(&mut self, line: &str) -> Result<(), String> {
        let node = self.console_node().ok_or("The DX cluster is off")?;
        node.send(line)?;
        let console = &mut self.cluster.console;
        console.history.retain(|h| h != line);
        console.history.push(line.into());
        if console.history.len() > HISTORY {
            console.history.remove(0);
        }
        console.at = None;
        // Whoever sends something wants to see the answer.
        console.to_end.set(true);
        Ok(())
    }

    /// Puts what was sent before into the line, or what came after it.
    pub fn earlier_command(&mut self, back: bool) {
        let console = &mut self.cluster.console;
        let count = console.history.len();
        let place = console.at.unwrap_or(count);
        let place = match back {
            true => place.saturating_sub(1),
            false => (place + 1).min(count),
        };
        console.at = (place < count).then_some(place);
        let text = console.history.get(place).cloned().unwrap_or_default();
        self.texts.insert(LINE, text);
    }

    /// Says what was typed to everybody. To all nodes it only goes after somebody has said yes.
    pub fn announce(&mut self, text: &str, everywhere: bool) -> Result<String, String> {
        let node = self.console_node().ok_or("The DX cluster is off")?;
        node.announce(text, everywhere)?;
        Ok("Announcement sent".into())
    }

    pub fn announce_typed(&mut self, everywhere: bool) {
        self.cluster.console.sure = false;
        let text = self.text(ANNOUNCE).to_string();
        let done = self.announce(&text, everywhere);
        if done.is_ok() {
            self.texts.insert(ANNOUNCE, String::new());
        }
        self.say(done.unwrap_or_else(|e| e));
    }

    /// The buttons below the text of an announcement.
    pub fn announce_buttons(&self, cx: &mut Context<Self>) -> Div {
        let empty = self.text(ANNOUNCE).trim().is_empty();
        let line = row().flex_none().flex_wrap().gap(px(6.0));
        if self.cluster.console.sure && !empty {
            return line
                .child("All nodes in the world get it. Really send?")
                .child(
                    button("announce yes", "Send to all nodes", MAIN)
                        .on_click(Self::act(cx, |s| s.announce_typed(true))),
                )
                .child(
                    button("announce no", "Cancel", false)
                        .on_click(Self::act(cx, |s| s.cluster.console.sure = false)),
                );
        }
        line.child(
            button("announce here", "Send to this node", false)
                .on_click(Self::act(cx, |s| s.announce_typed(false))),
        )
        .child(
            button("announce all", "Send to all nodes", false).on_click(Self::act(cx, |s| match s
                .text(ANNOUNCE)
                .trim()
                .is_empty()
            {
                true => s.say("An announcement needs a text"),
                false => s.cluster.console.sure = true,
            })),
        )
    }

    /// What people said to everybody, the newest first.
    pub fn said_to_all(&self) -> Vec<Div> {
        let said = |b: &&Bulletin| matches!(b.topic, Topic::Announcement { .. } | Topic::Talk);
        let all = self.cluster.bulletins.iter().filter(said).take(LISTED);
        let lines = all.map(|b| {
            let to = match &b.topic {
                Topic::Announcement { to } => raw(to),
                _ => "You".into(),
            };
            let time = format!("{} {}", &date_at(b.time)[5..], &clock_at(b.time)[..5]);
            column()
                .flex_none()
                .py(px(tight(6.0)))
                .gap(px(1.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(
                    row()
                        .gap(px(8.0))
                        .text_size(px(small()))
                        .text_color(rgb(hue().text_dim))
                        .child(raw(time))
                        .child(bold(raw(&b.from)).text_color(rgb(hue().text_strong)))
                        .child("→")
                        .child(to),
                )
                .child(div().child(raw(&b.text)))
        });
        lines.collect()
    }

    /// The reports about the sun as two tables, the newest first.
    pub fn sun_tables(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let number = |n: &Option<u16>| n.map_or(String::new(), |n| n.to_string());
        let line = |cells: Vec<gpui::SharedString>| {
            // The last one takes what is left.
            let last = cells.len() - 1;
            let cells = cells.into_iter().enumerate().map(|(i, text)| match i {
                0 => div()
                    .flex_none()
                    .w(px(wide(either(92.0, 100.0))))
                    .child(text),
                _ if i == last => div().flex_1().min_w_0().truncate().child(text),
                _ => div()
                    .flex_none()
                    .w(px(wide(either(36.0, 62.0))))
                    .child(text),
            });
            row()
                .flex_none()
                .min_h(px(tight(32.0)))
                .gap(px(6.0))
                .whitespace_nowrap()
                .border_b_1()
                .border_color(rgb(hue().line))
                .children(cells)
        };
        let time = |b: &Bulletin| {
            raw(format!(
                "{} {}",
                &date_at(b.time)[5..],
                &clock_at(b.time)[..5]
            ))
        };
        let (mut wwv, mut wcy) = (Vec::new(), Vec::new());
        for b in &self.cluster.bulletins {
            match &b.topic {
                Topic::Wwv { sfi, a, k } => {
                    let numbers = [sfi, a, k].map(|n| raw(number(n)));
                    let ends = [raw(&b.text)];
                    wwv.push(line(
                        [time(b)].into_iter().chain(numbers).chain(ends).collect(),
                    ));
                }
                Topic::Wcy {
                    sfi,
                    a,
                    k,
                    expected_k,
                    r,
                    sa,
                    gmf,
                    aurora,
                } => {
                    let numbers = [sfi, a, k, expected_k, r].map(|n| raw(number(n)));
                    let words = format!("{sa}, {gmf}, {aurora}");
                    let ends = [raw(words)];
                    wcy.push(line(
                        [time(b)].into_iter().chain(numbers).chain(ends).collect(),
                    ));
                }
                _ => {}
            }
        }
        let table = |title: gpui::SharedString, names: &[&'static str], lines: Vec<Div>| {
            let head = line(names.iter().map(|n| (*n).into()).collect());
            let empty = lines.is_empty();
            column()
                .flex_none()
                .pb(px(tight(14.0)))
                .child(div().font_weight(BOLD).child(title))
                .child(head.text_size(px(small())).text_color(rgb(hue().text_dim)))
                .children(lines)
                .when(empty, |d| d.child(dim("None yet").py(px(6.0))))
        };
        let names = ["UTC", "SFI", "A", "K", "Storms"];
        let more = ["UTC", "SFI", "A", "K", "Next K", "R", "Sun, field, aurora"];
        vec![
            row()
                .flex_none()
                .child(self.label("Reports about the sun", SUN, cx)),
            table("WWV, Colorado".into(), &names, wwv),
            table("DK0WCY, Germany".into(), &more, wcy),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_cut_between_words() {
        let cut = |line: &str| folded(vec![line.into()], 10);
        assert_eq!(cut("DX de Q1ABC"), ["DX de", "Q1ABC"]);
        assert_eq!(cut("short"), ["short"]);
        assert_eq!(cut(""), [""]);
        assert_eq!(cut("äöüäöüäöüäöü"), ["äöüäöüäöüä", "öü"]);
        assert_eq!(cut("0123456789"), ["0123456789"]);
    }

    #[test]
    fn ready_commands_only_ask() {
        let all = [None, Some(Software::Spider)];
        let others = [Some(Software::CcCluster), Some(Software::ArCluster)];
        for software in all.into_iter().chain(others) {
            let commands = ready_commands(software);
            let asks = |c: &&str| c.starts_with("sh") || *c == "help";
            assert!(commands.len() > 4 && commands.iter().all(asks));
        }
    }
}
