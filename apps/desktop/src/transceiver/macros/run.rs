// SPDX-License-Identifier: MPL-2.0

//! Runs a macro step by step, a little each time the app looks at the radio, so that nothing ever waits for it.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use super::steps::{Line, Step};
use super::*;

/// The radio has to be done with a step after this time.
const PATIENCE: Duration = Duration::from_secs(10);
/// So many steps at most, with those of the macros in it.
const MOST: usize = 5000;

enum Phase {
    /// The next step can begin.
    Ready,
    /// A command was sent, and this is where its answer comes.
    Answer(Receiver<Result<String, String>>),
    /// Something was set. How often the radio was seen to be done with it.
    Settling(u8),
    Pausing(Instant),
    Morse,
    Keying,
}

/// A macro that runs.
pub struct Run {
    pub name: String,
    /// Where each line comes from, if it is not from this macro itself.
    lines: Vec<(Option<String>, Line)>,
    at: usize,
    phase: Phase,
    since: Instant,
    /// The macro holds the key.
    keyed: bool,
    /// The lines the radio did not take although they were tried, and why.
    refused: Vec<(usize, String)>,
}

impl Run {
    /// How many steps are done, and of how many.
    pub fn progress(&self) -> (usize, usize) {
        (self.at, self.lines.len())
    }

    fn place(&self, reason: &str) -> String {
        match self.lines.get(self.at) {
            Some((None, line)) => format!("{}, line {}: {reason}", raw(&self.name), line.number),
            Some((Some(inner), line)) => format!(
                "{}, line {} of {}: {reason}",
                raw(&self.name),
                line.number,
                raw(inner)
            ),
            None => format!("{}: {reason}", raw(&self.name)),
        }
    }

    fn leave_out(&mut self, reason: String) {
        let number = self.lines.get(self.at).map_or(0, |l| l.1.number);
        self.refused.push((number, reason));
    }

    fn end(&self) -> String {
        let name = raw(&self.name);
        match &self.refused[..] {
            [] => format!("{name}: done"),
            [(line, reason)] => format!("{name}: done, except line {line}: {reason}"),
            [(line, reason), rest @ ..] => format!(
                "{name}: done, except {} lines. The first is {line}: {reason}",
                rest.len() + 1
            ),
        }
    }
}

/// Whether the answer to a command means no.
fn is_refusal(answer: &str) -> bool {
    let refuses = |line: &str| matches!(line.trim(), "?;" | "?" | "E;" | "O;" | "Not accepted");
    // Ten-Tec says it with a Z.
    answer.lines().any(refuses) || answer.trim() == "Z"
}

impl Station {
    /// All lines of a macro with those of the macros in it.
    fn unfolded(
        &self,
        place: usize,
        above: &mut Vec<usize>,
        lines: &mut Vec<(Option<String>, Line)>,
    ) -> Result<(), String> {
        let all = self.macros();
        let Some(this) = all.get(place) else {
            return Err("This macro is gone".into());
        };
        let wrong = |number: usize, e: String| format!("{}, line {number}: {e}", raw(&this.name));
        let read = steps::read(&this.steps, &self.names_at_radio());
        let own = (!above.is_empty()).then(|| this.name.clone());
        above.push(place);
        for line in read.map_err(|(n, e)| wrong(n, e))? {
            let Step::Macro(name) = &line.step else {
                lines.push((own.clone(), line));
                if lines.len() > MOST {
                    return Err(format!("{} has too many steps", raw(&this.name)));
                }
                continue;
            };
            let inner = self
                .place_of_macro(name)
                .map_err(|e| wrong(line.number, e))?;
            if above.contains(&inner) {
                let e = format!("{} would run without end", raw(name));
                return Err(wrong(line.number, e));
            }
            self.unfolded(inner, above, lines)?;
        }
        above.pop();
        Ok(())
    }

    /// Runs a macro by its name. It goes on by itself; [`Self::macro_state`] tells how far it is.
    ///
    /// Everything that starts macros comes here: buttons, keys, the calendar and other programs.
    pub fn run_macro(&mut self, name: &str) -> Result<(), String> {
        self.connected_transceiver_at_all()?;
        if let Some(run) = &self.transceiver.command.run {
            return Err(format!("{} is still running", raw(&run.name)));
        }
        let place = self.place_of_macro(name)?;
        let mut lines = Vec::new();
        self.unfolded(place, &mut Vec::new(), &mut lines)?;
        let name = self.macros()[place].name.clone();
        if lines.is_empty() {
            return Err(format!("{} has no steps", raw(&name)));
        }
        self.transceiver.command.ended = None;
        self.transceiver.command.refused = None;
        self.transceiver.command.run = Some(Run {
            name,
            lines,
            at: 0,
            phase: Phase::Ready,
            since: Instant::now(),
            keyed: false,
            refused: Vec::new(),
        });
        Ok(())
    }

    /// Ends the macro that runs, and what it sends.
    pub fn stop_macro(&mut self) {
        if let Some(run) = self.transceiver.command.run.take() {
            if run.keyed || matches!(run.phase, Phase::Morse | Phase::Keying) {
                self.stop_over();
            }
            self.transceiver.command.ended = Some(Err(run.place("stopped")));
        }
    }

    /// What runs or ran last, in words, and whether it runs.
    pub fn macro_state(&self) -> Option<(String, bool)> {
        let command = &self.transceiver.command;
        if let Some(run) = &command.run {
            let (at, all) = run.progress();
            let words = format!("{}: step {} of {all}", raw(&run.name), at + 1);
            return Some((words, true));
        }
        let ended = command.ended.as_ref()?;
        Some((
            match ended {
                Ok(words) | Err(words) => words.clone(),
            },
            false,
        ))
    }

    /// Goes on with the macro. Runs all the time, after the status was read.
    pub(super) fn follow_radio_macro(&mut self) {
        let refused = self.transceiver.command.refused.take();
        let Some(mut run) = self.transceiver.command.run.take() else {
            return;
        };
        let done = match self.connected_transceiver_at_all() {
            Err(_) => Err("the radio is gone".into()),
            Ok(()) => self.next_steps(&mut run, refused),
        };
        let ended = match done {
            Ok(false) => {
                self.transceiver.command.run = Some(run);
                return;
            }
            Ok(true) => Ok(run.end()),
            Err(e) => Err(run.place(&e)),
        };
        // Nobody else would let it go.
        if run.keyed || ended.is_err() && matches!(run.phase, Phase::Morse | Phase::Keying) {
            self.stop_over();
        }
        let (Ok(words) | Err(words)) = &ended;
        self.say(words.clone());
        self.transceiver.command.ended = Some(ended);
    }

    /// True when all is done.
    fn next_steps(&mut self, run: &mut Run, refused: Option<String>) -> Result<bool, String> {
        if run.keyed && self.transceiver.now.is_none() {
            run.keyed = false;
            return Err("the radio has stopped transmitting".into());
        }
        let result = match (refused, &run.phase) {
            // It cannot be about a step that has not begun, or about a pause.
            (Some(reason), Phase::Settling(_) | Phase::Morse | Phase::Keying) => Err(reason),
            _ => self.is_finished(run),
        };
        let lenient = run.lines.get(run.at).is_some_and(|l| l.1.lenient);
        match result {
            Ok(false) => return Ok(false),
            Ok(true) => {}
            Err(e) if lenient => run.leave_out(e),
            Err(e) => return Err(e),
        }
        if !matches!(run.phase, Phase::Ready) {
            run.at += 1;
            run.phase = Phase::Ready;
            run.since = Instant::now();
        }
        while let Some((_, line)) = run.lines.get(run.at) {
            let (step, lenient) = (line.step.clone(), line.lenient);
            match self.begin(&step, run) {
                Ok(None) => return Ok(false),
                Ok(Some(phase)) => {
                    (run.phase, run.since) = (phase, Instant::now());
                    return Ok(false);
                }
                Err(e) if lenient => {
                    run.leave_out(e);
                    run.at += 1;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }

    /// Whether the step that has begun is finished.
    fn is_finished(&mut self, run: &mut Run) -> Result<bool, String> {
        let waited = run.since.elapsed();
        let status = &self.transceiver.status;
        let late = || Err("the radio does not answer".into());
        match &mut run.phase {
            Phase::Ready => Ok(true),
            Phase::Pausing(end) => Ok(Instant::now() >= *end),
            Phase::Answer(waits) => {
                let answer = match waits.try_recv() {
                    Ok(answer) => answer,
                    Err(TryRecvError::Empty) if waited > PATIENCE => return late(),
                    Err(TryRecvError::Empty) => return Ok(false),
                    Err(TryRecvError::Disconnected) => Err("the connection is gone".into()),
                };
                // The person may have asked something else meanwhile.
                let asked = &mut self.transceiver.command.asked;
                let own = matches!(run.lines.get(run.at), Some((_, line))
                    if matches!(&line.step, Step::Command(c) if c.trim() == asked.command));
                if own && asked.waits.is_none() {
                    asked.answer = Some(answer.clone());
                }
                match answer {
                    Ok(answer) if is_refusal(&answer) => {
                        Err("The transceiver does not accept it".into())
                    }
                    Ok(_) => Ok(true),
                    Err(e) => Err(e),
                }
            }
            Phase::Settling(calm) => {
                *calm = if status.settled { *calm + 1 } else { 0 };
                // Twice, because what the radio refuses may be told a moment later.
                match *calm >= 2 {
                    true => Ok(true),
                    false if waited > PATIENCE => late(),
                    false => Ok(false),
                }
            }
            Phase::Morse => {
                let sends = status.morse_left > 0 || status.sending;
                Ok(!sends && waited > Duration::from_millis(400))
            }
            Phase::Keying => match (&self.transceiver.now, status.keyed) {
                (None, _) => {
                    let said = self.transceiver.said.clone();
                    Err(said.unwrap_or("the radio does not transmit".into()))
                }
                (_, true) => {
                    run.keyed = true;
                    Ok(true)
                }
                _ => Ok(false),
            },
        }
    }

    /// Begins a step. Nothing if it has to wait for the one before.
    fn begin(&mut self, step: &Step, run: &mut Run) -> Result<Option<Phase>, String> {
        let settling = Some(Phase::Settling(0));
        Ok(match step {
            Step::Command(command) => Some(Phase::Answer(self.ask_the_radio(command)?)),
            Step::Menu(number, value) => {
                let number = number
                    .parse()
                    .map_err(|_| "The number of the setting is wrong")?;
                Some(Phase::Answer(self.set_in_menu(number, value)?))
            }
            Step::Set(name, value) => {
                self.set_from_macro(name, value)?;
                settling
            }
            Step::Mode(mode) => {
                self.set_transceiver_mode(mode)?;
                settling
            }
            Step::Frequency(hz) => {
                self.transceiver.ask(Some(*hz), None);
                settling
            }
            Step::Shift(by) => {
                // After a command nobody knows where the radio is until it was asked.
                if !self.transceiver.status.settled {
                    return match run.since.elapsed() > PATIENCE {
                        true => Err("the radio does not answer".into()),
                        false => Ok(None),
                    };
                }
                let now = self.transceiver.status.frequency;
                let hz = now.ok_or("The radio does not tell its frequency")? + by;
                if !(1e3..=1e12).contains(&hz) {
                    return Err("The transceiver does not go to this frequency".into());
                }
                self.transceiver.ask(Some(hz), None);
                settling
            }
            Step::Pause(time) => Some(Phase::Pausing(Instant::now() + *time)),
            Step::Morse(text) => {
                self.send_morse_over(text)?;
                Some(Phase::Morse)
            }
            Step::Transmit(true) => {
                self.key_over(true)?;
                Some(Phase::Keying)
            }
            Step::Transmit(false) => {
                run.keyed = false;
                self.stop_over();
                settling
            }
            // Its steps stand in its place.
            Step::Macro(_) => None,
        })
    }
}
