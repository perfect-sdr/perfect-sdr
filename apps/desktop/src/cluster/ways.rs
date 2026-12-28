// SPDX-License-Identifier: MPL-2.0

//! How alarms are told: a message of the system, a sound, a voice, an e-mail, a light on the desk and a message for
//! other programs on the network. The crate `perfect_sdr_notify` knows how, here is what was chosen.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver as Inbox, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gpui::SystemNotification;
use perfect_sdr_cluster::Ways;
use perfect_sdr_notify::light::{self, Blink, Color, LightInfo};
use perfect_sdr_notify::speech::{Speaker, Speech, words_for};
use perfect_sdr_notify::tone;

use super::mail;
use crate::dialogs::{Deed, Item};
use crate::station::*;
use crate::words::t;
use crate::{MOBILE, config, files, themes};

/// The page of the settings.
pub const PAGE: &str = "Alarms";
/// The own alarms, from there.
const RULES: &str = "Own alarms";
/// No alarm for a while.
pub const SILENCE: &str = "Silence";

// What the alarms on the screen, of FT8 and of other parts use.
const OTHERS: &str = "Alarm for FT8 calls and others";
pub const NOTIFY: &str = "Message of the system";
pub const SPEAK: &str = "Read alarms aloud";
pub const MAIL: &str = "Send alarms by e-mail";
pub const LIGHT: &str = "Light for alarms";
pub const NETWORK: &str = "Alarms to the network";
pub const SOUND: &str = "Alarm sound";
const TRY: &str = "Test alarm";

pub const SOUND_LEVEL: &str = "Alarm sound volume";
const OWN_SOUNDS: &str = "Own sounds";
const HEAR: &str = "Hear the sound";

pub const SPELL: &str = "Spell callsigns";
pub const PHONETIC: &str = "Phonetic alphabet";
pub const SPEECH_LEVEL: &str = "Speech volume";
pub const SPEECH_SPEED: &str = "Speech speed";
pub const SPEECH_PITCH: &str = "Speech pitch";
pub const SENTENCE: &str = "Test sentence";
const VOICE: &str = "Voice for alarms";

const LIGHTS: &str = "Lights found";
const COLOR: &str = "Light color";
const BLINK: &str = "Light blinks";
const SECONDS: &str = "Light stays on";
const MUSIC: &str = "Light music";
const TRY_LIGHT: &str = "Try the light";
const RULE: &str = "Permission for the light";

pub const ADDRESS: &str = "Network address for alarms";
const TRY_NETWORK: &str = "Test message";

pub const OPTIONS: [(&str, &str); 6] = [
    (SILENCE, NOT_SILENT),
    (SOUND, NONE),
    (COLOR, "Green"),
    (BLINK, "Slowly"),
    (SECONDS, "10 s"),
    (MUSIC, NONE),
];
pub const TEXTS: [(&str, &str); 2] = [(SENTENCE, "Q1ABC on 20 m"), (ADDRESS, "")];
/// In percent. A voice has its usual speed and pitch in the middle.
pub const LEVELS: [(Slider, f32); 4] = [
    (Slider::Alarm, 70.0),
    (Slider::Speech, 100.0),
    (Slider::SpeechSpeed, 50.0),
    (Slider::SpeechPitch, 50.0),
];

const NONE: &str = "Off";
pub const NOT_SILENT: &str = "Off";
pub const UNTIL_ON: &str = "Until turned on again";
const SILENCES: [(&str, f64); 2] = [("15 min", 900.0), ("1 h", 3600.0)];
const COLORS: [(&str, Color); 7] = [
    ("Red", Color(255, 0, 0)),
    ("Orange", Color(255, 90, 0)),
    ("Yellow", Color(255, 200, 0)),
    ("Green", Color(0, 255, 0)),
    ("Blue", Color(0, 0, 255)),
    ("Violet", Color(160, 0, 255)),
    ("White", Color(255, 255, 255)),
];
const BLINKS: [(&str, Blink); 3] = [
    ("Not at all", Blink::Steady),
    ("Slowly", Blink::Slow),
    ("Quickly", Blink::Fast),
];
/// 0 is until it is turned off.
const TIMES: [(&str, u32); 5] = [
    ("5 s", 5),
    ("10 s", 10),
    ("30 s", 30),
    ("1 min", 60),
    ("Until it is turned off", 0),
];

/// Samples a second of the sounds.
const RATE: u32 = 48_000;
/// So long the app waits for the voice to stop when it ends.
const STOPS: Duration = Duration::from_millis(500);

pub const HELP: &[(&str, &str)] = &[
    (
        PAGE,
        "Tells you about stations you wait for: with a message, a sound, a voice, an e-mail, a light or a message for another program. Each alarm chooses its own ways.",
    ),
    (
        RULES,
        "Alarms with everything that can be chosen: callsigns, countries, what is new for the logbook, members, a filter and how they tell you.",
    ),
    (
        SILENCE,
        "No alarm rings for this time. What comes meanwhile can ring later, if it is still spotted.",
    ),
    (
        NOTIFY,
        "Shows the alarm as a message of the system, also while another program is in front.",
    ),
    (
        SPEAK,
        "The voice of the system says who was spotted. On Linux this needs speech-dispatcher or espeak-ng.",
    ),
    (
        MAIL,
        "Sends an e-mail through your own mail account, at most one in a minute. Later alarms come together in the next one. Many mobile networks turn an e-mail to an address made from the phone number into a text message.",
    ),
    (
        LIGHT,
        "Turns on a light on the USB port, such as a Blynclight of Embrava or a Busylight of Kuando.",
    ),
    (
        NETWORK,
        "Sends a short text in JSON to another program or device in your network, for example one that turns on a lamp.",
    ),
    (
        SOUND,
        "Played over the sound of the radios, also if none is connected. Not while the app is muted from the start.",
    ),
    (
        TRY,
        "Tells you something in all the ways that are switched on above.",
    ),
    (
        SOUND_LEVEL,
        "How loud the sound of an alarm is, on top of the main volume.",
    ),
    (
        OWN_SOUNDS,
        "Your own WAV files. A copy stays with the app. Only the first ten seconds are played.",
    ),
    (HEAR, "Plays the sound that is chosen here."),
    (
        SPELL,
        "Reads callsigns letter by letter. Without it many voices try to say them as a word.",
    ),
    (
        PHONETIC,
        "Reads callsigns with Alfa, Bravo, Charlie. This needs Spell callsigns.",
    ),
    (SPEECH_LEVEL, "How loud the voice is."),
    (SPEECH_SPEED, "How fast the voice is. 50 is usual."),
    (SPEECH_PITCH, "How high the voice is. 50 is usual."),
    (SENTENCE, "What the voice says when you press Speak."),
    (VOICE, "Says the test sentence as it is set above."),
    (
        LIGHTS,
        "Which lights are plugged in. An alarm turns on all of them.",
    ),
    (COLOR, "The color of the light for an alarm."),
    (BLINK, "How the light blinks for an alarm."),
    (
        SECONDS,
        "The light goes off by itself after this time, and always when the app ends.",
    ),
    (
        MUSIC,
        "Some lights have a loudspeaker with music. The others ignore this.",
    ),
    (TRY_LIGHT, "Turns the light on or off now."),
    (
        RULE,
        "Linux lets only the administrator use the light. This text allows it for you: save it as /etc/udev/rules.d/60-perfect-sdr-light.rules and plug the light in again.",
    ),
    (
        ADDRESS,
        "Address and port of the program that gets the message, such as 192.168.1.20:5000. It is one line of JSON with kind, title and text, sent as UDP.",
    ),
    (TRY_NETWORK, "Sends a message to this address now."),
];

/// One sentence about a setting.
pub const ABOUT: &[(&str, &str)] = &[
    (RULES, "What rings, and how each alarm tells you."),
    (SILENCE, "No alarm rings for this time."),
    (NOTIFY, "Also while another program is in front."),
    (SOUND, "Played over the sound of the radios."),
    (NETWORK, "For a program or a device that reads JSON."),
    (LIGHT, "For a Blynclight or a Busylight on the USB port."),
    (SPELL, "Letter by letter instead of as a word."),
    (PHONETIC, "Alfa, Bravo, Charlie."),
    (SECONDS, "It is always turned off when the app ends."),
    (MUSIC, "Only for lights with a loudspeaker."),
    (ADDRESS, "Address and port of the other program."),
];

/// What is said below the page of the settings.
pub const NOTE: &str = "The alarms are on the DX spots screen, where each one chooses its own ways. For a text message on your phone, send the \
     e-mail to the address your mobile network has for that, if it offers one.";

/// What a file is chosen for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AlarmFile {
    Load,
    Save,
    Sound,
}

/// What the ways are doing.
pub struct Telling {
    /// Reads aloud. Tests give their own.
    pub speaker: Option<Speaker>,
    /// The last error of the voice that was told.
    voiced: Option<String>,
    pub post: mail::Post,
    lights: Option<Vec<LightInfo>>,
    looking: Option<Inbox<Vec<LightInfo>>>,
    /// Why the light could not be used.
    light_problem: Option<String>,
    /// Turns a light on. It has to be done before the app ends.
    shining: Option<JoinHandle<()>>,
    lit: bool,
    /// What went wrong in a thread.
    problems: (Sender<Problem>, Inbox<Problem>),
    /// What was heard and seen, because tests have no sound and no light.
    #[cfg(test)]
    pub done: Vec<String>,
}

enum Problem {
    Light(Option<String>),
    Network(String),
}

impl Default for Telling {
    fn default() -> Self {
        Self {
            speaker: None,
            voiced: None,
            post: mail::Post::default(),
            lights: None,
            looking: None,
            light_problem: None,
            shining: None,
            lit: false,
            problems: channel(),
            #[cfg(test)]
            done: Vec::new(),
        }
    }
}

thread_local! {
    /// The names of the own sounds, for the list of an option, which does not know the app.
    static SOUNDS: RefCell<Option<Vec<&'static str>>> = const { RefCell::new(None) };
}

fn sounds_folder() -> Option<PathBuf> {
    Some(config::folder()?.join("sounds"))
}

/// Whether this is a copy that the app made.
fn is_wav(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "wav")
}

fn read_sounds() -> Vec<&'static str> {
    let files = sounds_folder().and_then(|f| std::fs::read_dir(f).ok());
    let paths = files.into_iter().flatten().flatten().map(|f| f.path());
    let mut names: Vec<_> = paths
        .filter(|p| is_wav(p))
        .filter_map(|p| Some(themes::keep(p.file_stem()?.to_str()?)))
        .collect();
    names.sort_unstable();
    names
}

/// The names of the own sounds.
fn own_sounds() -> Vec<&'static str> {
    SOUNDS.with_borrow_mut(|s| s.get_or_insert_with(read_sounds).clone())
}

/// Off, the sounds of the app and the own ones.
pub fn sounds() -> Vec<&'static str> {
    [vec![NONE], tone::SOUNDS.to_vec(), own_sounds()].concat()
}

/// What an option about sounds means for an alarm.
pub fn sound_named(name: &str) -> Option<String> {
    (name != NONE).then(|| name.into())
}

/// The option for the sound of an alarm.
pub fn sound_label(sound: &Option<String>) -> &'static str {
    sound.as_ref().map_or(NONE, |s| themes::keep(s))
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        SILENCE => [NOT_SILENT, SILENCES[0].0, SILENCES[1].0, UNTIL_ON].to_vec(),
        SOUND => sounds(),
        COLOR => COLORS.map(|c| c.0).to_vec(),
        BLINK => BLINKS.map(|b| b.0).to_vec(),
        SECONDS => TIMES.map(|t| t.0).to_vec(),
        MUSIC => {
            use light::Kind::{BlynclightPlus, Busylight};
            let all = [BlynclightPlus, Busylight].map(light::music).concat();
            [vec![NONE], all].concat()
        }
        _ => return mail::entries(name),
    })
}

/// The page of the settings.
pub fn items(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    let mut all = vec![
        (
            RULES,
            State(
                |s| s.alarm_count(),
                |_| Some(("Open", Station::open_alarms)),
            ),
        ),
        (SILENCE, Options),
        (OTHERS, Heading),
        (NOTIFY, Check),
        (SPEAK, Check),
        (MAIL, Check),
        (LIGHT, Check),
        (NETWORK, Check),
        (SOUND, Options),
        (
            TRY,
            State(|_| String::new(), |_| Some(("Try it", Station::test_alarm))),
        ),
        ("Sound", Heading),
        (SOUND_LEVEL, Slide(Slider::Alarm)),
        (
            HEAR,
            State(
                |s| s.option(SOUND).into(),
                |_| Some(("Play", |s| s.hear_sound(SOUND))),
            ),
        ),
        (
            OWN_SOUNDS,
            State(
                |_| own_sounds().join(", "),
                |_| Some(("Add a WAV file", Station::choose_sound)),
            ),
        ),
        ("Voice", Heading),
        (SPELL, Check),
        (PHONETIC, Check),
        (SPEECH_LEVEL, Slide(Slider::Speech)),
        (SPEECH_SPEED, Slide(Slider::SpeechSpeed)),
        (SPEECH_PITCH, Slide(Slider::SpeechPitch)),
        (SENTENCE, Text("")),
        (
            VOICE,
            State(Station::system_voice_words, |_| {
                Some(("Speak", Station::speak_sentence))
            }),
        ),
    ];
    all.extend(mail::items(way));
    all.extend([
        ("Light", Heading),
        (
            LIGHTS,
            State(Station::light_words, |_| {
                Some(("Look again", Station::look_for_lights))
            }),
        ),
        (COLOR, Options),
        (BLINK, Options),
        (SECONDS, Options),
        (MUSIC, Options),
        (
            TRY_LIGHT,
            State(
                |_| String::new(),
                |s| match s.cluster.alerts.telling.lit {
                    true => Some(("Turn it off", Station::darken)),
                    false => Some(("Turn it on", Station::shine)),
                },
            ),
        ),
    ]);
    if cfg!(target_os = "linux") {
        all.push((RULE, State(|_| String::new(), rule_deed)));
    }
    all.extend([
        ("Network", Heading),
        (ADDRESS, Text("192.168.1.20:5000")),
        (
            TRY_NETWORK,
            State(
                |_| String::new(),
                |_| Some(("Send", |s| s.tell_network("test", "Test", "Perfect SDR"))),
            ),
        ),
    ]);
    // No program may use such a light there.
    let light = [
        LIGHT, "Light", LIGHTS, COLOR, BLINK, SECONDS, MUSIC, TRY_LIGHT, RULE,
    ];
    all.retain(|(name, _)| !MOBILE || !light.contains(name));
    all
}

fn rule_deed(_: &Station) -> Option<Deed> {
    Some(("Copy the text", |s| s.copy = Some(light::UDEV_RULE.into())))
}

fn chosen<T: Copy>(all: &[(&str, T)], name: &str) -> T {
    let found = all.iter().find(|a| a.0 == name);
    found.unwrap_or(&all[0]).1
}

impl Station {
    /// The ways of the alarms on the screen, of FT8 and of other parts.
    pub fn quick_ways(&self) -> Ways {
        Ways {
            notify: self.is_on(NOTIFY),
            sound: sound_named(self.option(SOUND)),
            speak: self.is_on(SPEAK),
            mail: self.is_on(MAIL),
            light: self.is_on(LIGHT) && !MOBILE,
            network: self.is_on(NETWORK),
        }
    }

    /// Tells something in the ways that were chosen for it. `kind` is one word for other programs.
    pub(super) fn tell_as(&mut self, kind: &str, title: &str, text: &str, ways: &Ways) {
        #[cfg(test)]
        self.cluster.rung.push(format!("{title}. {text}"));
        self.say(format!("{title}. {text}"));
        if self.cluster.rules.is_silent(now()) {
            return;
        }
        if ways.notify {
            self.watch.news.push(SystemNotification {
                tag: format!("{kind} {title}").into(),
                title: title.to_string().into(),
                body: text.to_string().into(),
                actions: Vec::new(),
            });
        }
        if let Some(sound) = &ways.sound {
            self.ring_sound(sound);
        }
        if ways.speak {
            // Who heard it takes long to say and helps nobody then.
            let said = text.split(", heard by ").next().unwrap_or(text);
            self.speak_aloud(&t(format!("{title}. {said}")));
        }
        if ways.mail {
            self.cluster.alerts.telling.post.add(title, text);
        }
        if ways.light {
            self.shine();
        }
        if ways.network {
            self.tell_network(kind, title, text);
        }
    }

    /// What the threads have to say, and the letters that wait.
    pub(super) fn follow_ways(&mut self, now: f64) {
        let shown = self.opened() == Some(Dialog::Settings) && self.page == PAGE;
        if shown && self.telling().lights.is_none() && self.telling().looking.is_none() {
            self.look_for_lights();
        }
        let telling = &mut self.cluster.alerts.telling;
        if let Some(found) = telling.looking.as_ref().and_then(|l| l.try_recv().ok()) {
            (telling.lights, telling.looking) = (Some(found), None);
        }
        let mut said = Vec::new();
        while let Ok(problem) = telling.problems.1.try_recv() {
            match problem {
                Problem::Light(problem) => {
                    if let Some(e) = &problem {
                        said.push(format!("The light does not work: {e}"));
                    }
                    telling.light_problem = problem;
                }
                Problem::Network(e) => said.push(format!("The alarm was not sent: {e}")),
            }
        }
        let error = telling.speaker.as_ref().and_then(Speaker::error);
        if error != telling.voiced {
            said.extend(
                error
                    .iter()
                    .map(|e| format!("Nothing can be read aloud: {e}")),
            );
            telling.voiced = error;
        }
        for problem in said {
            self.complain("alarms", problem);
        }
        self.follow_post(now);
    }

    fn telling(&mut self) -> &mut Telling {
        &mut self.cluster.alerts.telling
    }

    // Silence

    /// Follows the option for silence, by whichever way it was changed.
    pub(super) fn follow_silence(&mut self, now: f64) {
        let chosen = self.option(SILENCE);
        let before = std::mem::replace(&mut self.cluster.alerts.silence, chosen);
        let rules = &mut self.cluster.rules;
        let time = SILENCES.iter().find(|s| s.0 == chosen);
        if chosen != before {
            // Nobody knows how much of the time was left when the app was closed.
            if before.is_empty() && time.is_some() {
                return self.set_option(SILENCE, NOT_SILENT);
            }
            rules.silent = chosen == UNTIL_ON;
            rules.silent_until = time.map(|s| now + s.1);
            if chosen != NOT_SILENT {
                self.hush();
            }
        } else if rules.silent_until.is_some_and(|until| now >= until) {
            rules.silent_until = None;
            self.set_option(SILENCE, NOT_SILENT);
        }
    }

    /// Chooses it on a button, which is seen at once.
    pub fn silence(&mut self, choice: &'static str) {
        self.set_option(SILENCE, choice);
        self.follow_silence(now());
    }

    pub fn is_silenced(&self) -> bool {
        self.option(SILENCE) != NOT_SILENT
    }

    /// Until when nothing rings, or nothing if alarms ring.
    pub fn silence_words(&self) -> Option<String> {
        self.is_silenced()
            .then(|| match self.cluster.rules.silent_until {
                Some(until) => {
                    format!("Alarms are silent until {} UTC", &clock_at(until)[..5])
                }
                None => "Alarms are silent".into(),
            })
    }

    /// Ends every sound, voice and light of an alarm.
    fn hush(&mut self) {
        if let Some(audio) = &self.audio {
            audio.hush();
        }
        if let Some(speaker) = &self.telling().speaker {
            speaker.silence();
        }
        if self.telling().lit {
            self.darken();
        }
    }

    // Sound

    fn sound_samples(&self, name: &str) -> Result<Vec<f32>, String> {
        let level = self.value(Slider::Alarm);
        if tone::SOUNDS.contains(&name) {
            return Ok(tone::samples(name, RATE, level as u8));
        }
        let own = own_sounds().contains(&name).then(sounds_folder).flatten();
        let folder = own.ok_or(format!("There is no sound {name}"))?;
        let mut samples = tone::read_file(&folder.join(format!("{name}.wav")), RATE)?;
        samples.iter_mut().for_each(|s| *s *= level / 100.0);
        Ok(samples)
    }

    fn ring_sound(&mut self, name: &str) {
        match self.sound_samples(name) {
            Err(e) => self.complain("alarms", e),
            Ok(samples) => {
                #[cfg(test)]
                self.telling().done.push(format!("sound {name}"));
                if let Some(audio) = self.audio.as_ref().filter(|_| !self.silent) {
                    audio.play(samples, RATE);
                }
            }
        }
    }

    /// Plays what is chosen for an option.
    pub fn hear_sound(&mut self, option: &'static str) {
        match sound_named(self.option(option)) {
            Some(name) => self.ring_sound(&name),
            None => self.say("Choose a sound first"),
        }
    }

    pub fn choose_sound(&mut self) {
        self.file_wish = Some(crate::records::FileWish::Alarms(AlarmFile::Sound));
    }

    /// Keeps a copy of a WAV file and chooses it.
    pub fn add_alarm_sound(&mut self, path: &Path) -> Result<&'static str, String> {
        tone::read_file(path, RATE)?;
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("Sound");
        let mut name = files::clean(name.trim());
        if name.is_empty() || sounds().contains(&name.as_str()) {
            name += " 2";
        }
        let folder = sounds_folder().ok_or("there is no home folder")?;
        let copy = || {
            std::fs::create_dir_all(&folder)?;
            let copy = files::free(&folder, &name, "wav");
            std::fs::copy(path, &copy)?;
            Ok::<_, std::io::Error>(copy)
        };
        let copy = copy().map_err(|e| format!("The sound could not be copied: {e}"))?;
        SOUNDS.set(None);
        let name = copy.file_stem().and_then(|n| n.to_str()).unwrap_or(&name);
        let name = themes::keep(name);
        let option = match self.cluster.alerts.open {
            Some(_) => super::alarms::EDIT_SOUND,
            None => SOUND,
        };
        self.set_option(option, name);
        Ok(name)
    }

    // Voice

    fn speak_aloud(&mut self, text: &str) {
        let text = words_for(text, self.is_on(SPELL), self.is_on(PHONETIC));
        let level = |slider| self.value(slider) as u8;
        let speech = Speech {
            text,
            volume: level(Slider::Speech),
            rate: level(Slider::SpeechSpeed),
            pitch: level(Slider::SpeechPitch),
        };
        // Neither tests nor an app without sound say anything.
        let may = !cfg!(test) && !self.silent;
        let speaker = &mut self.telling().speaker;
        if speaker.is_none() && may {
            *speaker = Some(Speaker::new());
        }
        if let Some(speaker) = speaker {
            speaker.say(speech);
        }
    }

    pub fn speak_sentence(&mut self) {
        let text = self.text(SENTENCE).to_string();
        self.speak_aloud(&text);
    }

    fn system_voice_words(&self) -> String {
        self.cluster
            .alerts
            .telling
            .voiced
            .clone()
            .unwrap_or_default()
    }

    // Light

    pub fn look_for_lights(&mut self) {
        let (sender, inbox) = channel();
        self.telling().looking = Some(inbox);
        std::thread::spawn(move || {
            let found = if cfg!(test) {
                Vec::new()
            } else {
                light::find()
            };
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(found);
        });
    }

    fn light_words(&self) -> String {
        let telling = &self.cluster.alerts.telling;
        match (&telling.light_problem, &telling.lights) {
            (Some(e), _) => e.clone(),
            (None, None) => "Looking".into(),
            (None, Some(all)) if all.is_empty() => "None".into(),
            (None, Some(all)) => {
                let names: Vec<_> = all.iter().map(|l| l.name.as_str()).collect();
                names.join(", ")
            }
        }
    }

    /// Turns on every light as it was chosen.
    pub fn shine(&mut self) {
        let (color, blink) = (
            chosen(&COLORS, self.option(COLOR)),
            chosen(&BLINKS, self.option(BLINK)),
        );
        let seconds = chosen(&TIMES, self.option(SECONDS));
        let music = self.option(MUSIC);
        #[cfg(test)]
        {
            let _ = (color, blink, seconds, music);
            let words = format!("light {} {}", self.option(COLOR), self.option(SECONDS));
            self.telling().done.push(words);
            self.telling().lit = true;
        }
        if cfg!(test) {
            return;
        }
        let sender = self.telling().problems.0.clone();
        let work = move || {
            let all = light::find();
            let mut problem = all.is_empty().then(|| "none is plugged in".to_string());
            for light in &all {
                let music = light.music().iter().position(|m| *m == music);
                if let Err(e) = light::show(light, color, blink, seconds, music) {
                    problem = Some(e);
                }
            }
            let _ = sender.send(Problem::Light(problem));
        };
        self.telling().lit = true;
        self.telling().shining = Some(std::thread::spawn(work));
    }

    /// Turns every light off and waits until that is done.
    pub fn darken(&mut self) {
        let telling = self.telling();
        if let Some(thread) = telling.shining.take() {
            // It has nothing to say that would matter now.
            let _ = thread.join();
        }
        telling.lit = false;
        #[cfg(test)]
        telling.done.push("dark".into());
        if !cfg!(test) {
            // One that was unplugged is dark.
            light::find().iter().for_each(|l| _ = light::off(l));
        }
    }

    // Network

    pub fn tell_network(&mut self, kind: &str, title: &str, text: &str) {
        let address = self.text(ADDRESS).trim().to_string();
        if address.is_empty() {
            return self.say("Enter the address of the other program first");
        }
        // Tests reach only this computer.
        if cfg!(test) && !address.starts_with("127.0.0.1") {
            return;
        }
        let (message, sender) = (
            light::message(kind, title, text),
            self.telling().problems.0.clone(),
        );
        std::thread::spawn(move || {
            if let Err(e) = light::udp(&address, &message) {
                let _ = sender.send(Problem::Network(e));
            }
        });
    }

    /// Ends the voice, the sound and the light, because the app closes.
    pub(super) fn end_ways(&mut self) {
        self.hush();
        let start = Instant::now();
        let speaks = |s: &Self| {
            let speaker = &s.cluster.alerts.telling.speaker;
            speaker.as_ref().is_some_and(Speaker::is_busy)
        };
        while speaks(self) && start.elapsed() < STOPS {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
