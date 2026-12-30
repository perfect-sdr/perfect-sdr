# Perfect SDR working guide

These instructions apply throughout this repository. Use them across local
Linux and macOS checkouts and Cloud tasks. Do not assume another session has
access to previous chats, local files, installed builds or connected hardware.

## Starting and handing off work

- Reply to the maintainer in Turkish unless asked otherwise. Keep code,
  comments, repository documentation and commit messages in English.
- Read [CONTRIBUTING.md](CONTRIBUTING.md) and the relevant part of
  [README.md](README.md). Check `git status -sb`, the current branch and
  `git log -1 --oneline`. Fetch `origin/main` when available and compare it
  with the checkout before deciding what still needs work.
- Preserve local edits and unrelated files. On a clean, behind-only main,
  use `git merge --ff-only origin/main`. Keep an assigned task branch or
  worktree intact. Separate concurrent work by branch, especially when
  Cloud and a local machine are working on the same screen.
- [Remaining work](docs/remaining-work.md) is a dated snapshot. Verify each
  item against current code, [changes](CHANGELOG.md) and
  [hardware validation records](apps/desktop/assets/tried.toml).
- At handoff, record the change, rationale, tested environments, remaining
  limitations and next useful check in the commit body or PR description.
  Give the maintainer the branch, commit and push status. Update this guide
  when a durable decision changes. Keep private chat text and machine-specific
  information out of the repository.

## Platforms and verification

Perfect SDR uses Rust and GPUI. Shared radio and signal processing code lives
in `crates/`. Much of the UI for all devices lives in `apps/desktop/src/`.
In particular, `tablet/` also renders desktop screens.

- Linux is the current reference for interactive UI work. Use the existing
  desktop and touch layout helpers such as `desk()`, `sized()` and `fits_ipad()`.
  Check callers of shared controls before editing. Keep macOS and Windows
  desktop support and preserve Android phone, Android tablet, iPhone and iPad
  layouts. Avoid Linux-specific branches for ordinary visual changes.
- In Cloud, use source review, builds and relevant automated tests. If the
  environment lacks a display, GPU, OS SDK or device, identify the exact
  verification still needed. On macOS, check native window sizing, display
  scaling and Command shortcuts. On touch devices check orientation, touch
  targets, safe areas and the on-screen keyboard.
- For a visual review, build the checkout and compare the binary version
  with the commit being reviewed. Installed packages and README screenshots
  can be older. On Linux, run an isolated sample session from the repo root.

```sh
cargo build --release --locked -p perfect-sdr
./target/release/perfect-sdr --version
XDG_CONFIG_HOME="$(mktemp -d)" ./target/release/perfect-sdr --samples --mute
```

  The configuration override above is Linux-specific. On macOS use a separate
  test profile. Leave the user's running application, installed package and
  station settings intact unless the task calls for changing them.
- Use sample signals and mock devices for routine testing. Never transmit
  on air, key a real radio, move an antenna or submit real contacts as part
  of a UI check. Keep simulated data labeled. Only mark a feature proven
  after the relevant real-world validation described in CONTRIBUTING.md.

## UI decisions

Work screen by screen. Preserve features, shortcuts, saved settings, keyboard
access and screen reader behavior during redesigns. Keep frequent actions
visible and group advanced controls by task. Make the next action clear when
location, radio, account or data is missing. Avoid repeated warnings for the
same condition. Retain experimental notices and on-air indicators.

- **Listen receiver.** Keep frequency, tuning step, band, signal and volume
  visible while settings scroll. Preserve individual digit tuning by click
  and wheel, typed frequency entry, copy and detached windows. Keep amateur
  bands and services accessible. Respect each theme's meter, peak marker,
  S reading, signal units and SNR.
- **Listen view.** Keep Panels, Spectrum and Waterfall distinct. Provide one
  receiver visibility control. Preserve multi-radio layouts and saved views.
- **Transmit and Log.** Distinguish a local test from real transmission with
  text and styling. Keep Stop reachable while settings scroll. Preserve CW,
  repeater offsets, microphone controls, quick logging and recent contacts.
  Appearance changes must leave radio behavior and transmit safeguards intact.
- **Themes and language.** Use theme colors and existing sizing helpers.
  Check dark and light themes, long translated labels and alternate meters.
  Add new English UI strings to both German and Turkish files under
  `apps/desktop/assets/words/`. Follow the translation and accessibility
  conventions in CONTRIBUTING.md, including names for icon-only buttons.

## Checks and delivery

- For Listen changes, exercise a multi-receiver sample at 1280 × 760 and
  1440 × 900 when a display is available. Check panel toggles, scrolling,
  tuning, CW, repeater controls and quick log parsing. Verify that changing a
  view leaves the receiver tuned. Use a focused automated check such as
  `cargo test --locked -p perfect-sdr --lib -- tablet::tests:: test::bands:: quick_log::`.
- Run checks appropriate to the change. See CONTRIBUTING.md for full CI,
  dependency licensing, tests and release checks. Report which checks ran,
  failed or were unavailable. Distinguish simulation from tests on hardware.
- Review the diff, run `git diff --check` and stage only relevant files.
  Use Conventional Commits and respect signing and branch protections.
  Push directly to main when the maintainer explicitly requests it and
  permissions allow. Otherwise follow the requested branch or PR workflow.
  If main advances, inspect and integrate the new work, then repeat affected
  checks. Never force-push main. Verify the remote commit after pushing.
