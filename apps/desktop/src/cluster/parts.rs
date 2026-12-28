// SPDX-License-Identifier: MPL-2.0

//! What the pages for alarms and nodes are made of. They say what there is once, and a tablet, a computer and a phone
//! each draw it in their own way, see `tablet/spot_alarms.rs` and `phone/spot_alarms.rs`.

use std::rc::Rc;

use gpui::SharedString;

use crate::station::Station;

/// What happens when something is pressed.
pub type Act = Rc<dyn Fn(&mut Station)>;

/// A button.
pub struct Press {
    /// Unique on its page.
    pub id: SharedString,
    pub label: SharedString,
    pub picture: Option<&'static str>,
    pub on: bool,
    pub act: Act,
}

impl Press {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Station) + 'static) -> Self {
        let label = label.into();
        Self {
            id: label.clone(),
            label,
            picture: None,
            on: false,
            act: Rc::new(act),
        }
    }

    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = id.into();
        self
    }

    pub fn picture(mut self, picture: &'static str) -> Self {
        self.picture = Some(picture);
        self
    }

    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
}

/// One of a list, such as an alarm or a node.
pub struct Row {
    pub id: SharedString,
    pub title: SharedString,
    pub about: SharedString,
    /// Whether it is the chosen one.
    pub chosen: bool,
    /// Its switch, with a name of its own.
    pub switch: Option<(SharedString, bool, Act)>,
    pub open: Act,
    /// Small pictures. A phone shows only the one to change it, and has the others on the page behind that.
    pub buttons: Vec<Press>,
}

pub enum Part {
    /// The name of what follows.
    Heading(&'static str),
    /// Label and name of a switch of the app.
    Switch(&'static str, &'static str),
    /// Label and name of a text, and what stands there while it is empty.
    Field(&'static str, &'static str, &'static str),
    /// Label and name of an option.
    Choice(&'static str, &'static str),
    /// Some words, and whether something is wrong.
    Words(SharedString, bool),
    Buttons(Vec<Press>),
    /// A name with choices of which several can be on.
    Grid(&'static str, Vec<Press>),
    Row(Row),
    /// What somebody else wrote, line by line.
    Lines(Vec<String>),
}

impl Part {
    pub fn words(words: impl Into<SharedString>) -> Self {
        Part::Words(words.into(), false)
    }

    pub fn wrong(words: impl Into<SharedString>) -> Self {
        Part::Words(words.into(), true)
    }
}
