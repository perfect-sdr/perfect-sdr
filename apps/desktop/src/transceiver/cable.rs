// SPDX-License-Identifier: MPL-2.0

//! The sound of a transceiver that has it on the same cable as its commands, such as the (tr)uSDX. It can be chosen like
//! a sound card, and is what is meant if nothing is chosen.

use std::sync::Arc;

use perfect_sdr_engine::cable::{self, Cable};
use perfect_sdr_rig as rig;

use super::*;

/// In the place of the id of a sound card.
pub const ID: &str = "cable:radio";
pub const NAME: &str = "The cable of the radio";

struct Line(Arc<rig::Cable>);

impl Cable for Line {
    fn listen(&self, on: bool) {
        self.0.listen(on);
    }

    fn prepare(&self, on: bool) {
        self.0.prepare(on);
    }

    fn take(&self) -> (f64, Vec<f32>) {
        self.0.take()
    }

    fn send_rate(&self) -> u32 {
        self.0.send_rate()
    }

    fn room(&self) -> usize {
        self.0.room()
    }

    fn give(&self, sound: &[f32]) {
        self.0.give(sound);
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn problem(&self) -> Option<String> {
        self.0.problem()
    }
}

/// Makes the sound of this radio the one behind [`ID`].
pub(super) fn lay(rig: &Rig) {
    if let Some(line) = rig.cable() {
        cable::lay(ID, Arc::new(Line(line)));
    }
}

impl Station {
    /// Whether the chosen transceiver has its sound on its cable.
    pub fn has_cable_sound(&self) -> bool {
        let is_direct = [setup::CABLE, setup::LAN].contains(&self.option(WAY));
        is_direct && setup::model(self.option(setup::MODEL)).is_some_and(|m| m.sound.is_some())
    }

    /// The sound card that leads to the radio, or its cable. Empty if a person has to choose.
    pub(super) fn sound_to_radio(&self) -> &str {
        match self.text(send::SOUND) {
            "" if self.has_cable_sound() => ID,
            chosen => chosen,
        }
    }
}
