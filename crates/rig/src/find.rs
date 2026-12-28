// SPDX-License-Identifier: MPL-2.0

//! Finds the port and the speed of a radio: tries one after the other until something answers.
//!
//! It only asks the harmless question every radio of the kind answers. It changes nothing in the radio, never keys it,
//! and leaves the wires RTS and DTR as the file of the radio needs them to answer at all.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::definition::{Definition, Protocol, definitions};
use crate::scripted::{Manner, Scripted};
use crate::wire::{Serial, Setting, Tcp, Wire};
use crate::{Error, Result, Stop, lost};

/// All speeds radios use, the most usual ones first.
const SPEEDS: [u32; 8] = [9600, 19200, 115_200, 38400, 4800, 57600, 2400, 1200];

/// The radio that answered.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub port: String,
    /// Nothing for a port that is offered on the network, which has a speed of its own.
    pub baud: Option<u32>,
    /// What it is. Another one than was looked for if it says so itself.
    pub radio: Arc<Definition>,
    /// On the CI-V bus, if it is not the usual one of the radio.
    pub civ: Option<u8>,
}

/// A port that is done, and why it was not that one.
#[derive(Clone, PartialEq, Debug)]
pub struct Tried {
    pub port: String,
    pub why: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Progress {
    /// What is being tried now.
    pub port: String,
    pub baud: Option<u32>,
    /// How many of all attempts are over.
    pub done: usize,
    pub all: usize,
    pub tried: Vec<Tried>,
    pub found: Option<Found>,
    pub ended: bool,
}

/// Looks in a thread of its own until this is dropped.
pub struct Search {
    state: Arc<Mutex<Progress>>,
    stop: Stop,
}

fn lock(state: &Mutex<Progress>) -> MutexGuard<'_, Progress> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl Search {
    /// Looks for this radio, or for one of the family if it stands for one. A port can also be the address of a serial
    /// port that is offered on the network, such as `192.168.1.20:4001`.
    pub fn start(radio: Arc<Definition>, ports: Vec<String>) -> Self {
        Self::with(radio, ports, open)
    }

    fn with(
        radio: Arc<Definition>,
        ports: Vec<String>,
        open: impl Fn(&str, Setting) -> Result<Box<dyn Wire>> + Send + 'static,
    ) -> Self {
        let (state, stop) = (Arc::<Mutex<Progress>>::default(), Stop::default());
        let (shared, stopped) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            look(&radio, &ports, &shared, &stopped, open);
            lock(&shared).ended = true;
        });
        Self { state, stop }
    }

    pub fn progress(&self) -> Progress {
        lock(&self.state).clone()
    }

    /// Ends after what is being tried at the moment, in less than a second.
    pub fn stop(&self) {
        self.stop
            .0
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop();
    }
}

fn open(port: &str, setting: Setting) -> Result<Box<dyn Wire>> {
    Ok(match port.parse::<SocketAddr>() {
        Ok(place) => Box::new(Tcp::connect(&place.ip().to_string(), place.port())?),
        Err(_) => Box::new(Serial::open(port, setting)?),
    })
}

/// The speeds to try on this port.
fn speeds(radio: &Definition, port: &str) -> Vec<u32> {
    let own = match radio.baud.is_empty() {
        true => vec![9600],
        false => radio.baud.clone(),
    };
    if port.parse::<SocketAddr>().is_ok() {
        return own[..1].to_vec();
    }
    match radio.family {
        true => {
            let others = SPEEDS.into_iter().filter(|s| !own.contains(s));
            own.iter().copied().chain(others).collect()
        }
        false => own,
    }
}

fn look(
    radio: &Arc<Definition>,
    ports: &[String],
    state: &Mutex<Progress>,
    stop: &Stop,
    open: impl Fn(&str, Setting) -> Result<Box<dyn Wire>>,
) {
    lock(state).all = ports.iter().map(|p| speeds(radio, p).len()).sum();
    for port in ports {
        let mut why = String::new();
        let speeds = speeds(radio, port);
        let count = speeds.len();
        for (i, baud) in speeds.into_iter().enumerate() {
            if stop.is_set() {
                return;
            }
            let baud_told = port.parse::<SocketAddr>().is_err().then_some(baud);
            {
                let mut now = lock(state);
                (now.port, now.baud) = (port.clone(), baud_told);
            }
            let setting = Setting {
                baud,
                two_stop_bits: radio.two_stop_bits,
                flow: radio.flow,
                ready: radio.ready,
                dtr: radio.dtr,
            };
            let wire = match open(port, setting) {
                Ok(wire) => wire,
                Err(e) => {
                    // Another speed does not help if the port cannot be opened.
                    why = reason(e);
                    lock(state).done += count - i;
                    break;
                }
            };
            let answer = ask(radio, wire, stop);
            let mut now = lock(state);
            now.done += 1;
            match answer {
                Ok((radio, civ)) => {
                    now.found = Some(Found {
                        port: port.clone(),
                        baud: baud_told,
                        radio,
                        civ,
                    });
                    return;
                }
                Err(e) => why = reason(e),
            }
        }
        if stop.is_set() {
            return;
        }
        let port = port.clone();
        lock(state).tried.push(Tried { port, why });
    }
}

fn reason(error: Error) -> String {
    match error {
        Error::Lost(why) | Error::Refused(why) => why,
        Error::Rejected => "something else is there".into(),
    }
}

/// Who answers there, and its address on the CI-V bus if it is not the usual one.
fn ask(
    radio: &Arc<Definition>,
    wire: Box<dyn Wire>,
    stop: &Stop,
) -> Result<(Arc<Definition>, Option<u8>)> {
    if radio.protocol == Protocol::Nothing {
        return Err(lost("this radio does not answer to anything"));
    }
    let (link, answer) = Scripted::meet(radio.clone(), wire, None, None, &Manner::default(), stop)?;
    let (mut found, address) = link.who();
    match radio.protocol {
        Protocol::Civ => {
            let civ = Some(address).filter(|a| *a != found.address);
            return Ok((found, civ));
        }
        // A cable whose ends are connected gives back what was sent.
        _ if answer == radio.check => return Err(Error::Rejected),
        Protocol::Text => {
            // The name of the question comes back in the answer. Something that talks all the time is no radio.
            let name = radio.check.iter().take_while(|b| b.is_ascii_alphabetic());
            if !answer.starts_with(&radio.check[..name.count()]) {
                return Err(Error::Rejected);
            }
            let is_other = found.answers.as_ref().is_some_and(|a| *a != answer);
            let other = definitions().iter().find(|d| {
                d.maker == radio.maker && !d.family && d.answers.as_ref() == Some(&answer)
            });
            if let Some(other) = other.filter(|_| is_other) {
                found = other.clone();
            }
        }
        _ => {}
    }
    Ok((found, None))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::definition::definition;

    type Told = Arc<Mutex<Vec<(String, u32, Vec<u8>)>>>;

    /// A made-up port. Only at the right speed there is an answer.
    struct Made {
        name: String,
        baud: u32,
        told: Told,
        answer: Option<(Vec<u8>, Vec<u8>)>,
        waits: Vec<u8>,
    }

    impl Wire for Made {
        fn write(&mut self, bytes: &[u8]) -> Result<()> {
            let told = (self.name.clone(), self.baud, bytes.to_vec());
            self.told.lock().unwrap().push(told);
            if let Some((question, answer)) = &self.answer
                && question == bytes
            {
                self.waits.extend(answer);
            }
            Ok(())
        }

        fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()> {
            if self.waits.is_empty() {
                std::thread::sleep(wait.min(Duration::from_millis(5)));
            }
            into.append(&mut self.waits);
            Ok(())
        }
    }

    /// A radio at one port with one speed, that gives this answer to this question.
    fn find(
        id: &str,
        ports: &[&str],
        at: (&'static str, u32),
        question: &[u8],
        answer: &[u8],
    ) -> (Search, Told) {
        let told = Told::default();
        let (shared, both) = (told.clone(), (question.to_vec(), answer.to_vec()));
        let ports = ports.iter().map(|p| p.to_string()).collect();
        let search = Search::with(definition(id).unwrap(), ports, move |port, setting| {
            if port == "busy" {
                return Err(lost("busy: another program uses it"));
            }
            Ok(Box::new(Made {
                name: port.into(),
                baud: setting.baud,
                told: shared.clone(),
                answer: (at == (port, setting.baud)).then(|| both.clone()),
                waits: Vec::new(),
            }))
        });
        (search, told)
    }

    fn end(search: &Search) -> Progress {
        let limit = Instant::now() + Duration::from_secs(120);
        while !search.progress().ended {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        }
        search.progress()
    }

    #[test]
    fn finds_the_port_and_the_speed() {
        let (search, told) = find(
            "kenwood-ts-590s",
            &["busy", "empty", "right", "never"],
            ("right", 57600),
            b"ID;",
            b"ID021;",
        );
        let progress = end(&search);
        let found = progress.found.unwrap();
        assert_eq!((found.port.as_str(), found.baud), ("right", Some(57600)));
        assert_eq!(found.radio.name, "TS-590S");
        let tried: Vec<_> = progress.tried.iter().map(|t| t.port.as_str()).collect();
        assert_eq!(tried, ["busy", "empty"]);
        assert!(progress.tried[0].why.contains("another program"));
        assert!(progress.done < progress.all);
        // Nothing but the question, and nothing at all where it was not needed any more.
        for (port, _, bytes) in told.lock().unwrap().iter() {
            assert!(bytes == b"ID;" && port != "never", "{port}");
        }
    }

    #[test]
    fn a_family_is_tried_at_all_speeds_and_tells_its_model() {
        let radio = definition("icom").unwrap();
        assert!(radio.family);
        assert_eq!(speeds(&radio, "COM3").len(), SPEEDS.len());
        let sg = definition("kenwood-ts-590sg").unwrap();
        let answer = sg.answers.clone().unwrap();
        let (search, _) = find("kenwood", &["a"], ("a", 1200), b"ID;", &answer);
        let found = end(&search).found.unwrap();
        assert_eq!(
            (found.radio.id.as_str(), found.baud),
            (sg.id.as_str(), Some(1200))
        );
        // The same if another model of the maker was chosen.
        let (search, _) = find("kenwood-ts-590s", &["a"], ("a", 9600), b"ID;", &answer);
        assert_eq!(end(&search).found.unwrap().radio.id, sg.id);
    }

    #[test]
    fn an_icom_with_another_address_is_found() {
        let radio = definition("icom-ic-7300").unwrap();
        let mut question = vec![0xfe, 0xfe, 0x76, 0xe0];
        question.extend(&radio.check);
        question.push(0xfd);
        let mut answer = vec![0xfe, 0xfe, 0xe0, 0x76];
        answer.extend(&radio.check);
        answer.extend([0x00, 0x00, 0x20, 0x14, 0x00, 0xfd]);
        let baud = radio.baud[0];
        let (search, told) = find("icom-ic-7300", &["a"], ("a", baud), &question, &answer);
        let found = end(&search).found.unwrap();
        assert_eq!((found.civ, found.baud), (Some(0x76), Some(baud)));
        // The command 1C would key it.
        let told = told.lock().unwrap();
        assert!(told.iter().all(|t| t.2[4..].starts_with(&radio.check)));
    }

    #[test]
    fn what_only_talks_or_gives_back_is_no_radio() {
        for answer in [&b"ID;"[..], b"HELLO;"] {
            let (search, _) = find("kenwood-ts-590s", &["a"], ("a", 9600), b"ID;", answer);
            assert_eq!(end(&search).found, None);
        }
        let (search, _) = find("ptt-cable", &["a"], ("a", 9600), b"", b"");
        let progress = end(&search);
        assert_eq!(progress.found, None);
        assert_eq!(progress.tried.len(), 1);
    }

    #[test]
    fn it_can_be_stopped() {
        let ports = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let (search, told) = find("kenwood", &ports, ("none", 1), b"", b"");
        let limit = Instant::now() + Duration::from_secs(30);
        while told.lock().unwrap().is_empty() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        let before = Instant::now();
        search.stop();
        let progress = end(&search);
        assert!(before.elapsed() < Duration::from_secs(5));
        assert!(progress.done < 3 && progress.found.is_none());
    }
}
