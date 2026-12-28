// SPDX-License-Identifier: MPL-2.0

//! The settings in a radio's own menu, for the few radios whose list is known here. All others are reached by their
//! number, as the manual has it.

use crate::definition::Definition;

/// One setting of a radio's menu.
#[derive(Clone, PartialEq, Debug)]
pub struct MenuItem {
    pub number: u32,
    pub label: String,
    /// What can be chosen, as the manual says it. Empty if the list does not tell.
    pub values: String,
}

// Number, label and values with a tab between them, one setting in each line.
const LISTS: &[(&str, &str)] = &[
    ("ft-991a", include_str!("menus/ft-991a.tsv")),
    ("ftdx10", include_str!("menus/ftdx10.tsv")),
    ("ic-7300", include_str!("menus/ic-7300.tsv")),
    ("ts-590sg", include_str!("menus/ts-590sg.tsv")),
];

impl Definition {
    /// The settings of its menu, as far as they are known.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        let name = self.menu.as_ref().and_then(|m| m.list.as_deref());
        let list = LISTS.iter().find(|l| Some(l.0) == name);
        list.map_or(Vec::new(), |l| l.1.lines().filter_map(read).collect())
    }
}

fn read(line: &str) -> Option<MenuItem> {
    let mut parts = line.split('\t');
    Some(MenuItem {
        number: parts.next()?.parse().ok()?,
        label: parts.next()?.into(),
        values: parts.next().unwrap_or_default().into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::definitions;

    #[test]
    fn every_line_of_every_list_is_understood() {
        for (name, list) in LISTS {
            let items: Vec<MenuItem> = list.lines().filter_map(read).collect();
            assert_eq!(items.len(), list.lines().count(), "{name}");
            assert!(items.len() > 50, "{name}");
            assert!(items.iter().all(|i| !i.label.is_empty()), "{name}");
            let mut numbers: Vec<u32> = items.iter().map(|i| i.number).collect();
            numbers.dedup();
            assert_eq!(numbers.len(), items.len(), "{name}");
        }
    }

    #[test]
    fn every_radio_with_a_list_finds_it() {
        for d in definitions() {
            let wants = d.menu.as_ref().is_some_and(|m| m.list.is_some());
            assert_eq!(wants, !d.menu_items().is_empty(), "{}", d.id);
        }
    }
}
