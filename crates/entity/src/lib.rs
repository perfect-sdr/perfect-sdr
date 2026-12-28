// SPDX-License-Identifier: MPL-2.0

//! Who a callsign belongs to, and what a logbook is worth.
//!
//! [`Countries`] finds the DXCC entity, the zones and the place of a callsign. [`Worked`] says what of it was worked and
//! confirmed before, for example to color spots. [`Award`] is read from a file and counts what a logbook has of it.
//! [`Person`] is what a callbook knows about somebody. Nothing here reads files or asks the internet.

mod answers;
mod award;
mod callbook;
mod country;
mod exception;
mod lists;
mod members;
mod person;
mod qso;
mod section;
mod way;
mod worked;

pub use answers::{HamQth, Qrz, read_callook, read_hamcall, read_hamqth, read_qrz, read_qrzcq};
pub use award::{
    Award, Cell, Condition, Filter, Part, Row, Satellites, Score, Stage, Tally, Totals, Year,
    built_in, built_in_text,
};
pub use callbook::{read_canada, read_table, read_usa};
pub use country::{Countries, Entity, Place, prefix};
pub use exception::{Exception, day_in, day_words};
pub use lists::{Known, List};
pub use members::{Members, Roll, Roster};
pub use person::{How, Mail, Person, adif_place, base_call, grid_place, write_way};
pub use qso::{BANDS, Class, Kind, MODES, Proof, Proofs, Qso, SATELLITE, band_name, mode_name};
pub use section::section;
pub use way::{Way, way};
pub use worked::{
    About, Marks, Standing, Standings, Status, Step, Thing, Wanted, Worked, state_key,
};
