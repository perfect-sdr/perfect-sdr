// SPDX-License-Identifier: MPL-2.0

//! The programs that nodes run, how each of them wants its commands, and a list of public nodes.

use crate::{First, Person};

/// What a DX cluster runs on. The commands are those of its public manual.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Software {
    Spider,
    CcCluster,
    ArCluster,
}

impl Software {
    pub const ALL: [Software; 3] = [Software::Spider, Software::CcCluster, Software::ArCluster];

    pub fn label(self) -> &'static str {
        match self {
            Software::Spider => "DXSpider",
            Software::CcCluster => "CC Cluster",
            Software::ArCluster => "AR-Cluster",
        }
    }

    pub fn named(text: &str) -> Option<Self> {
        let named = |s: &Software| s.label().eq_ignore_ascii_case(text.trim());
        Self::ALL.into_iter().find(named)
    }

    /// From the prompt behind which a command is typed.
    pub(crate) fn of_prompt(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        let before = text.strip_suffix('>')?.trim_end();
        match before.rsplit(char::is_whitespace).next()? {
            "dxspider" => Some(Software::Spider),
            "ccc" => Some(Software::CcCluster),
            "arc" | "arc6" => Some(Software::ArCluster),
            _ => None,
        }
    }

    /// From a line of the greeting.
    pub(crate) fn of_greeting(line: &str) -> Option<Self> {
        let line = line.to_lowercase();
        let says = |names: &[&str]| names.iter().any(|n| line.contains(n));
        if says(&["dxspider", "dx spider", "dx-spider"]) {
            Some(Software::Spider)
        } else if says(&["ar-cluster", "ar cluster", "arcluster"]) {
            Some(Software::ArCluster)
        } else if says(&["cc cluster", "cc-cluster", "cccluster"]) {
            Some(Software::CcCluster)
        } else {
            None
        }
    }

    /// Turns the spots of automatic receivers on or off.
    ///
    /// AR-Cluster has no switch for that but only one filter for everything, which this replaces.
    pub(crate) fn skimmers(self, on: bool) -> &'static str {
        match (self, on) {
            (Software::Spider | Software::CcCluster, true) => "set/skimmer",
            (Software::Spider, false) => "unset/skimmer",
            (Software::CcCluster, false) => "set/noskimmer",
            (Software::ArCluster, true) => "set dx filter skimmer or not skimmer",
            (Software::ArCluster, false) => "set dx filter not skimmer",
        }
    }

    pub(crate) fn person(self, person: &Person) -> Vec<String> {
        let names = match self {
            // On CC Cluster set/grid is something else: it shows the locators of others.
            Software::Spider | Software::CcCluster => ["set/name", "set/qth", "set/qra"],
            Software::ArCluster => ["set station name", "set station qth", "set station grid"],
        };
        let values = [&person.name, &person.qth, &person.grid];
        let clean = |t: &str| {
            let t: String = t.chars().filter(|c| !c.is_control()).collect();
            t.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        names
            .iter()
            .zip(values)
            .map(|(name, value)| (name, clean(value)))
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| format!("{name} {value}"))
            .collect()
    }

    /// Asks for the last spots and bulletins.
    pub(crate) fn first(self, first: &First) -> Vec<String> {
        let dx = match (self, first.mine) {
            // The filter is always used there.
            (Software::ArCluster, _) => "show/dx",
            (_, true) => "sh/mydx",
            (_, false) => "sh/dx",
        };
        let names = match self {
            Software::ArCluster => [dx, "show/announce", "show/wwv", "show/wcy"],
            _ => [dx, "sh/announcement", "sh/wwv", "sh/wcy"],
        };
        let counts = [first.spots, first.announcements, first.wwv, first.wcy];
        let asked = names.iter().zip(counts).filter(|(_, count)| *count > 0);
        asked
            .map(|(name, count)| match self {
                Software::Spider => format!("{name} {count}"),
                // Its manual only knows the last five.
                Software::CcCluster if *name == "sh/announcement" => "sh/myann".into(),
                _ => format!("{name}/{count}"),
            })
            .collect()
    }

    pub(crate) fn announce(self, everywhere: bool) -> &'static str {
        match (self, everywhere) {
            (_, false) => "announce",
            (Software::CcCluster, true) => "announce/full",
            (_, true) => "announce full",
        }
    }
}

/// One line of the list of public nodes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KnownNode {
    pub title: String,
    pub country: String,
    /// host:port, as [`crate::Login`] wants it.
    pub address: String,
    /// `None` for services that are no DX cluster.
    pub software: Option<Software>,
    /// Whether it is known to pass on the spots of automatic receivers.
    pub skimmers: bool,
}

/// The list that comes with the program. A newer copy in the same form can be read with [`read_nodes`].
pub const NODES_FILE: &str = include_str!("../data/nodes.txt");

pub fn built_in() -> Vec<KnownNode> {
    read_nodes(NODES_FILE)
}

/// Reads `title | country | host:port | software | skimmers`, one node a line, with # before a comment.
/// Lines that are wrong are left out, and so is an address that was there before.
pub fn read_nodes(text: &str) -> Vec<KnownNode> {
    let mut nodes: Vec<KnownNode> = Vec::new();
    for node in text.lines().filter_map(read_node) {
        if nodes.iter().all(|n| n.address != node.address) {
            nodes.push(node);
        }
    }
    nodes
}

fn read_node(line: &str) -> Option<KnownNode> {
    let line = line.trim().trim_start_matches('\u{feff}');
    if line.starts_with('#') || line.chars().any(char::is_control) {
        return None;
    }
    let mut parts = line.split('|').map(str::trim);
    let title = parts.next().filter(|t| !t.is_empty())?;
    let country = parts.next()?;
    let address = parts.next()?;
    let (host, port) = address.rsplit_once(':')?;
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    if host.is_empty() || !host.chars().all(fits) || port.parse::<u16>().ok()? == 0 {
        return None;
    }
    Some(KnownNode {
        title: title.into(),
        country: country.into(),
        address: address.to_ascii_lowercase(),
        software: parts.next().and_then(Software::named),
        skimmers: parts
            .next()
            .is_some_and(|t| t.eq_ignore_ascii_case("skimmers")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_that_comes_along_is_whole() {
        let nodes = built_in();
        let lines = NODES_FILE
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        assert_eq!(nodes.len(), lines.count());
        assert!(nodes.len() >= 43, "{}", nodes.len());
        let first: Vec<&str> = nodes[..4].iter().map(|n| n.address.as_str()).collect();
        assert_eq!(
            first,
            [
                "dx.da0bcc.de:7300",
                "dxspider.co.uk:7300",
                "dxc.hamserve.uk:7300",
                "dxfun.com:8000"
            ]
        );
        let titles: std::collections::HashSet<_> = nodes.iter().map(|n| &n.title).collect();
        assert_eq!(titles.len(), nodes.len());
        let others = nodes.iter().filter(|n| n.software.is_none());
        assert_eq!(others.count(), 5);
    }

    #[test]
    fn leaves_out_wrong_lines() {
        let text = "\u{feff}# a comment\n\nOne | Nowhere | Node.Example:7300 | dxspider | Skimmers\r\n\
            Again | Nowhere | node.example:7300\nNo port | X | node.example\nBad | X | a b:7300\n\
            Zero | X | x.example:0\n | X | y.example:7300\nü\n||||\nTwo||two.example:23|what|no|more";
        let nodes = read_nodes(text);
        assert_eq!(nodes.len(), 2);
        assert_eq!(
            nodes[0],
            KnownNode {
                title: "One".into(),
                country: "Nowhere".into(),
                address: "node.example:7300".into(),
                software: Some(Software::Spider),
                skimmers: true,
            }
        );
        assert_eq!((nodes[1].software, nodes[1].skimmers), (None, false));
    }

    #[test]
    fn recognizes_the_software() {
        let prompt = Software::of_prompt;
        assert_eq!(
            prompt("Q1ABC de Q0NODE 27-Dec-2026 1813Z dxspider >"),
            Some(Software::Spider)
        );
        assert_eq!(
            prompt("Q1ABC de Q0NODE 27-Dec-2026 1813Z   CCC >"),
            Some(Software::CcCluster)
        );
        assert_eq!(
            prompt("Q1ABC de Q0NODE 27-Dec 1813Z arc >"),
            Some(Software::ArCluster)
        );
        assert_eq!(prompt("Q1ABC de Q0NODE >"), None);
        let greeting = Software::of_greeting;
        assert_eq!(
            greeting("Hello, this is Q0NODE running DXSpider V1.57"),
            Some(Software::Spider)
        );
        assert_eq!(
            greeting("Running CC Cluster software version 3.1"),
            Some(Software::CcCluster)
        );
        assert_eq!(
            greeting("Welcome to the Q0NODE AR-Cluster node Telnet port!"),
            Some(Software::ArCluster)
        );
        assert_eq!(greeting("Hello"), None);
    }
}
