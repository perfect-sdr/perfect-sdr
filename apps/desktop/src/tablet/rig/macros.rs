// SPDX-License-Identifier: MPL-2.0

//! The page Macros: buttons that do several things with the radio, how they are made, and a line for single commands.

use gpui::Context;

use super::*;
use crate::records::FileWish;
use crate::theme::MAIN;
use crate::transceiver::macros::{ABOUT, COMMAND, FIND, GROUP, KINDS, LINE, Macro, NAME};
use crate::words::prelude::*;
use crate::words::raw;

/// So much of the trace is on the screen. All of it can be copied.
const SHOWN: usize = 60;
/// So many lines of a report are on the screen.
const REPORTED: usize = 100;

/// A button that does something and says why if it does not.
type Tries = fn(&mut Station) -> Result<(), String>;

/// Bytes and commands stand below each other.
fn code(text: impl Into<gpui::SharedString>) -> Div {
    div().text_size(px(small())).child(text.into())
}

fn problem(text: String) -> Div {
    div().text_color(rgb(hue().accent)).child(text)
}

impl Station {
    pub(super) fn rig_macros(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        parts.extend(self.macro_running(cx).map(Div::into_any_element));
        if self.radio_macros.editor.is_some() {
            parts.push(self.radio_macro_editor(cx).into_any_element());
        } else {
            parts.push(self.radio_macro_list(cx).into_any_element());
        }
        parts.extend(self.macro_report(cx).map(Div::into_any_element));
        parts.push(self.command_tester(cx).into_any_element());
        parts.push(self.radio_trace(cx).into_any_element());
        parts
    }

    fn try_chip(&self, name: &'static str, tries: Tries, cx: &mut Context<Self>) -> Stateful<Div> {
        chip(name, name, false).on_click(Self::act(cx, move |s| {
            let done = tries(s);
            s.or_say(done);
        }))
    }

    /// For the page of the radio: one button for each macro that is meant to have one.
    pub(super) fn rig_macro_buttons(&self, cx: &mut Context<Self>) -> Option<Div> {
        let all = self.macros_here().into_iter().filter(|(_, m)| m.button);
        let all: Vec<_> = all
            .map(|(place, m)| self.radio_macro_button(place, m, cx))
            .collect();
        let runs = self.macro_state().filter(|_| !all.is_empty());
        let runs = runs.and_then(|(_, runs)| runs.then_some(()));
        let stop = runs.map(|()| {
            chip("stop macro", "Stop the macro", MAIN).on_click(Self::act(cx, Self::stop_macro))
        });
        (!all.is_empty()).then(|| wrap(all.into_iter().chain(stop)))
    }

    fn radio_macro_button(&self, place: usize, m: Macro, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = raw(&m.name);
        chip(SharedString::from(format!("macro {place}")), label, false)
            .max_w_full()
            .on_click(Self::act(cx, move |s| {
                let done = s.run_macro(&m.name);
                s.or_say(done);
            }))
    }

    /// What runs, and how the last one ended.
    fn macro_running(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (words, runs) = self.macro_state()?;
        let stop = runs.then(|| {
            chip("stop macro", "Stop the macro", MAIN).on_click(Self::act(cx, Self::stop_macro))
        });
        let line = row()
            .gap(px(tight(8.0)))
            .child(div().flex_1().min_w_0().child(words))
            .children(stop);
        Some(card().flex_none().child(line))
    }

    fn radio_macro_list(&self, cx: &mut Context<Self>) -> Div {
        let arranging = self.radio_macros.arranging;
        let groups = self.radio_macro_groups();
        let open = self
            .radio_macros
            .group
            .clone()
            .filter(|g| groups.contains(g));
        let all = chip("all macros", "All", open.is_none())
            .on_click(Self::act(cx, |s| s.radio_macros.group = None));
        let tabs = groups.iter().enumerate().map(|(i, group)| {
            let (on, to) = (open.as_ref() == Some(group), group.clone());
            let id = SharedString::from(format!("macro group {i}"));
            chip(id, raw(group), on).on_click(Self::act(cx, move |s| {
                s.radio_macros.group = Some(to.clone())
            }))
        });
        let tabs: Vec<_> = std::iter::once(all).chain(tabs).collect();
        let shown = self.radio_macros_shown();
        let any = !self.macros_here().is_empty();
        let nothing = shown.is_empty().then(|| {
            dim(if any {
                "No macro fits"
            } else {
                "No macros yet. Keep how your radio is set as a snapshot, or write one."
            })
        });
        let content = if arranging {
            let lines = shown
                .into_iter()
                .map(|(place, m)| self.radio_macro_line(place, m, cx));
            column().children(lines.collect::<Vec<_>>())
        } else {
            let buttons = shown.into_iter();
            wrap(
                buttons
                    .map(|(place, m)| self.radio_macro_button(place, m, cx))
                    .collect::<Vec<_>>(),
            )
        };
        let connected = self.radio_model().is_some();
        let snapshot = connected.then(|| {
            chip("take snapshot", "Take a snapshot", false)
                .on_click(Self::act(cx, Self::press_snapshot))
        });
        let choosing = self.radio_macros.choosing;
        let kinds = connected.then(|| {
            chip("snapshot values", "What it keeps", choosing).on_click(Self::act(cx, |s| {
                s.radio_macros.choosing = !s.radio_macros.choosing
            }))
        });
        let undo =
            self.radio_macros.before.is_some().then(|| {
                chip("undo macros", "Undo", false).on_click(Self::act(cx, Self::undo_macros))
            });
        let wish = |name: &'static str, wish: FileWish, cx: &mut Context<Self>| {
            chip(name, name, false).on_click(Self::act(cx, move |s| s.file_wish = Some(wish)))
        };
        let tools = vec![
            chip("new macro", "New macro", false).on_click(Self::act(cx, |s| s.edit_macro(None))),
            chip("arrange macros", "Edit", arranging).on_click(Self::act(cx, |s| {
                s.radio_macros.arranging = !s.radio_macros.arranging
            })),
        ];
        let files = [
            wish("Import macros", FileWish::RadioMacros, cx),
            wish("Export macros", FileWish::SaveRadioMacros, cx),
            chip("import hrd", "From Ham Radio Deluxe", false)
                .on_click(Self::act(cx, Self::import_from_hrd)),
        ];
        card()
            .flex_none()
            .child(self.headed("Macros", "Macros", cx))
            .when(!groups.is_empty(), |d| d.child(wrap(tabs)))
            .when(any, |d| d.child(self.field(FIND, "Search", cx)))
            .child(content)
            .children(nothing)
            .child(wrap(tools.into_iter().chain(undo)))
            .children(connected.then(|| {
                row()
                    .gap(px(tight(4.0)))
                    .child(wrap(snapshot.into_iter().chain(kinds)))
                    .children(self.info("Snapshot", cx))
            }))
            .children((connected && choosing).then(|| {
                let kinds = KINDS.map(|kind| {
                    let id = SharedString::from(format!("snapshot {kind}"));
                    chip(id, kind, self.is_in_snapshot(kind))
                        .on_click(Self::act(cx, move |s| s.toggle_in_snapshot(kind)))
                });
                wrap(kinds)
            }))
            .child(
                row()
                    .gap(px(tight(4.0)))
                    .child(wrap(files))
                    .children(self.info("Macro import", cx)),
            )
    }

    fn headed(&self, title: &'static str, help: &'static str, cx: &mut Context<Self>) -> Div {
        row()
            .gap(px(tight(6.0)))
            .child(headline(title))
            .children(self.info(help, cx))
    }

    /// A macro with everything that can be done with it.
    fn radio_macro_line(&self, place: usize, m: Macro, cx: &mut Context<Self>) -> Div {
        let does = |name: &'static str, run: fn(&mut Self, usize), cx: &mut Context<Self>| {
            let id = SharedString::from(format!("{name} macro {place}"));
            chip(id, name, false)
                .named(format!("{name}: {}", raw(&m.name)))
                .on_click(Self::act(cx, move |s| run(s, place)))
        };
        let count = m
            .steps
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        let count = match count.count() {
            1 => "1 step".to_string(),
            n => format!("{n} steps"),
        };
        let about = [
            m.radio.as_str().into(),
            raw(&m.group),
            raw(&m.about),
            SharedString::from(count),
        ];
        let about: Vec<String> = about
            .into_iter()
            .filter(|a| !a.is_empty())
            .map(String::from)
            .collect();
        let old = m.clone();
        let edit = chip(
            SharedString::from(format!("Change macro {place}")),
            "Change",
            false,
        )
        .named(format!("Change: {}", raw(&m.name)))
        .on_click(Self::act(cx, move |s| s.edit_macro(Some(old.clone()))));
        let buttons = [
            edit,
            does("Copy", Self::copy_radio_macro, cx),
            does("Up", |s, place| s.move_radio_macro(place, false), cx),
            does("Down", |s, place| s.move_radio_macro(place, true), cx),
            does("Delete", Self::forget_macro, cx),
        ];
        column()
            .flex_none()
            .py(px(tight(8.0)))
            .gap(px(tight(6.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(two_lines(raw(&m.name), about.join(" \u{b7} ")).flex_none())
            .child(wrap(buttons))
    }

    fn radio_macro_editor(&self, cx: &mut Context<Self>) -> Div {
        let Some(editor) = &self.radio_macros.editor else {
            return card().flex_none();
        };
        let named = |name: &'static str, label: &'static str, empty, cx: &mut Context<Self>| {
            column()
                .gap(px(tight(3.0)))
                .child(above(label))
                .child(self.field(name, empty, cx))
        };
        // For all radios, for the connected one, and for the one it was for.
        let mut radios = vec![String::new()];
        radios.extend(self.radio_model());
        if !radios.contains(&editor.radio) {
            radios.push(editor.radio.clone());
        }
        let radios = radios.into_iter().map(|radio| {
            let label: SharedString = match radio.is_empty() {
                true => "All radios".into(),
                false => raw(&radio),
            };
            let id = SharedString::from(format!("macro for {radio}"));
            chip(id, label, editor.radio == radio).on_click(Self::act(cx, move |s| {
                if let Some(editor) = &mut s.radio_macros.editor {
                    editor.radio.clone_from(&radio);
                }
            }))
        });
        let radios: Vec<_> = radios.collect();
        let button = chip("macro button", "Button on the page Radio", editor.button).on_click(
            Self::act(cx, |s| {
                if let Some(editor) = &mut s.radio_macros.editor {
                    editor.button = !editor.button;
                }
            }),
        );
        let groups = self.radio_macro_groups().into_iter().enumerate();
        let groups = groups.map(|(i, group)| {
            let on = self.text(GROUP) == group;
            let id = SharedString::from(format!("into group {i}"));
            chip(id, raw(&group), on).on_click(Self::act(cx, move |s| {
                s.texts.insert(GROUP, group.clone());
            }))
        });
        let groups: Vec<_> = groups.collect();
        let lines = editor.lines.iter().enumerate();
        let lines = lines.map(|(i, text)| self.step_line(i, text, i == editor.line, cx));
        let lines: Vec<_> = lines.collect();
        let change = |id: &'static str, label: &'static str, run: fn(&mut Self), cx: &mut _| {
            chip(id, label, false).on_click(Self::act(cx, run))
        };
        card()
            .flex_none()
            .child(headline("Macro"))
            .child(named(NAME, "Name", "Such as: 20 m, low power", cx))
            .child(named(GROUP, "Group", "None", cx))
            .when(!groups.is_empty(), |d| d.child(wrap(groups)))
            .child(named(ABOUT, "Description", "", cx))
            .child(wrap(radios))
            .child(wrap([button]))
            .child(self.headed("Steps", "Macro steps", cx))
            .child(column().gap(px(tight(3.0))).children(lines))
            .child(wrap([
                change("step up", "Up", |s| s.move_line(false), cx),
                change("step down", "Down", |s| s.move_line(true), cx),
                change("delete step", "Delete the step", Self::delete_line, cx),
            ]))
            .child(self.step_adder(cx))
            .children(editor.problem.clone().map(problem))
            .child(wrap([
                change("save macro", "Save", Self::save_editor, cx),
                change("leave macro", "Cancel", Self::close_editor, cx),
            ]))
    }

    /// One line of the steps. The current one is a field.
    fn step_line(&self, i: usize, text: &str, current: bool, cx: &mut Context<Self>) -> Div {
        let number = dim(format!("{}", i + 1))
            .flex_none()
            .w(px(wide(24.0)))
            .text_size(px(small()));
        let shown = if current { self.text(LINE) } else { text };
        let typing = current && self.editing == Some(LINE);
        // Not while it is being typed, because the beginning of a word is no step.
        let wrong = (!typing).then(|| self.wrong_step(shown)).flatten();
        let content = if current {
            self.field(LINE, "mode USB", cx).flex_1().min_w_0()
        } else {
            row()
                .id(SharedString::from(format!("step {i}")))
                .flex_1()
                .min_w_0()
                .min_h(px(tap(27.0)))
                .px(px(9.0))
                .cursor_pointer()
                .child(div().min_w_0().truncate().child(raw(text)))
                .named(format!("Step {}: {}", i + 1, raw(text)))
                .on_click(Self::act(cx, move |s| s.go_to_line(i)))
        };
        column()
            .child(row().child(number).child(content))
            .children(wrong.map(|w| problem(w).pl(px(wide(24.0)))))
    }

    /// What can be added to the steps, from what the connected radio has.
    fn step_adder(&self, cx: &mut Context<Self>) -> Div {
        let adding = self
            .radio_macros
            .editor
            .as_ref()
            .and_then(|e| e.adding.clone());
        let adds = |id: &'static str, label: &'static str, step: &'static str, cx: &mut _| {
            chip(id, label, false).on_click(Self::act(cx, move |s: &mut Self| {
                s.add_step(step);
                s.edit(LINE);
            }))
        };
        let opens = |label: &'static str, what: &'static str, cx: &mut Context<Self>| {
            let id = SharedString::from(format!("add {what}"));
            let on = adding.as_deref() == Some(what);
            chip(id, label, on).on_click(Self::act(cx, move |s| {
                if let Some(editor) = &mut s.radio_macros.editor {
                    editor.adding = (!on).then(|| what.into());
                }
            }))
        };
        let controls = self.settable_controls();
        let status = &self.transceiver.status;
        let has_modes = !status.portrait.modes.is_empty();
        let first = [
            Some(
                chip("add frequency", "Frequency", false).on_click(Self::act(cx, |s| {
                    let step = s.frequency_step();
                    s.add_step(&step);
                })),
            ),
            has_modes.then(|| opens("Mode", "mode", cx)),
            (!controls.is_empty()).then(|| opens("Of the radio", "radio", cx)),
            Some(adds("add pause", "Pause", "@ 250", cx)),
            Some(adds("add remark", "Remark", "# ", cx)),
            Some(opens("Another macro", "macro", cx)),
        ];
        let is_control = controls.iter().any(|c| Some(&c.name) == adding.as_ref());
        let of_radio = (is_control || adding.as_deref() == Some("radio")).then(|| {
            let chips = controls.into_iter().map(|control| {
                let on = adding.as_ref() == Some(&control.name);
                let id = SharedString::from(format!("add control {}", control.name));
                chip(id, control.label.clone(), on)
                    .on_click(Self::act(cx, move |s| s.choose_step(&control)))
            });
            wrap(chips.collect::<Vec<_>>())
        });
        let choices = adding.as_deref().map(|a| self.macro_choices(a));
        let choices = choices.filter(|c| !c.is_empty()).map(|all| {
            let chips = all.into_iter().enumerate().map(|(i, (label, step))| {
                let id = SharedString::from(format!("add choice {i}"));
                chip(id, label, false).on_click(Self::act(cx, move |s| s.add_step(&step)))
            });
            wrap(chips.collect::<Vec<_>>())
        });
        column()
            .gap(px(tight(7.0)))
            .child(above("Add"))
            .child(wrap(first.into_iter().flatten()))
            .children(of_radio)
            .children(choices)
    }

    /// What the last import has done.
    fn macro_report(&self, cx: &mut Context<Self>) -> Option<Div> {
        let report = self.radio_macros.report.as_ref()?;
        let missed = &report.not_understood;
        let lines = missed.iter().take(REPORTED).map(|(name, line, why)| {
            column()
                .child(code(raw(format!("{name}: {line}"))))
                .child(dim(why.clone()).text_size(px(small())))
        });
        let lines: Vec<_> = lines.collect();
        let check = report.to_check.iter().take(REPORTED);
        let check: Vec<_> = check
            .map(|(name, step)| code(raw(format!("{name}: {step}"))))
            .collect();
        let taken = match report.taken {
            1 => "1 macro taken over".to_string(),
            n => format!("{n} macros taken over"),
        };
        let known = (report.known > 0).then(|| format!("{} were there already", report.known));
        let undo = (report.taken > 0 && self.radio_macros.before.is_some()).then(|| {
            chip("undo import", "Undo the import", false).on_click(Self::act(cx, Self::undo_macros))
        });
        let close = chip("close report", "Close", false)
            .on_click(Self::act(cx, |s| s.radio_macros.report = None));
        Some(
            card()
                .flex_none()
                .child(headline("Import"))
                .child(taken)
                .children(known)
                .children(report.notes.iter().map(|n| dim(n.clone())))
                .when(!lines.is_empty(), |d| {
                    d.child(above("Not understood, kept as remarks"))
                        .children(lines)
                })
                .when(!check.is_empty(), |d| {
                    d.child(above(
                        "Please check: Ham Radio Deluxe may count these values in another way",
                    ))
                    .children(check)
                })
                .child(wrap(undo.into_iter().chain([close]))),
        )
    }

    fn command_tester(&self, cx: &mut Context<Self>) -> Div {
        let send = self.try_chip(
            "Send command",
            |s| {
                let command = s.text(COMMAND).to_string();
                s.command_transceiver(&command)
            },
            cx,
        );
        let keep = chip("keep command", "Keep as a macro", false)
            .on_click(Self::act(cx, Self::keep_command));
        card()
            .flex_none()
            .child(self.headed("Command tester", "Command tester", cx))
            .child(self.field(COMMAND, "FA; or 03", cx))
            .child(wrap([send, keep]))
            .children(self.last_command().map(|w| code(raw(w))))
    }

    /// Everything that goes to the radio and comes back.
    fn radio_trace(&self, cx: &mut Context<Self>) -> Div {
        let on = self.radio_macros.tracing;
        let held = self.radio_macros.held.is_some();
        let switch = chip(
            "trace",
            if on { "Stop noting" } else { "Note everything" },
            on,
        )
        .on_click(Self::act(cx, Self::toggle_trace));
        let hold = on.then(|| {
            chip("hold trace", "Hold the list", held).on_click(Self::act(cx, Self::hold_trace))
        });
        let copy = on.then(|| {
            chip("copy trace", "Copy all", false)
                .on_click(Self::act(cx, |s| s.copy = Some(s.trace_text())))
        });
        let lines = if on {
            self.trace_lines(SHOWN)
        } else {
            Vec::new()
        };
        let lines = lines.into_iter().rev().map(|(time, sent, hex, text)| {
            let color = if sent {
                hue().text_strong
            } else {
                hue().text_soft
            };
            let way = if sent { "\u{2192}" } else { "\u{2190}" };
            column()
                .text_color(rgb(color))
                .child(code(raw(format!("{time} {way} {text}"))).truncate())
                .child(code(raw(hex)).text_color(rgb(hue().text_dim)).truncate())
        });
        card()
            .flex_none()
            .child(headline("To the radio and back"))
            .child(wrap([switch].into_iter().chain(hold).chain(copy)))
            .children(lines.collect::<Vec<_>>())
    }
}
