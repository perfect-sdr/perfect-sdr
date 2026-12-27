// SPDX-License-Identifier: MPL-2.0

//! Countries and awards from the logbook, and the callbook.

use gpui::TestAppContext;
use perfect_sdr_entity::Status;
use serde_json::json;

use super::{Device, Running};

#[gpui::test]
fn knows_what_a_contact_would_be_worth(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let ask = |app: &mut Running, call: &'static str, hz, mode: &'static str| {
        app.look(move |s| s.standing(call, hz, mode))
    };
    let s = ask(&mut app, "DL0XYZ", 14.2e6, "USB");
    assert_eq!((s.entity, s.country), (Some(230), Status::New));
    app.call(
        "log_contact",
        json!({"call": "DL0XYZ", "frequency_hz": 14.2e6, "mode": "SSB"}),
    );
    let s = ask(&mut app, "DL1ABC", 14.2e6, "USB");
    assert_eq!((s.country, s.slot), (Status::Worked, Status::Worked));
    assert_eq!((s.call, s.zone), (Status::New, Status::Worked));
    let s = ask(&mut app, "DL1ABC", 14.03e6, "CW");
    assert_eq!((s.band, s.slot), (Status::Worked, Status::New));
    // Another callsign of the same person begins anew.
    let own = |call: &str| json!({"action": "add", "callsign": call, "grid": "JO62"});
    app.call("own_callsign", own("Q1ABC"));
    app.call("own_callsign", own("Q2ABC"));
    let s = ask(&mut app, "DL1ABC", 14.2e6, "USB");
    assert_eq!(s.country, Status::New);
}
