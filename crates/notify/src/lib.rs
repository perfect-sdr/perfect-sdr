// SPDX-License-Identifier: MPL-2.0

//! Tells somebody about something who is not looking at the window.
//!
//! [`mail`] sends a letter through the mail server of the person. [`speech`] reads a text aloud with the voice of the
//! system. [`tone`] makes short sounds and reads WAV files; playing them is left to the app. [`light`] switches signal
//! lights on USB, and tells programs in the network that have a light.
//!
//! Nothing here knows why there is something to tell. [`mail::send`] waits for the network, so it belongs in a thread.
//! [`speech::Speaker`] and [`light::show`] have threads of their own.

pub mod light;
pub mod mail;
pub mod speech;
pub mod tone;
