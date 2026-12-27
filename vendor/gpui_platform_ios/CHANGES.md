# Changes to gpui_platform_ios 0.3.0

A copy of [gpui_platform_ios](https://crates.io/crates/gpui_platform_ios) 0.3.0, Apache License 2.0 (`LICENSE-APACHE`).
Changed for Perfect SDR, because GPUI does not tell VoiceOver on an iPhone and an iPad what is in the window:

- `src/ios/reader.rs` is new: it passes GPUI's description on to `accesskit_ios`.
- `src/ios/outline.rs` is new: it turns the description into groups and controls, as UIKit wants it.
- `src/ios/window.rs`: `a11y_init` and `a11y_tree_update`, and the field `reader`.
- `Cargo.toml`: `accesskit_ios`, in the version that goes with the AccessKit of GPUI.
- The example and the test are left out.

With a new version of GPUI: copy the new crate here and add these parts again, or drop this folder and the
`[patch.crates-io]` entry if GPUI can do it by then.
