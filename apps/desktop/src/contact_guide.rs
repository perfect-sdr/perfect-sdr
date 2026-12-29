// SPDX-License-Identifier: MPL-2.0

//! The contact guide: what counts as a contact, and what one says and waits for in each kind of contact.
//!
//! On a computer it has a window of its own, beside the radio or the log. What is said on the air is English everywhere, with the own
//! callsign, name and locator in it; everything around it is translated. The drawing is in `contact_guide/pages.rs`.
//!
//! Where the rules come from:
//! - A valid contact: VHF Handbook 10.03 of IARU Region 1, "Minimum Requirement for a valid QSO".
//! - FT8: WSJT-X User Guide, "Standard Exchange".
//! - LoTW: its help, "Key Concepts" (30 minutes, band, mode group, satellite). DXCC: its rules, and the e-QSL policy of the ARRL.
//! - Parks on the Air: docs.pota.app, rules and the guides for activators and hunters.
//! - Summits on the Air: General Rules, 3.7.1 and 3.8.
//! - QO-100: operating guidelines of AMSAT-DL for the narrowband transponder.

mod pages;

use perfect_sdr_engine::ft8::Step as FtStep;
use perfect_sdr_logbook::Activity;
use perfect_sdr_notify::speech::words_for;
use serde_json::{Value, json};

use crate::station::*;
use crate::theme::{phone, touch};
use crate::windows::Module;

pub const TITLE: &str = "Contact guide";
pub const COUNTS: &str = "What counts?";
pub const CONFIRM: &str = "Confirmation (QSL)";

pub const HELP: &[(&str, &str)] = &[(
    "Contact guide tab",
    "What counts as a contact, and what to say, wait for and do afterwards: by voice, FT8, Morse code, from parks and summits, through \
     satellites and more. On a computer it opens in a window of its own, which can stay beside the radio.",
)];

/// Who acts in a step.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    /// Something to do before.
    First,
    You,
    They,
}

impl Who {
    pub fn label(self) -> &'static str {
        match self {
            Who::First => "At first",
            Who::You => "You",
            Who::They => "They",
        }
    }
}

pub struct Step {
    pub who: Who,
    /// The words on the air, with `{call}` and the like, or what to do first.
    pub says: &'static str,
    pub means: &'static str,
    /// What to do if it does not work or come. May be empty.
    pub otherwise: &'static str,
    /// The contact counts from here on.
    pub counts: bool,
}

const fn step(who: Who, says: &'static str, means: &'static str, otherwise: &'static str) -> Step {
    Step {
        who,
        says,
        means,
        otherwise,
        counts: false,
    }
}

const fn last(who: Who, says: &'static str, means: &'static str, otherwise: &'static str) -> Step {
    let mut step = step(who, says, means, otherwise);
    step.counts = true;
    step
}

/// One side of a contact.
pub struct Role {
    pub name: &'static str,
    pub steps: &'static [Step],
    pub know: &'static [&'static str],
    /// A title and a sentence.
    pub after: &'static [(&'static str, &'static str)],
    /// Contacts that a park or a summit needs.
    pub goal: Option<(Activity, usize)>,
}

pub struct Kind {
    pub name: &'static str,
    pub picture: &'static str,
    pub roles: &'static [Role],
}

const LOG: (&str, &str) = (
    "Write it into the log",
    "Callsign, time in UTC, band, mode and both reports.",
);
const UPLOAD: (&str, &str) = (
    "Have it confirmed, if you like",
    "Send your log to LoTW. Once the other station does too, it is a QSL.",
);
const AFTER: &[(&str, &str)] = &[LOG, UPLOAD];

const CALLING: &str = "I am calling";
const ANSWERING: &str = "I am answering";

use Who::*;

const ANSWER: [Step; 6] = [
    step(
        First,
        "Find somebody calling CQ and write the callsign down",
        "Wait until they stop and listen. Do not answer before you have the whole callsign.",
        "If you did not get the callsign, wait for the next call.",
    ),
    step(
        You,
        "{spelled}",
        "Only your own callsign, once. Then be silent and listen.",
        "If they answered somebody else, wait until that contact is over and try again.",
    ),
    step(
        They,
        "{call}, you are five nine, five nine. My name is Maria. Over.",
        "They heard you, said your callsign correctly and gave you a report.",
        "If your callsign was wrong, spell it once more.",
    ),
    step(
        You,
        "Roger, five nine. Thank you, Maria. You are five seven, five seven. My name is {name}. Over.",
        "You say that you got the report, and give yours.",
        "",
    ),
    last(
        They,
        "Roger, {name}. Thank you, 73.",
        "They got your report too. The contact is complete.",
        "If you heard no \"Roger\", give the report once more and ask: \"Did you copy?\"",
    ),
    step(
        You,
        "73, thank you, {call}.",
        "Say goodbye and leave the frequency to them. It is theirs.",
        "",
    ),
];

const CQ_REPLY: Step = step(
    They,
    "{call}, this is {them_spelled}.",
    "Somebody heard you and says their callsign. Write it down at once.",
    "If you got only a part, say what you got: \"Station ending Charlie, again please\".",
);
const CQ_REPORT: Step = step(
    You,
    "{them}, thank you for the call. You are five nine, five nine. My name is {name}. Over.",
    "Your report for them. 59 is very good; say what you really hear. \"Over\" means it is their turn.",
    "",
);
const CQ_THEIRS: Step = step(
    They,
    "Roger, {name}. You are five seven, five seven. My name is Maria. Over.",
    "\"Roger\" says that they got your report. 57 is the one for you, write it down too.",
    "If you did not hear the report, ask: \"Please repeat my report\".",
);
const CQ_END: Step = last(
    You,
    "Roger, five seven. Thank you, Maria. 73, {call}.",
    "Now you have said that you got it too. 73 means best regards.",
    "",
);
const CQ: Step = step(
    You,
    "CQ CQ CQ, this is {spelled}, {call}, calling CQ and standing by.",
    "A call to everybody. Then be silent and listen for about 5 seconds.",
    "If nobody comes, repeat it a few times. If still nobody comes, change the band.",
);

const VOICE: &[Role] = &[
    Role {
        name: CALLING,
        steps: &[
            step(
                First,
                "Listen whether the frequency is free",
                "Listen for about a minute, then ask twice: \"Is this frequency in use?\", with your callsign.",
                "If somebody says yes, go to another frequency.",
            ),
            CQ,
            CQ_REPLY,
            CQ_REPORT,
            CQ_THEIRS,
            CQ_END,
        ],
        know: &[SPELL, OPTIONAL],
        after: AFTER,
        goal: None,
    },
    Role {
        name: ANSWERING,
        steps: &ANSWER,
        know: &[SPELL, OPTIONAL],
        after: AFTER,
        goal: None,
    },
];
const SPELL: &str =
    "Spell your callsign with the words of the phonetic alphabet, as it is written here.";
const OPTIONAL: &str = "Name, place and weather are up to you. The contact counts without them.";

const REPEATER: &[Role] = &[Role {
    name: CALLING,
    steps: &[
        step(
            First,
            "Listen to the repeater and set the tone",
            "Most repeaters need a tone (CTCSS). If somebody is talking, wait until they are done.",
            "If the repeater does not open, the tone or the offset is wrong.",
        ),
        step(
            You,
            "{call}, listening.",
            "Nobody calls a long CQ on a repeater. Say your callsign and wait. The language of the place is fine.",
            "Try once more after a minute or two.",
        ),
        step(
            They,
            "{call}, this is {them}, good evening.",
            "Somebody answers.",
            "",
        ),
        step(
            You,
            "{them}, good evening. You are five nine. My name is {name}. Over.",
            "The report is really that of the repeater, but people give it. Wait a second before you speak each time.",
            "",
        ),
        step(
            They,
            "Roger, you are five nine too. My name is Maria.",
            "They got your report and gave you one.",
            "",
        ),
        last(
            You,
            "Roger, thank you. 73, {call}.",
            "You got it too, and say goodbye with your callsign.",
            "",
        ),
    ],
    know: &[
        "It is a contact and belongs in the log.",
        "Parks, summits and DXCC do not take contacts through repeaters. For those, talk directly.",
    ],
    after: &[LOG],
    goal: None,
}];

const CLOCK: &str =
    "If the clock is wrong by more than a second, others may not be able to read you.";
const FT8_KNOW: &[&str] = &[
    "The program sends the messages one after another. You choose, start it and stay beside it.",
    "Nobody speaks, but it is a complete contact, also for DXCC and for parks.",
];
const FT8: &[Role] = &[
    Role {
        name: CALLING,
        steps: &[
            step(
                First,
                "Choose a free place and start CQ",
                "Take a gap in the FT8 channel. The clock of the computer has to be right, because messages take turns of 15 seconds.",
                CLOCK,
            ),
            step(
                You,
                "CQ {call} {grid}",
                "A call to everybody, with your callsign and your grid square.",
                "The call is repeated until somebody answers. After some minutes, move to another place.",
            ),
            step(
                They,
                "{call} {them} {their_grid}",
                "{them} answers you, from the grid square {their_grid}.",
                "",
            ),
            step(
                You,
                "{them} {call} {sent}",
                "Your report for them, in dB against the noise.",
                "If nothing comes back, the same message is sent again.",
            ),
            step(
                They,
                "{call} {them} R{received}",
                "R means \"I got your report\". {received} is the one for you.",
                "Without the R they did not get yours. Send it again.",
            ),
            last(
                You,
                "{them} {call} RR73",
                "You got it too. RR73 means \"all received, best regards\".",
                "If their R comes again, they did not hear it. Send RR73 once more.",
            ),
            step(
                They,
                "{call} {them} 73",
                "Only to be polite. The contact counts without it.",
                "",
            ),
        ],
        know: FT8_KNOW,
        after: AFTER,
        goal: None,
    },
    Role {
        name: ANSWERING,
        steps: &[
            step(
                First,
                "Choose somebody who calls CQ",
                "Only answer those with CQ in their message. The program finds the right turn and the messages by itself.",
                CLOCK,
            ),
            step(
                You,
                "{them} {call} {grid}",
                "They get your callsign and your grid square.",
                "If they answered somebody else, stop, and try again when that contact is over.",
            ),
            step(
                They,
                "{call} {them} {received}",
                "They heard you. {received} is the report for you.",
                "If nothing comes after a few tries, choose somebody else.",
            ),
            step(
                You,
                "{them} {call} R{sent}",
                "R means \"I got your report\". {sent} is yours for them.",
                "",
            ),
            last(
                They,
                "{call} {them} RR73",
                "They got your report too. RRR means the same.",
                "If the report comes again, they did not hear your R. Send it once more.",
            ),
            step(
                You,
                "{them} {call} 73",
                "Only to be polite. They see that you are done.",
                "",
            ),
        ],
        know: FT8_KNOW,
        after: AFTER,
        goal: None,
    },
];

const MORSE: &[Role] = &[Role {
    name: CALLING,
    steps: &[
        step(
            You,
            "QRL?",
            "\"Is this frequency in use?\" Ask once or twice.",
            "If C, R or YES comes back, go somewhere else.",
        ),
        step(
            You,
            "CQ CQ CQ DE {call} {call} K",
            "A call to everybody. K means \"go ahead\". Send as fast as you can read; others answer at your speed.",
            "Repeat it a few times.",
        ),
        step(
            They,
            "{call} DE {them} {them} K",
            "{them} answers you.",
            "If you missed it, send \"AGN\" (again) or \"QRS\" (slower).",
        ),
        step(
            You,
            "{them} DE {call} TNX UR RST 599 599 NAME {NAME} BK",
            "Their report is 599, and your name. BK means \"your turn\".",
            "",
        ),
        step(
            They,
            "R TNX {NAME} UR 579 579 NAME MARIA BK",
            "R means \"received\". Your report is 579.",
            "If you missed the report, send \"RST?\"",
        ),
        last(
            You,
            "R TNX MARIA 73 DE {call} SK",
            "You got it too. SK means \"end of the contact\".",
            "",
        ),
    ],
    know: &[
        "A report has three digits: 599. The last one is how clean the tone is.",
        "Asking a fast station for QRS is quite normal.",
    ],
    after: AFTER,
    goal: None,
}];

const TYPED: &[Role] = &[Role {
    name: CALLING,
    steps: &[
        step(
            You,
            "CQ CQ CQ de {call} {call} pse k",
            "A call to everybody, typed. Macros can send such lines with one press.",
            "Repeat it a few times, then move to another place.",
        ),
        step(
            They,
            "{call} de {them} {them} k",
            "{them} answers you.",
            "If the letters are garbled, send \"pse agn ur call\".",
        ),
        step(
            You,
            "{them} de {call} tnx, ur 599 599, name {name}, btu {them} de {call} k",
            "The report and your name. \"btu\" means \"back to you\".",
            "",
        ),
        step(
            They,
            "R R {name}, ur 589 589, name Maria, btu {call} de {them} k",
            "They got your report and gave you one.",
            "If you could not read the report, send \"pse rpt my rst\".",
        ),
        last(
            You,
            "R R tnx Maria, 73 de {call} sk",
            "You got it too, and say goodbye.",
            "",
        ),
    ],
    know: &[
        "A report has three digits, such as 599.",
        "Use little power, so that your signal stays narrow and clean.",
    ],
    after: AFTER,
    goal: None,
}];

const NO_REPEATERS: &str = "Contacts through repeaters do not count, those through satellites do.";
const QRZ_CALL: &str = "Only your callsign, once, after they said \"QRZ\" or \"CQ\".";
const PILE: &str = "If many are calling, wait for a gap.";
const SHORT: &str = "Keep it short, others are waiting.";
const NEXT: &str = "You got it too. Write it into the log and call the next one.";
const THEY_SEND: Step = step(
    They,
    "{them_spelled}",
    "Somebody calls you. If several call at once, repeat the letters you got.",
    "Ask: \"Station ending Bravo Charlie, again please\".",
);
const THEY_REPORT: Step = step(
    They,
    "Roger, thank you. You are five seven.",
    "They got your report and gave you one.",
    "If you did not hear the report, ask: \"Please repeat my report\".",
);
const SHORT_REPORT: Step = step(
    You,
    "Roger, thank you. You are five seven, five seven.",
    SHORT,
    "",
);
const THEY_NEXT: Step = last(
    They,
    "Roger, thank you, 73. QRZ?",
    "They got your report and call the next one. You are done.",
    "If they say \"again\", repeat your report.",
);

const PARK: &[Role] = &[
    Role {
        name: "I am at home",
        steps: &[
            step(
                First,
                "Find a station in a park",
                "In DX spots, those in parks are marked POTA. Choose one of them: frequency and park number come along. Listen first.",
                "If you cannot hear them, do not call. Take another park.",
            ),
            step(You, "{spelled}", QRZ_CALL, PILE),
            step(
                They,
                "{call}, you are five nine in park Q-0001.",
                "They got you and gave you a report. Write the number of the park down.",
                "If they said another callsign, wait until that contact is over.",
            ),
            SHORT_REPORT,
            THEY_NEXT,
        ],
        know: &[
            "You need no QSL for the points.",
            "You can call the same park again on the same day on another band or in another mode.",
            NO_REPEATERS,
        ],
        after: &[
            LOG,
            (
                "Nothing to upload",
                "Your points come from the log of the station in the park. That can take some days.",
            ),
        ],
        goal: None,
    },
    Role {
        name: "I am in the park",
        steps: &[
            step(
                First,
                "Set up inside the park and tell others",
                "You and all your equipment have to be inside the park, on public ground. Put your frequency on pota.app as a spot.",
                "Without internet, ask the first station that answers to spot you.",
            ),
            step(
                You,
                "CQ CQ, Parks on the Air, this is {call}, Q-0001.",
                "Say the number of your park too.",
                "If nobody comes, change the band and spot yourself again.",
            ),
            THEY_SEND,
            step(
                You,
                "{them}, you are five nine in Q-0001.",
                "Give the report. Parks on the Air asks for no special words, so keep it short.",
                "",
            ),
            THEY_REPORT,
            last(
                You,
                "Roger, thank you, 73. {call}, Parks on the Air, QRZ?",
                NEXT,
                "",
            ),
        ],
        know: &[
            NO_REPEATERS,
            "If the other station is in a park too, write down both numbers (park to park).",
        ],
        after: &[
            LOG,
            (
                "Upload the log to pota.app",
                "There is no deadline, but the others get their points from it.",
            ),
        ],
        goal: Some((Activity::Pota, 10)),
    },
];

const SUMMIT: &[Role] = &[
    Role {
        name: "I am at home",
        steps: &[
            step(
                First,
                "Find a station on a summit",
                "In DX spots, those on summits are marked SOTA. Choose one and listen first: they have little power and may be weak.",
                "If you cannot hear them, do not call.",
            ),
            step(You, "{spelled}", QRZ_CALL, PILE),
            step(
                They,
                "{call}, you are five five. My summit is QA/BC-001.",
                "They gave you a report and the name of the summit. Write both down.",
                "If you did not hear the summit, ask: \"Your summit, please?\"",
            ),
            SHORT_REPORT,
            THEY_NEXT,
        ],
        know: &[
            "Both callsigns and both reports are required.",
            "A summit gives points once a day (UTC).",
            NO_REPEATERS,
        ],
        after: &[
            LOG,
            (
                "Enter your log at SOTA",
                "Only if you want the points. You need no QSL card.",
            ),
        ],
        goal: None,
    },
    Role {
        name: "I am on the summit",
        steps: &[
            step(
                First,
                "Set up near the top and tell others",
                "Usually at most 25 m below the top; your association can say otherwise. Not from a car, and no generator.",
                "If your phone has no signal up there, announce it on sotawatch before you leave.",
            ),
            step(
                You,
                "CQ SOTA, CQ SOTA, this is {call} on QA/BC-001.",
                "Try to say the name of the summit in every contact.",
                "If nobody comes, change the band or the mode.",
            ),
            THEY_SEND,
            step(
                You,
                "{them}, you are five nine on QA/BC-001.",
                "Callsign and report are required here.",
                "",
            ),
            THEY_REPORT,
            last(You, "Roger, thank you, 73. {call}, SOTA, QRZ?", NEXT, ""),
        ],
        know: &[
            "Four different stations are needed for the points.",
            "Stations on the same summit do not count.",
            NO_REPEATERS,
        ],
        after: &[
            LOG,
            (
                "Enter your log at SOTA",
                "That is how the points of the summit are counted.",
            ),
        ],
        goal: Some((Activity::Sota, 4)),
    },
];

const SATELLITE: &[Role] = &[Role {
    name: CALLING,
    steps: &[
        step(
            First,
            "Get ready before the pass",
            "Choose the pass in Satellites. You have to hear your own signal from the satellite, so wear headphones.",
            "If you do not hear the satellite, do not send. You would disturb the others.",
        ),
        step(
            You,
            "{call}, {grid}",
            "Your callsign and grid square, once. A pass takes about 10 minutes, so no long CQ.",
            "If you did not hear yourself, correct the antenna and the frequency before you try again.",
        ),
        step(
            They,
            "{call}, {them}, {their_grid}",
            "{them} answers you, from the grid square {their_grid}.",
            "If you got only a part, say what you got.",
        ),
        step(
            You,
            "{them}, you are five nine, {grid}.",
            "Report and grid square. Many only say the grid squares, but give a report too.",
            "",
        ),
        step(
            They,
            "Roger, you are five nine, thank you.",
            "They got your report and gave you one.",
            "",
        ),
        last(
            You,
            "Roger, 73.",
            "Done. Now it is somebody else's turn.",
            "",
        ),
    ],
    know: &[
        "Never send without hearing yourself from the satellite.",
        "For LoTW both logs need the name of the satellite.",
        "For DXCC it only counts towards the one for satellites.",
    ],
    after: AFTER,
    goal: None,
}];

const QO100_KNOW: &[&str] = &[
    "Never be stronger than the beacon.",
    "No FM, and at most 2.7 kHz wide.",
    "Keep away from the beacons and the gaps beside them.",
];
const QO100: &[Role] = &[
    Role {
        name: CALLING,
        steps: &[
            step(
                First,
                "Listen to your own signal",
                "On QO-100 you have to hear yourself while you send. Stay weaker than the beacon, and in the part for SSB.",
                "If you hear the siren of LEILA, use less power at once.",
            ),
            CQ,
            CQ_REPLY,
            CQ_REPORT,
            CQ_THEIRS,
            CQ_END,
        ],
        know: QO100_KNOW,
        after: AFTER,
        goal: None,
    },
    Role {
        name: ANSWERING,
        steps: &ANSWER,
        know: QO100_KNOW,
        after: AFTER,
        goal: None,
    },
];

const PICTURES: &[Role] = &[Role {
    name: CALLING,
    steps: &[
        step(
            First,
            "Listen and wait for a pause",
            "On 14.230 MHz pictures are sent in turns. Do not begin while somebody else is sending.",
            "If their pictures come in slanted or noisy, correct that before you call.",
        ),
        step(
            You,
            "CQ SSTV DE {call}",
            "A picture with your callsign in large letters. The templates in SSTV write it by themselves.",
            "You can also call by voice.",
        ),
        step(
            They,
            "{call} DE {them} 595",
            "A picture as an answer, with your report. The last digit is how good your picture was.",
            "If you cannot read it, ask for it once more.",
        ),
        step(
            You,
            "{them} DE {call} R 575",
            "You got it, and this is your report for them.",
            "",
        ),
        last(
            They,
            "R 73",
            "As a picture or by voice: they got it. Done.",
            "If it does not come, send your report again.",
        ),
    ],
    know: &[
        "A picture from the space station is no contact, but you can keep it.",
        "A report has three digits: 595.",
    ],
    after: AFTER,
    goal: None,
}];

const CONTEST: &[Role] = &[Role {
    name: ANSWERING,
    steps: &[
        step(
            First,
            "Read the rules of the contest",
            "Each contest says what is exchanged, which bands count and until when the log has to be there.",
            "If you are unsure what to say, listen to a few contacts first.",
        ),
        step(
            You,
            "{spelled}",
            "Only your callsign, once, to somebody who calls \"CQ contest\".",
            "If they took somebody else, wait.",
        ),
        step(
            They,
            "{call}, five nine, zero one four.",
            "The report 59 and the serial number 014. Write both down.",
            "Ask: \"Number again, please\".",
        ),
        step(
            You,
            "Roger, five nine, zero zero one.",
            "Your first contact, so 001. It goes up by one each time, and the app counts it for you.",
            "",
        ),
        last(
            They,
            "Thank you. {them}, contest.",
            "\"Thank you\" means that they got it. They go on with the next one.",
            "If they say \"again\", repeat the number.",
        ),
    ],
    know: &[
        "What is exchanged depends on the contest: a number, a zone or a grid square.",
        "One wrong digit can cost you the contact.",
    ],
    after: &[
        LOG,
        (
            "Send the log to the contest",
            "The rules name the last day. Send it even if you do not care about the points.",
        ),
    ],
    goal: None,
}];

pub const KINDS: [Kind; 11] = [
    kind("Voice (SSB)", "listen", VOICE),
    kind("Repeater (FM)", "handheld", REPEATER),
    kind("FT8 and FT4", "ft8", FT8),
    kind("Morse code (CW)", "key", MORSE),
    kind("PSK31 and RTTY", "data", TYPED),
    kind("Park (POTA)", "tag", PARK),
    kind("Summit (SOTA)", "raise", SUMMIT),
    kind("Satellite (FM)", "sat", SATELLITE),
    kind("QO-100", "dish", QO100),
    kind("Pictures (SSTV)", "sstv", PICTURES),
    kind("Contest", "award", CONTEST),
];

const fn kind(name: &'static str, picture: &'static str, roles: &'static [Role]) -> Kind {
    Kind {
        name,
        picture,
        roles,
    }
}

/// What makes a contact, everywhere.
pub const NEEDS: [(&str, &str); 3] = [
    ("Both callsigns", "You have theirs, and they have yours"),
    ("Both reports", "The one you gave and the one you got"),
    ("Both said \"received\"", "Roger, R or RR73"),
];

/// A line of the first page.
pub struct Line {
    pub what: &'static str,
    pub is_contact: bool,
    pub when: &'static str,
    pub points: &'static str,
    /// Name of a kind and place of its role.
    pub leads: Option<(&'static str, usize)>,
}

const fn line(
    what: &'static str,
    when: &'static str,
    points: &'static str,
    kind: &'static str,
    role: usize,
) -> Line {
    Line {
        what,
        is_contact: true,
        when,
        points,
        leads: Some((kind, role)),
    }
}

const ROGER: &str = "Once both have said that they got the report";
const CARDS: &str = "LoTW or a card";

pub const LINES: [Line; 10] = [
    line("Voice", ROGER, CARDS, "Voice (SSB)", 0),
    line(
        "FT8 and FT4",
        "Once RR73 is sent or received",
        CARDS,
        "FT8 and FT4",
        0,
    ),
    line(
        "Morse code, PSK31, RTTY",
        "Once both have sent R",
        CARDS,
        "Morse code (CW)",
        0,
    ),
    line(
        "Park, from home",
        "Once the station in the park has you in its log",
        "Nothing, the points come by themselves",
        "Park (POTA)",
        0,
    ),
    line(
        "Park, from inside",
        "Each one counts; the park needs 10 in one day (UTC)",
        "Upload the log to pota.app",
        "Park (POTA)",
        1,
    ),
    line(
        "Summit",
        "Each one counts; the summit needs 4 stations",
        "Both enter their logs at SOTA",
        "Summit (SOTA)",
        0,
    ),
    line(
        "Satellite and QO-100",
        ROGER,
        "LoTW, with the name of the satellite",
        "Satellite (FM)",
        0,
    ),
    line(
        "Through a repeater",
        ROGER,
        "Not for DXCC, parks or summits",
        "Repeater (FM)",
        0,
    ),
    line(
        "Contest",
        "Once both have the number of the other",
        "Send the log to the contest",
        "Contest",
        0,
    ),
    Line {
        what: "I only listened",
        is_contact: false,
        when: "They did not hear you",
        points: "You can send a listener report",
        leads: None,
    },
];

/// Ways to have a contact confirmed: name, whether DXCC takes it, and what to know.
pub const WAYS: [(&str, bool, &str); 4] = [
    (
        "LoTW",
        true,
        "Both upload. Same band, same kind of mode, and the beginnings at most 30 minutes apart.",
    ),
    (
        "QSL card on paper",
        true,
        "You need the card itself, not a picture of it.",
    ),
    (
        "eQSL",
        false,
        "Good for the awards of eQSL and some others.",
    ),
    (
        "Match in Club Log",
        false,
        "Shows what you still lack, but it is no confirmation.",
    ),
];

pub const TO_CONFIRM: [&str; 3] = [
    "Write the contact into the log. The time is always UTC.",
    "Send the log to LoTW. The screen Online logs does it.",
    "Wait. Once the other station uploads too, the log says that it is confirmed.",
];

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum At {
    #[default]
    Counts,
    /// Place in [`KINDS`] and in its roles.
    Kind(usize, usize),
    Confirm,
}

#[derive(Default)]
pub struct Guide {
    pub at: At,
    /// Which side of FT8 the running contact showed last.
    followed: Option<usize>,
}

/// The page that follows what the app does.
const FOLLOWING: &str = "FT8 and FT4";

/// Which role and step of the FT8 page a message belongs to.
fn step_of(step: FtStep) -> Option<(usize, usize)> {
    Some(match step {
        FtStep::Cq => (0, 1),
        FtStep::Report => (0, 3),
        FtStep::Received => (0, 5),
        FtStep::Answer => (1, 1),
        FtStep::ReportBack => (1, 3),
        FtStep::Bye => (1, 5),
        FtStep::Done => return None,
    })
}

/// How far a park or a summit is.
pub struct Progress {
    pub reference: String,
    pub done: usize,
    pub needed: usize,
}

impl At {
    /// Without a role it is the first.
    fn find(name: &str, role: Option<&str>) -> Option<Self> {
        match (Self::named(name, 0)?, role) {
            (At::Kind(kind, _), Some(role)) => {
                let mut roles = KINDS[kind].roles.iter();
                let place = roles.position(|r| r.name.eq_ignore_ascii_case(role))?;
                Some(At::Kind(kind, place))
            }
            (at, _) => Some(at),
        }
    }

    fn named(name: &str, role: usize) -> Option<Self> {
        let same = |other: &str| other.eq_ignore_ascii_case(name);
        if same(COUNTS) {
            return Some(At::Counts);
        }
        if same(CONFIRM) {
            return Some(At::Confirm);
        }
        let kind = KINDS.iter().position(|k| same(k.name))?;
        (role < KINDS[kind].roles.len()).then_some(At::Kind(kind, role))
    }
}

impl Station {
    /// Shows the guide: in its own window on a computer, in front of the others, and as a page elsewhere.
    pub fn open_contact_guide(&mut self) {
        // A station with only this app on its screen has nothing that could manage windows.
        if crate::MOBILE || self.whole_screen || phone() || touch() {
            return self.show(Screen::Guide);
        }
        if self.is_out(Module::Guide) {
            self.again.insert(Module::Guide);
        } else {
            self.take_out(Module::Guide);
        }
    }

    pub fn show_in_guide(&mut self, at: At) {
        self.contact_guide.at = at;
        self.scrolled
            .of("contact guide")
            .set_offset(Default::default());
    }

    fn is_followed(at: At) -> bool {
        matches!(at, At::Kind(kind, _) if KINDS[kind].name == FOLLOWING)
    }

    /// The step of this page where the FT8 contact is that is being made now.
    pub fn guide_now(&self, at: At) -> Option<usize> {
        let At::Kind(_, shown) = at else { return None };
        let present = self.ft8_present().filter(|_| Self::is_followed(at))?;
        let (role, step) = step_of(present.step)?;
        // The goodbye is the last one, nothing is waited for.
        let last = KINDS.iter().find(|k| k.name == FOLLOWING)?.roles[role]
            .steps
            .len()
            - 1;
        (role == shown).then_some((step + usize::from(present.waits)).min(last))
    }

    /// Turns the open FT8 page to the side of the contact that is being made. Who looks at the other side after that may do so.
    pub fn follow_in_guide(&mut self) {
        let role = self.ft8_present().and_then(|p| step_of(p.step));
        let role = role.map(|r| r.0);
        if role == self.contact_guide.followed {
            return;
        }
        self.contact_guide.followed = role;
        if let (At::Kind(kind, _), Some(role)) = (self.contact_guide.at, role)
            && Self::is_followed(self.contact_guide.at)
        {
            self.contact_guide.at = At::Kind(kind, role);
        }
    }

    /// The callsign that is typed into the log right now, or an invented one.
    fn guided_call(&self) -> String {
        let typed = self.quick_line().calls.into_iter().next();
        typed.unwrap_or_else(|| "Q1ABC".into())
    }

    /// Words of the guide with the callsigns, name and locator in their places.
    pub fn guide_words(&self, at: At, text: &str) -> String {
        let or = |text: &str, other: &str| match text.trim() {
            "" => other.to_string(),
            own => own.to_string(),
        };
        let call = or(self.text("Callsign"), "Q0AAA").to_uppercase();
        let name = or(self.text(crate::cards::OWN[0].0), "Deniz");
        let grid = or(self.text("Grid locator"), "KM69").to_uppercase();
        let grid: String = grid.chars().take(4).collect();
        let present = self.ft8_present().filter(|_| Self::is_followed(at));
        let (mut them, mut their_grid) = (self.guided_call(), "JO62".to_string());
        // As an example, the one who calls hears the other one better.
        let (mut sent, mut received) = match at {
            At::Kind(_, 1) => (-12, -8),
            _ => (-8, -12),
        };
        if let Some(present) = present {
            them = present.with.unwrap_or(them);
            their_grid = present.their_grid.unwrap_or(their_grid);
            sent = present.reports.0.unwrap_or(sent);
            received = present.reports.1.unwrap_or(received);
        }
        let spelled = |call: &str| words_for(call, true, true);
        text.replace("{call}", &call)
            .replace("{spelled}", &spelled(&call))
            .replace("{name}", &name)
            .replace("{NAME}", &name.to_uppercase())
            .replace("{grid}", &grid)
            .replace("{them}", &them)
            .replace("{their_grid}", &their_grid)
            .replace("{sent}", &format!("{sent:+03}"))
            .replace("{received}", &format!("{received:+03}"))
            .replace("{them_spelled}", &spelled(&them))
    }

    /// The contacts of today, in UTC, from the park or summit of the last of them.
    pub fn guide_progress(&self, activity: Activity, needed: usize) -> Progress {
        let today = date_at(now());
        let entries = self.contacts.iter().filter(|c| c.date == today);
        let entries: Vec<_> = entries.filter_map(|c| self.entry(&c.id)).collect();
        let latest = entries
            .iter()
            .filter(|e| !e.own_references(activity).is_empty())
            .max_by_key(|e| e.began());
        let reference = latest.and_then(|e| e.own_references(activity).into_iter().next());
        let reference = reference.unwrap_or_default();
        let here = entries
            .iter()
            .filter(|e| e.own_references(activity).contains(&reference));
        // The same station counts once on a summit, and in a park once for each band, kind of mode and park.
        let mut counted: Vec<String> = here
            .map(|e| {
                let call = e.get("CALL").to_uppercase();
                match activity {
                    Activity::Sota => call,
                    _ => format!(
                        "{call} {} {} {}",
                        e.band(),
                        e.mode(),
                        e.references(activity).join(",")
                    ),
                }
            })
            .collect();
        counted.sort();
        counted.dedup();
        Progress {
            reference,
            done: counted.len(),
            needed,
        }
    }

    fn guide_role(&self, at: At, role: &Role) -> Value {
        let now = self.guide_now(at);
        let steps = role.steps.iter().enumerate().map(|(i, s)| {
            json!({"who": s.who.label(), "says": self.guide_words(at, s.says), "means": self.guide_words(at, s.means),
                "otherwise": s.otherwise, "now": now == Some(i), "counts_from_here": s.counts})
        });
        let after = role
            .after
            .iter()
            .map(|(what, how)| json!({"what": what, "how": how}));
        let goal = role.goal.map(|(activity, needed)| {
            let progress = self.guide_progress(activity, needed);
            json!({"reference": progress.reference, "contacts_today": progress.done, "needed": needed})
        });
        json!({"role": role.name, "steps": steps.collect::<Vec<_>>(), "good_to_know": role.know,
            "afterwards": after.collect::<Vec<_>>(), "progress": goal})
    }

    /// Everything on the page with this name, for other programs. Without a name, the list of pages and what counts.
    pub fn guide_page(
        &mut self,
        page: Option<&str>,
        role: Option<&str>,
        show: bool,
    ) -> Result<Value, String> {
        let at = match page {
            Some(page) => At::find(page, role)
                .ok_or("There is no such page or role. Without page, all are listed")?,
            None => At::Counts,
        };
        if show {
            self.show_in_guide(at);
            self.open_contact_guide();
        }
        Ok(match at {
            At::Counts => {
                let lines = LINES.iter().map(|l| {
                    json!({"what": l.what, "is_contact": l.is_contact, "when": l.when, "for_awards": l.points})
                });
                let kinds = KINDS.iter().map(|k| {
                    json!({"page": k.name, "roles": k.roles.iter().map(|r| r.name).collect::<Vec<_>>()})
                });
                json!({"needed": NEEDS.map(|n| n.0), "what_counts": lines.collect::<Vec<_>>(),
                    "pages": kinds.collect::<Vec<_>>(), "more_pages": [COUNTS, CONFIRM]})
            }
            At::Kind(kind, role) => {
                let kind = &KINDS[kind];
                let mut page = self.guide_role(at, &kind.roles[role]);
                page["page"] = kind.name.into();
                page
            }
            At::Confirm => {
                let ways = WAYS.iter().map(
                    |(way, dxcc, about)| json!({"way": way, "for_dxcc": dxcc, "about": about}),
                );
                json!({"to_do": TO_CONFIRM, "ways": ways.collect::<Vec<_>>()})
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_contact_counts_from_some_step_on() {
        for kind in KINDS {
            for role in kind.roles {
                let counts = role.steps.iter().filter(|s| s.counts).count();
                assert_eq!(counts, 1, "{}, {}", kind.name, role.name);
                let both = [Who::You, Who::They];
                let there = both.map(|who| role.steps.iter().any(|s| s.who == who));
                assert_eq!(there, [true; 2], "{}", kind.name);
            }
        }
    }

    #[test]
    fn messages_stand_at_their_step() {
        let ft8 = KINDS.iter().find(|k| k.name == FOLLOWING).unwrap();
        let ends = [
            (FtStep::Cq, "{grid}"),
            (FtStep::Answer, "{grid}"),
            (FtStep::Report, " {sent}"),
            (FtStep::ReportBack, " R{sent}"),
            (FtStep::Received, " RR73"),
            (FtStep::Bye, " 73"),
        ];
        for (step, end) in ends {
            let (role, place) = step_of(step).unwrap();
            let step = &ft8.roles[role].steps[place];
            assert!(step.who == Who::You && step.says.ends_with(end), "{end}");
        }
    }

    #[test]
    fn lines_lead_somewhere() {
        for line in &LINES {
            if let Some((name, role)) = line.leads {
                assert!(At::named(name, role).is_some(), "{name}");
            }
        }
    }
}
