// SPDX-License-Identifier: MPL-2.0

//! What is said between the app and a controller, to find out why something does not work.

use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Sent,
    Received,
    /// Connected, lost and the like.
    Note,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    pub time: SystemTime,
    pub class: Class,
    /// Bytes that are no letters are written as `<0d>`.
    pub text: String,
    /// Belongs to the regular question where the antenna is.
    pub routine: bool,
}
