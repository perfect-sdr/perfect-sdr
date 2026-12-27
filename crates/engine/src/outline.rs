// SPDX-License-Identifier: MPL-2.0

//! The picture of a recording: how loud it is from its start to its end.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use crate::play::{Sound, open};

/// Blocks that are read for one column of a file in which one can jump for nothing.
const LOOKS: usize = 4;

/// The loudest value of each column, 0 to 1, as far as it is known. The reading ends when this is dropped.
#[derive(Clone, Default)]
pub struct Outline(Arc<Mutex<Vec<f32>>>);

impl Outline {
    /// Looks at a recording in a thread of its own. A long one takes a few seconds.
    pub fn of(path: &Path, columns: usize) -> Self {
        let outline = Self::default();
        let (weak, path) = (Arc::downgrade(&outline.0), path.to_path_buf());
        let put = move |column: f32| match weak.upgrade() {
            Some(all) => {
                all.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(column);
                true
            }
            None => false,
        };
        // Without a picture it can still be played.
        let _ = std::thread::Builder::new()
            .name("sdr-outline".into())
            .spawn(move || _ = open(&path).and_then(|sound| look(sound, columns, put)));
        outline
    }

    pub fn columns(&self) -> Vec<f32> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn look(
    mut sound: Box<dyn Sound>,
    columns: usize,
    mut put: impl FnMut(f32) -> bool,
) -> std::io::Result<()> {
    let length = sound.length();
    let mut values = Vec::new();
    let loudest = |values: &[f32]| values.iter().fold(0f32, |m, x| m.max(x.abs()));
    let ends: Vec<u64> = (1..=columns as u64)
        .map(|c| (u128::from(length) * u128::from(c) / columns as u128) as u64)
        .collect();
    let (mut at, mut start) = (0, 0);
    for end in ends {
        let mut most = 0f32;
        if sound.is_quick() {
            at = start;
            sound.go_to(at)?;
        }
        let mut looks = 0;
        while at < end && !(sound.is_quick() && looks == LOOKS) {
            // What is left of the block before belongs here too.
            if values.is_empty() || sound.is_quick() {
                sound.read(&mut values)?;
            }
            if values.is_empty() {
                return Ok(());
            }
            let count = values.len().min((end - at) as usize);
            most = most.max(loudest(&values[..count]));
            values.drain(..count);
            at += count as u64;
            looks += 1;
        }
        start = end;
        if !put(most.min(1.0)) {
            return Ok(());
        }
    }
    Ok(())
}
