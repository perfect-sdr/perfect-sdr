// SPDX-License-Identifier: MPL-2.0

//! What is sent next in a contact, from what was heard.

use super::message::{Call, Message, Say, To};

/// Where a contact stands, by what we send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// We call everybody.
    #[default]
    Cq,
    /// We answer and say where we are.
    Answer,
    /// We say how strong the other station is.
    Report,
    /// The same, and that its report was received.
    ReportBack,
    /// Everything was received.
    Received,
    /// Goodbye.
    Bye,
    /// Nothing is left to send.
    Done,
}

/// A contact, from the call to the goodbye.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    /// The own callsign.
    own: String,
    /// The own place, with four letters.
    grid: String,
    /// Who shall answer a call to everybody.
    word: Option<String>,
    step: Step,
    /// The other station.
    with: Option<String>,
    their_grid: Option<String>,
    /// How strong the other station is here, and we are there.
    sent: Option<i32>,
    received: Option<i32>,
    /// A message of one's own that is sent once instead of what the contact would say.
    text: Option<Message>,
}

impl Contact {
    /// Calls everybody. `word` says who shall answer, such as "DX" or "POTA".
    pub fn cq(own: &str, grid: &str, word: Option<&str>) -> Self {
        Self {
            own: own.into(),
            grid: grid.chars().take(4).collect::<String>().to_uppercase(),
            word: word.map(Into::into),
            ..Default::default()
        }
    }

    /// Sends one message of one's own, such as a free text, and nothing after it.
    pub fn text(own: &str, message: Message) -> Self {
        Self {
            own: own.into(),
            step: Step::Bye,
            text: Some(message),
            ..Default::default()
        }
    }

    /// Answers a station that was heard with this strength.
    pub fn answer(own: &str, grid: &str, heard: &Message, snr: f32) -> Option<Self> {
        let from = heard.from().filter(|from| *from != own)?;
        let mut contact = Self {
            step: Step::Answer,
            with: Some(from.into()),
            their_grid: heard.grid().map(Into::into),
            sent: Some(rounded(snr)),
            ..Self::cq(own, grid, None)
        };
        if heard.is_for(own) {
            contact.hear(heard, snr);
        }
        Some(contact)
    }

    pub fn step(&self) -> Step {
        self.step
    }

    /// The other station, once there is one.
    pub fn with(&self) -> Option<&str> {
        self.with.as_deref()
    }

    pub fn their_grid(&self) -> Option<&str> {
        self.their_grid.as_deref()
    }

    /// The reports that were sent and received, in dB.
    pub fn reports(&self) -> (Option<i32>, Option<i32>) {
        (self.sent, self.received)
    }

    /// Whether both have the report of the other, so that it counts.
    pub fn is_complete(&self) -> bool {
        self.sent.is_some()
            && self.received.is_some()
            && matches!(self.step, Step::Received | Step::Bye | Step::Done)
    }

    /// Goes on after a message from the other station. `false` if it changes nothing.
    pub fn hear(&mut self, message: &Message, snr: f32) -> bool {
        if self.text.is_some() {
            return false;
        }
        let Some(from) = message.from() else {
            return false;
        };
        let say = match message {
            Message::Contact { say, .. } if message.is_for(&self.own) => say.clone(),
            // An expedition says goodbye to one and gives a report to another.
            Message::Two { done, .. } if done.name() == Some(&self.own) => Say::Rr73,
            Message::Two { report, .. } if message.is_for(&self.own) => Say::Report(*report, false),
            _ => return false,
        };
        match &self.with {
            Some(with) if with != from => return false,
            Some(_) => {}
            None if self.step == Step::Cq => {
                self.with = Some(from.into());
            }
            None => return false,
        }
        let before = (self.step, self.received);
        let next = match say {
            Say::Nothing | Say::Grid(..) => Step::Report,
            Say::Report(db, false) => {
                self.received = Some(db);
                Step::ReportBack
            }
            Say::Report(db, true) => {
                self.received = Some(db);
                Step::Received
            }
            Say::Rrr | Say::Rr73 => Step::Bye,
            Say::Bye => Step::Done,
        };
        if let Say::Grid(grid, _) = say {
            self.their_grid = Some(grid);
        }
        // The report stays the same until the end, also if the strength changes.
        self.sent.get_or_insert(rounded(snr));
        self.step = next;
        (self.step, self.received) != before
    }

    /// What was just sent is out. After the goodbye nothing follows.
    pub fn sent(&mut self) {
        if self.step == Step::Bye {
            self.step = Step::Done;
        }
    }

    /// The message to send now.
    pub fn message(&self) -> Option<Message> {
        self.message_at(self.step)
    }

    /// The message of any step, for a choice by hand.
    pub fn message_at(&self, step: Step) -> Option<Message> {
        if let Some(text) = &self.text {
            return (step != Step::Done).then(|| text.clone());
        }
        let own = Call::Full(self.own.clone());
        let place = Say::Grid(self.grid.clone(), false);
        let report = self.sent.unwrap_or_default();
        let say = match step {
            Step::Cq => return Some(Message::contact(To::Cq(self.word.clone()), own, place)),
            Step::Answer => place,
            Step::Report => Say::Report(report, false),
            Step::ReportBack => Say::Report(report, true),
            Step::Received => Say::Rr73,
            Step::Bye => Say::Bye,
            Step::Done => return None,
        };
        let with = Call::Full(self.with.clone()?);
        Some(Message::contact(To::Station(with), own, say))
    }
}

/// Reports that every program can read.
fn rounded(snr: f32) -> i32 {
    (snr.round() as i32).clamp(-30, 30)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> Message {
        Message::parse(text).unwrap()
    }

    fn next(contact: &Contact) -> String {
        contact.message().map(|m| m.to_string()).unwrap_or_default()
    }

    /// A message of one's own is sent once, whatever is heard meanwhile.
    #[test]
    fn an_own_text_is_sent_once() {
        let mut contact = Contact::text("Q0OWN", message("TNX 73 GL"));
        assert_eq!(next(&contact), "TNX 73 GL");
        assert!(!contact.hear(&message("Q0OWN Q1ABC -05"), -3.0));
        assert_eq!((contact.with(), contact.is_complete()), (None, false));
        contact.sent();
        assert_eq!((contact.step(), contact.message()), (Step::Done, None));
    }

    /// Two stations talk until both are done.
    #[test]
    fn a_contact_goes_from_the_call_to_the_goodbye() {
        let mut caller = Contact::cq("Q1ABC", "JO62qm", None);
        assert_eq!(next(&caller), "CQ Q1ABC JO62");
        let heard = caller.message().unwrap();
        let mut other = Contact::answer("Q22XYZ", "FN42", &heard, -11.6).unwrap();
        let mut said = vec![next(&caller)];
        for _ in 0..4 {
            let sent = other.message();
            other.sent();
            let Some(sent) = sent else { break };
            said.push(sent.to_string());
            caller.hear(&sent, -7.2);
            let Some(sent) = caller.message() else { break };
            said.push(sent.to_string());
            caller.sent();
            other.hear(&sent, -11.0);
        }
        let expected = [
            "CQ Q1ABC JO62",
            "Q1ABC Q22XYZ FN42",
            "Q22XYZ Q1ABC -07",
            "Q1ABC Q22XYZ R-12",
            "Q22XYZ Q1ABC RR73",
            "Q1ABC Q22XYZ 73",
        ];
        assert_eq!(said, expected);
        assert!(caller.is_complete() && other.is_complete());
        assert_eq!(caller.reports(), (Some(-7), Some(-12)));
        assert_eq!(other.reports(), (Some(-12), Some(-7)));
        assert_eq!(
            (caller.with(), caller.their_grid()),
            (Some("Q22XYZ"), Some("FN42"))
        );
        assert_eq!(other.their_grid(), Some("JO62"));
    }

    #[test]
    fn only_the_own_contact_goes_on() {
        let mut contact =
            Contact::answer("Q1ABC", "JO62", &message("CQ Q22XYZ FN42"), 3.0).unwrap();
        for other in [
            "Q3AAA Q22XYZ -03",
            "Q1ABC Q3AAA -03",
            "CQ Q22XYZ FN42",
            "HELLO",
        ] {
            assert!(!contact.hear(&message(other), 0.0), "{other}");
        }
        assert_eq!(
            (contact.step(), next(&contact)),
            (Step::Answer, "Q22XYZ Q1ABC JO62".into())
        );
        assert!(!contact.is_complete());
        assert!(contact.hear(&message("Q1ABC Q22XYZ +05"), 0.0));
        assert_eq!(next(&contact), "Q22XYZ Q1ABC R+03");
        assert!(!contact.hear(&message("Q1ABC Q22XYZ +05"), 0.0));
        assert!(contact.hear(&message("Q1ABC Q22XYZ RR73"), 0.0));
        assert_eq!(next(&contact), "Q22XYZ Q1ABC 73");
        contact.sent();
        assert_eq!((contact.step(), contact.message()), (Step::Done, None));
    }

    /// Somebody calls us with a report at once, or the first messages were missed.
    #[test]
    fn begins_in_the_middle() {
        let contact =
            Contact::answer("Q1ABC", "JO62", &message("Q1ABC Q22XYZ -15"), -20.0).unwrap();
        assert_eq!(next(&contact), "Q22XYZ Q1ABC R-20");
        assert_eq!(
            Contact::answer("Q1ABC", "JO62", &message("CQ Q1ABC JO62"), 0.0),
            None
        );
        assert_eq!(
            Contact::answer("Q1ABC", "JO62", &message("HELLO"), 0.0),
            None
        );
        let contact = Contact::cq("Q1ABC", "JO62", Some("POTA"));
        assert_eq!(next(&contact), "CQ POTA Q1ABC JO62");
        assert_eq!(contact.message_at(Step::Report), None);
    }

    #[test]
    fn long_callsigns_work_too() {
        let heard = message("CQ Q0/Q1ABC");
        let contact = Contact::answer("Q22XYZ", "FN42", &heard, -3.0).unwrap();
        assert_eq!(next(&contact), "Q0/Q1ABC <Q22XYZ>");
        let report = contact.message_at(Step::ReportBack).unwrap();
        assert_eq!(report.to_string(), "<Q0/Q1ABC> Q22XYZ R-03");
    }

    #[test]
    fn an_expedition_answers_two_at_once() {
        let mut contact = Contact::answer("Q1ABC", "JO62", &message("CQ Q9A AA00"), -3.0).unwrap();
        let full = |call: &str| Call::Full(call.into());
        let two = |done: &str, next: &str| Message::Two {
            done: full(done),
            next: full(next),
            from: Call::Hashed("Q9A".into()),
            report: -8,
        };
        assert!(contact.hear(&two("Q22XYZ", "Q1ABC"), -3.0));
        assert_eq!(next(&contact), "Q9A Q1ABC R-03");
        assert!(contact.hear(&two("Q1ABC", "Q22XYZ"), -3.0));
        assert_eq!(contact.step(), Step::Bye);
    }
}
