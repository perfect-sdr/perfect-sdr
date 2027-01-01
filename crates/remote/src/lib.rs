// SPDX-License-Identifier: MPL-2.0

//! The line between the app and a station somewhere else.
//!
//! A station is a small program beside a radio, see `apps/station`. It opens a [`Door`], the app comes with [`dial`], and
//! both have a [`Link`] then, which carries [`Message`]s both ways over one TCP connection:
//!
//! - Whoever does not know the password gets no further than the door, and learns nothing that would help to guess it, see
//!   `secret.rs`. Everything after that is encrypted.
//! - Sound and pictures of the band are made small. If the network is too slow for them, the oldest are left out, so that
//!   the rest does not come later and later.
//! - Both sides hear from each other several times a second and notice within seconds that the line is dead.

mod door;
mod find;
mod knock;
mod link;
mod message;
mod office;
mod peers;
mod plan;
mod secret;
mod sound;
mod user;

pub use door::{Door, Guests, Knocking, Way, dial, dial_by, knock};
pub use find::{Found, UNNAMED, find};
pub use knock::{Knock, PATIENCE, Waiting};
pub use link::{Line, Link, Mouth};
pub use message::{
    About, Answer, Ask, Band, MOST_SAMPLES, Message, Move, Order, PIECE, Piece, RadioName, Report,
    Rotator, Sender, Sent, Share, State, Steer, View, Wanted, What,
};
pub use office::{Office, TOO_OLD};
pub use perfect_sdr_source::station::{
    DEFAULT_PORT, SCHEME, divide, is_address, radio_name, with_radio, without_scheme,
};
pub use plan::{LONGEST_PLAN, MOST_CHANNELS, Plan, PlanChannel, Repeat, When};
pub use secret::{SHORTEST_PASSWORD, new_password};
pub use sound::{BLOCK, Decoder, Encoder, Wave};
pub use user::{Rights, Tag, User};

/// How much is sent over the network. The first is for a phone on the road, the last for the own network.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quality {
    Low,
    #[default]
    Normal,
    High,
}

impl Quality {
    pub const ALL: [Self; 3] = [Self::Low, Self::Normal, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.name() == name)
    }

    /// Most levels of a picture of the band, and most pictures in a second.
    pub fn picture(self) -> (usize, f64) {
        match self {
            Self::Low => (1024, 8.0),
            Self::Normal => (2048, 12.5),
            Self::High => (8192, 25.0),
        }
    }
}
