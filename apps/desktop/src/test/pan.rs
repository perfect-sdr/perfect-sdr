// SPDX-License-Identifier: MPL-2.0

//! Dragging the band and the receiver with the mouse.

use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};
use serde_json::json;

use super::{Device, Running};

/// Frequency of the selected receiver, center and width of its picture.
fn place(app: &mut Running) -> (f64, f64, f64) {
    app.look(|s| {
        let rx = s.receiver().unwrap();
        let radio = s.radio(rx.device).unwrap();
        (rx.frequency, radio.center, radio.span)
    })
}

/// Where a frequency is on the screen; `down` is 0 at the top of the display and 1 at its bottom.
fn at(app: &mut Running, hz: f64, down: f32) -> Point<Pixels> {
    app.look(|s| {
        let radio = s.radio(s.receiver().unwrap().device).unwrap();
        let scope = radio.scope.borrow();
        let y = scope.bounds.top() + scope.bounds.size.height * down;
        let low = f32::from(scope.bounds.left()) as usize;
        (low..low + 4000)
            .map(|x| point(px(x as f32), y))
            .filter(|p| scope.frequency_at(*p, radio.center, radio.span).is_some())
            .min_by(|a, b| {
                let away = |p: &Point<Pixels>| {
                    (scope.frequency_at(*p, radio.center, radio.span).unwrap().0 - hz).abs()
                };
                away(a).total_cmp(&away(b))
            })
            .unwrap()
    })
}

fn hold(app: &mut Running, from: Point<Pixels>, to: Point<Pixels>) {
    let none = Modifiers::default();
    app.cx.simulate_mouse_down(from, MouseButton::Left, none);
    for part in [0.3, 0.6, 1.0] {
        let between = from + (to - from) * part;
        app.cx.simulate_mouse_move(between, MouseButton::Left, none);
    }
}

fn drag(app: &mut Running, from: Point<Pixels>, to: Point<Pixels>) {
    hold(app, from, to);
    app.cx
        .simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
}

#[gpui::test]
fn the_mouse_drags_the_band_and_the_receiver(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "Receive"}));
    app.wait(0.3);
    // In the spectrum, in the waterfall and in the 3D view.
    for (deep, down) in [(false, 0.2), (false, 0.8), (true, 0.8)] {
        app.call("set", json!({"values": {"3D view": deep}}));
        app.wait(0.2);
        let (tuned, center, span) = place(&mut app);
        let near = span / 100.0;

        // Beside the receiver: what was under the mouse goes along, the receiver stays on its frequency.
        let free = if tuned > center { -0.3 } else { 0.1 };
        let from = at(&mut app, center + span * free, down);
        let to = at(&mut app, center + span * (free + 0.2), down);
        drag(&mut app, from, to);
        let (same, moved, _) = place(&mut app);
        assert_eq!(same, tuned);
        assert!(
            (moved - (center - span * 0.2)).abs() < near,
            "{moved} {center}"
        );
        drag(&mut app, to, from);
        let (_, back, _) = place(&mut app);
        assert!((back - center).abs() < near, "{back} {center}");

        // The receiver itself, and the band stays.
        let from = at(&mut app, tuned, down);
        let to = at(&mut app, tuned - span * 0.1, down);
        drag(&mut app, from, to);
        let (now, still, _) = place(&mut app);
        assert!((now - (tuned - span * 0.1)).abs() < near, "{now} {tuned}");
        assert_eq!(still, back);

        // A click still tunes.
        let there = at(&mut app, back + span * 0.2, down);
        app.cx.simulate_click(there, Modifiers::default());
        let (now, still, _) = place(&mut app);
        assert!((now - (back + span * 0.2)).abs() < near, "{now}");
        assert_eq!(still, back);
        app.look(|s| s.tune(tuned));
    }
}

#[gpui::test]
fn a_receiver_at_the_edge_takes_the_band_along(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "Receive"}));
    app.wait(0.3);
    let (tuned, center, span) = place(&mut app);
    let from = at(&mut app, tuned, 0.8);
    let edge = at(&mut app, center + span * 0.5, 0.8);
    hold(&mut app, from, edge);
    app.wait(3.0);
    let (far, moved, _) = place(&mut app);
    assert!(moved > center + span * 0.5, "{moved} {center}");
    assert!((far - moved) > span * 0.4 && (far - moved) < span * 0.5);
    app.cx
        .simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
    app.wait(0.5);
    assert_eq!(place(&mut app), (far, moved, span));

    // With the lock the same drag moves the band, and with the other one nothing moves.
    app.call("set", json!({"values": {"Frequency lock": true}}));
    let from = at(&mut app, far, 0.8);
    drag(&mut app, from, from - point(px(200.0), px(0.0)));
    let (locked, further, _) = place(&mut app);
    assert_eq!(locked, far);
    assert!(further > moved, "{further} {moved}");
    app.call("set", json!({"values": {"Center lock": true}}));
    drag(&mut app, from, from - point(px(200.0), px(0.0)));
    assert_eq!(place(&mut app), (far, further, span));
}
