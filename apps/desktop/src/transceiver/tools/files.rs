// SPDX-License-Identifier: MPL-2.0

//! Writing the file of a radio in the app: a text line by line, checked after every change, and tried with the radio
//! that is connected. What is in such a file is explained in `crates/rig/src/radios/README.md`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver as Waits, TryRecvError};

use perfect_sdr_rig::Definition;
use perfect_sdr_rig::workshop::{self, Problem};

use super::super::*;

pub const NAME: &str = "Name of the radio file";
pub const LINE: &str = "Line of the radio file";

/// No file is nearly as long.
const LONGEST: usize = 5000;

const NEW: &str = "# Every key is explained in the README of the radios in the source code of the app.\n\
                   base = \"icom-modern\"\nmaker = \"Icom\"\nname = \"My radio\"\naddress = 0x94\n";

/// What was tried last.
#[derive(Default)]
struct Trial {
    question: String,
    waits: Option<Waits<Result<String, String>>>,
    answer: String,
}

#[derive(Default)]
pub struct Editor {
    pub lines: Vec<String>,
    pub chosen: usize,
    /// The radio in the text, or what is wrong with it. `None` before a file is open.
    pub read: Option<Result<Arc<Definition>, Problem>>,
    pub is_changed: bool,
    trial: Trial,
}

/// The names of the files in the own folder.
fn names_in(folder: &Path) -> Vec<String> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let name = |path: PathBuf| {
        let is_file = path.extension().is_some_and(|e| e == "toml");
        let name = path.file_stem()?.to_str()?.to_string();
        (is_file && workshop::is_name(&name)).then_some(name)
    };
    let mut names: Vec<String> = all.filter_map(|e| name(e.path())).collect();
    names.sort();
    names
}

impl Station {
    pub fn own_radio_files(&self) -> Vec<String> {
        setup::folder().map(|f| names_in(&f)).unwrap_or_default()
    }

    fn file_name(&self) -> Result<String, String> {
        let name = self.text(NAME).trim().trim_end_matches(".toml").to_string();
        match workshop::is_name(&name) {
            true => Ok(name),
            false => {
                Err("The name of a file has small letters, digits and -, such as my-radio".into())
            }
        }
    }

    fn own_file(&self, name: &str) -> Result<PathBuf, String> {
        let folder = setup::folder().ok_or("There is no folder for the files")?;
        Ok(folder.join(format!("{name}.toml")))
    }

    /// Opens an own file or one that comes with the app. A name that is new begins a new file.
    pub fn open_radio_file(&mut self, name: &str) -> Result<(), String> {
        self.texts.insert(NAME, name.trim().to_lowercase());
        let name = self.file_name()?;
        let own = std::fs::read_to_string(self.own_file(&name)?).ok();
        let text = own.or_else(|| workshop::text_of(&name));
        self.set_radio_text(text.as_deref().unwrap_or(NEW))?;
        self.tools.files.is_changed = false;
        Ok(())
    }

    /// Opens the file of the model that is chosen in the settings.
    pub fn open_model_file(&mut self) -> Result<(), String> {
        let model = setup::model(self.option(setup::MODEL));
        let model = model.ok_or("Choose the model of the transceiver in the settings first")?;
        self.open_radio_file(&model.id.clone())
    }

    /// Replaces the whole text.
    pub fn set_radio_text(&mut self, text: &str) -> Result<(), String> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        if lines.len() > LONGEST || lines.iter().any(|l| l.len() > 2000) {
            return Err("This text is too long for the file of a radio".into());
        }
        let editor = &mut self.tools.files;
        editor.lines = if lines.is_empty() {
            vec![String::new()]
        } else {
            lines
        };
        editor.is_changed = true;
        self.choose_radio_line(0);
        self.check_radio_text();
        Ok(())
    }

    pub fn radio_text(&self) -> String {
        self.tools.files.lines.join("\n") + "\n"
    }

    pub fn choose_radio_line(&mut self, place: usize) {
        let editor = &mut self.tools.files;
        editor.chosen = place.min(editor.lines.len().saturating_sub(1));
        let line = editor.lines.get(editor.chosen).cloned();
        self.texts.insert(LINE, line.unwrap_or_default());
    }

    /// A new line below the chosen one.
    pub fn add_radio_line(&mut self) {
        self.take_radio_line();
        let editor = &mut self.tools.files;
        if editor.read.is_none() || editor.lines.len() >= LONGEST {
            return;
        }
        let place = editor.chosen + 1;
        editor.lines.insert(place, String::new());
        editor.is_changed = true;
        self.choose_radio_line(place);
        self.check_radio_text();
        self.edit(LINE);
    }

    pub fn delete_radio_line(&mut self) {
        let editor = &mut self.tools.files;
        if editor.lines.len() < 2 {
            return;
        }
        let place = editor.chosen;
        editor.lines.remove(place);
        editor.is_changed = true;
        self.choose_radio_line(place);
        self.check_radio_text();
    }

    /// What was typed goes into the text.
    fn take_radio_line(&mut self) {
        let typed = self.text(LINE).to_string();
        let editor = &mut self.tools.files;
        if let Some(line) = editor.lines.get_mut(editor.chosen)
            && *line != typed
        {
            *line = typed;
            editor.is_changed = true;
            self.check_radio_text();
        }
    }

    fn check_radio_text(&mut self) {
        let name = self.file_name().unwrap_or("new".into());
        let read = workshop::check(&name, &self.radio_text(), setup::folder().as_deref());
        self.tools.files.read = Some(read);
    }

    /// Chooses the line with the mistake.
    pub fn go_to_problem(&mut self) {
        if let Some(Err(Problem {
            line: Some(line), ..
        })) = &self.tools.files.read
        {
            let line = *line;
            self.choose_radio_line(line - 1);
            self.edit(LINE);
        }
    }

    /// Writes it into the own folder, where the list of models takes it from.
    pub fn save_radio_file(&mut self) -> Result<(), String> {
        self.take_radio_line();
        let name = self.file_name()?;
        self.check_radio_text();
        match &self.tools.files.read {
            None => return Err("Open a file first".into()),
            Some(Err(problem)) => return Err(format!("Not saved: {}", problem_words(problem))),
            Some(Ok(_)) => {}
        }
        let path = self.own_file(&name)?;
        crate::config::write_private(&path, &self.radio_text())
            .map_err(|e| format!("The file cannot be saved: {e}"))?;
        self.tools.files.is_changed = false;
        setup::forget_models();
        self.say(format!(
            "Saved as {name}.toml. Choose its model in the settings"
        ));
        Ok(())
    }

    /// Deletes an own file. The one of the app with this name counts again.
    pub fn delete_radio_file(&mut self) -> Result<(), String> {
        let path = self.own_file(&self.file_name()?)?;
        std::fs::remove_file(path).map_err(|_| "There is no own file with this name")?;
        setup::forget_models();
        self.tools.files = Editor::default();
        self.texts.insert(LINE, String::new());
        Ok(())
    }

    /// What can be asked with the text as it is: names and labels.
    pub fn radio_questions(&self) -> Vec<(String, String)> {
        match &self.tools.files.read {
            Some(Ok(radio)) => workshop::questions(radio),
            _ => Vec::new(),
        }
    }

    /// Sends the question of an item to the radio that is connected.
    pub fn try_radio_item(&mut self, item: &str) -> Result<(), String> {
        let Some(Ok(radio)) = &self.tools.files.read else {
            return Err("There is a mistake in the file".into());
        };
        let question = workshop::question(radio, item).ok_or("This item has no question")?;
        self.connected_transceiver_at_all()?;
        if !self.transceiver.status.portrait.raw {
            return Err("This connection takes no commands".into());
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return Err("The transceiver is not connected".into());
        };
        self.tools.files.trial = Trial {
            waits: Some(rig.raw(&question)),
            question: format!("{item}: {question}"),
            answer: "Waits for the answer".into(),
        };
        Ok(())
    }

    pub(super) fn follow_files(&mut self) {
        if self.tools.files.read.is_some() {
            self.take_radio_line();
        }
        let trial = &mut self.tools.files.trial;
        let Some(waits) = &trial.waits else { return };
        let answer = match waits.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The connection is gone".into()),
        };
        trial.waits = None;
        trial.answer = match answer {
            Err(e) => e,
            Ok(text) if text.trim().is_empty() => "The radio does not answer".into(),
            Ok(text) => {
                let item = trial.question.split(':').next().unwrap_or_default();
                let meaning = match &self.tools.files.read {
                    Some(Ok(radio)) => workshop::understood(radio, item, &text),
                    _ => None,
                };
                let text = crate::words::raw(text.replace('\n', " "));
                match meaning {
                    Some(meaning) => format!("Answer: {text}. Understood: {meaning}"),
                    None => format!("Answer: {text}. It does not fit what the file says"),
                }
            }
        };
    }

    /// The question that was tried last, and what came of it.
    pub fn file_trial_words(&self) -> Option<(String, String)> {
        let trial = &self.tools.files.trial;
        (!trial.question.is_empty()).then(|| (trial.question.clone(), trial.answer.clone()))
    }

    pub fn radio_file_words(&self) -> String {
        match &self.tools.files.read {
            None => "No file is open".into(),
            Some(Ok(radio)) => format!("No mistakes: {}", crate::words::raw(radio.title())),
            Some(Err(problem)) => problem_words(problem),
        }
    }

    pub(super) fn files_state(&self) -> Value {
        let editor = &self.tools.files;
        let problem = match &editor.read {
            Some(Err(p)) => json!({"line": p.line, "text": p.text}),
            _ => Value::Null,
        };
        let is_open = editor.read.is_some();
        json!({
            "own_files": self.own_radio_files(),
            "open": is_open.then(|| self.text(NAME)),
            "text": is_open.then(|| self.radio_text()),
            "changed": editor.is_changed,
            "problem": problem,
            "items": self.radio_questions().into_iter().map(|q| q.0).collect::<Vec<_>>(),
            "trial": self.file_trial_words().map(|(asked, answer)| {
                json!({"asked": asked, "answer": answer.replace('\u{2060}', "")})
            }),
        })
    }
}

pub fn problem_words(problem: &Problem) -> String {
    match problem.line {
        Some(line) => format!("Line {line}: {}", problem.text),
        None => problem.text.clone(),
    }
}
