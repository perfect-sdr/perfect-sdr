# Perfect SDR: remaining work

> **Written by Claude (Anthropic's AI assistant, model Claude Fable 5.2) on 2026-12-30**, at the request of the project's
> maintainer. It is a snapshot of version 0.99.0 and will go out of date. It was put together from the project's working
> notes, the list of tested features in `apps/desktop/assets/tried.toml`, and spot checks of the code. Where an item could
> not be checked against the code, it says so.

## What Perfect SDR is

Perfect SDR is a free program (MPL-2.0) for radio amateurs, written in Rust with the GPUI toolkit. One app receives with
software defined radios, controls transceivers, transmits, decodes digital modes and pictures, tracks satellites, keeps the
logbook with awards and QSL cards, and can run at home as a station that is reached from a phone or shown to the public in
a browser. Everything the app can do is also reachable for other programs through its MCP server.

- Code: <https://github.com/perfect-sdr/perfect-sdr>
- Website: <https://perfect-sdr.github.io> (its repository: <https://github.com/perfect-sdr/perfect-sdr.github.io>)
- Systems: Linux, macOS, Windows and Android as downloads; iPhone and iPad when built by oneself until the App Store
  release.
- Languages of the app: English, German, Turkish.

Nearly every planned feature is written and passes the automatic tests. Most of what is open is of another kind: the
feature has never been used with a real radio, a real account or a real device. So this list keeps four things apart:

1. [Left to build](#1-left-to-build)
2. [Built, but never tried for real](#2-built-but-never-tried-for-real)
3. [Waits for the maintainer](#3-waits-for-the-maintainer)
4. [Put off or left out on purpose](#4-put-off-or-left-out-on-purpose)

A last part names what [could not be confirmed](#5-could-not-be-confirmed) while writing this.

## 1. Left to build

### Simpler screens (running work)

The screens are being reworked by one rule: few words, large clear groups, one thing at a time, pictures and cards before
lists and tables, no side submenu, rarely used things in one menu at the upper right. The new menu, Logbook, Pictures
(SSTV and Weather), Digital with Propagation, Awards and guide, radio cards in Transceiver and "My stations" are on main.
Still open:

- **Live radio cards on a station's overview**: each radio of a station as a big card with its live spectrum, waterfall,
  frequency, state and a Listen button. Today's cards show no live picture.
- **Wizard for adding a transceiver**: its own page with the steps Radio (search, results as cards), Cable, Name. Today
  only the list of makers is hidden behind "All models".
- **Pictures of radios per model**: own drawings for the most common transceivers and a plain one for the rest (no photos
  of the makers, for reasons of rights).
- **The log window with 12 tabs**: still exists (`log_tools.rs`, `TABS`). It is to be taken apart into pages reached from
  the Logbook's menus, with Statistics as one readable page.
- **Phone layout**: the phone still has the older arrangement; the moves above were made for computer and tablet only.
- **Help texts and website texts** for the changed screens.
- The station cards were never seen with a real station, only built.

### Website

The website describes the app up to version 0.79.1. These finished features are missing there, each with texts and new
pictures (English, made-up signals, invented callsigns that begin with Q):

- Handheld radios: about 590 models programmed over the cable, the list of passes with channel and time, printing it, the
  guide through a pass on phone and tablet.
- The contact guide (what to say in each kind of contact and when it counts).
- One Digital screen instead of separate FT8 and Digital screens.
- (tr)uSDX with commands and sound over one USB cable.
- The rebuilt Awards screen.
- SSTV pictures decoded from sound files.
- Pictures of: the page of several public stations, a transceiver at a remote station, the public radios.
- The simpler screens named above, once they are finished.

### Android

The Android version is an early one. Missing (confirmed in the code for the first, from notes of 2026-12-27 for the
rest):

- RTL-SDR on the phone's USB port (no code for it yet).
- Sound while the app is in the background.
- File picker and sharing, microphone.
- Composed letters on the keyboard (needed for Turkish).
- The Back button leaving the app properly.
- The app ends instead of coming back when Android creates its activity anew (rare).
- The final package name, which is permanent once on Google Play.

### Station, public page, remote access

- A ready-made memory card image for the Raspberry Pi (the last piece of the home server plan).
- Public page: wideband radios such as the RX888 (needs a real one), a WordPress plugin, a chat, a gallery of received SSTV
  pictures.
- Over the line to a remote station, two-key transmit and the second spectrum of a transceiver do not work yet.
- NetBird only works through NetBird's own app, not built into Perfect SDR like Tailscale and Headscale.
- iPhone and iPad probably do not find stations in the home network by themselves (needs an entitlement from Apple);
  typing the address works.
- The public page does not run on 32-bit computers.

### Transceivers and handhelds

- "Radio files from the website" (new radio descriptions without a new release) needs the project's signing key and a list
  on the website.
- One finished handheld driver (Radtel RT-880G) is written and agrees with CHIRP's files, but waits for a full test run
  before it may go to main.

### Awards and callbook: known gaps

- The country file itself cannot be edited in the app (own special callsigns win over it).
- The parts of WAE have no lines of their own in the table of countries.
- Member lists of clubs have no reset and no address of one's own.
- On the Logbook screen the callsign card opens over the list, not beside it.
- No QRP ARCI award. The FISTS member list ends on 2026-12-31. The Club Log list only loads by button with one's own token.
- No time zones: the time at a station is worked out from the sun.

### Signed downloads for macOS and Windows (added 2026-12-30)

The downloads on GitHub are not signed in the way the systems expect, so macOS and Windows warn before the first start.

- **macOS**: done on 2027-01-01, see [signing](signing.md). Tried on a Mac with the download of v0.110.0: signed, notarized
  and opened. Not tried yet: a release made by the workflow, the microphone, and SoapySDR or SDRplay under the hardened runtime.
- **Windows**: the download is unsigned today. The [SignPath Foundation](https://signpath.org/terms.html) signs open source
  projects for free. It needs an application, an OSI licence, automated builds, approval of every release by hand, and a
  section "Code signing policy" on the website; the publisher shown is then SignPath Foundation. Microsoft's paid Artifact
  Signing is open to individuals only in the USA and Canada
  ([code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options)).
- **Microsoft Store** (added 2027-01-01): Microsoft signs what is installed from its Store, for free. Each release builds
  the package for it and tries it on the runner, see [the Store guide](../packaging/windows/README.md). The developer
  account is open and the name is reserved. Open: the first submission, which a person at Microsoft
  has to approve because the package keeps the logbook in the real `%APPDATA%`. Not tried on a computer with Windows at
  home: a radio on USB from the package.

### Safety and updates

- Signed updates are written but switched off, because the project has no signing key yet; until then only checksums are
  checked.
- The MCP connection from other computers is protected by a password and a list of addresses, but not encrypted.

### Tests and known faults without a cause

- On a Raspberry Pi 4 the Vulkan driver loses texts and the waterfall; the app uses OpenGL there. Why Vulkan fails is
  unknown.
- One test of the WebSocket radio once hung on Windows for an hour; the cause was never found.
- One page load of the public page once took over 30 seconds; never explained.
- No automatic test reaches real speakers and microphones, a real RTL-SDR on USB, real phones and tablets, or
  transmitting on the air.
- `tried.toml` needs a pass: at least the entry "Raspberry Pi" is older than the trials named in part 5.

## 2. Built, but never tried for real

"Tried" here means used with a real radio, account, printer or device by a person who saw that the result was right.
Made-up radios and automatic tests do not count; everything below passes those. The source is
`apps/desktop/assets/tried.toml`: 14 of its 82 entries are proven, 68 are not. The app marks the unproven ones as
"Experimental".

**Proven:** RTL-SDR over the network, public SpyServer radios, KiwiSDR on the internet, FM/SSB/Morse reception, recording
and rewind, scanning and measuring, live propagation data, orbits and passes, logbook with import and export (also files
written by Ham Radio Deluxe 6.10), QSL cards as pictures, sync through a folder, Linux/Mac/iPhone/iPad, updates inside the
app, control through MCP.

**Not proven yet:**

| Area | What waits for a real trial |
| --- | --- |
| Radios for receiving | RTL-SDR directly on USB; Airspy, HackRF, SDRplay, SoapySDR; Hermes Lite 2, TCI, Pluto; the sound card of a transceiver; (tr)uSDX sound over USB; shortwave with an RTL-SDR (no antenna yet); AM and the noise blanker judged by ear |
| Listening | Recordings with facts, loops and folders; the forecast and beacons heard by the app; public radios chosen by purpose |
| Satellites | A satellite actually heard with Doppler tracking; recording of a pass; satellite mode with two radios, converters and tones; alarms and announcements; Google Earth and other programs; QO-100 (no dish yet); pictures of weather satellites (no real pass); antenna rotators; other programs turning the antenna |
| Digital modes and pictures | Morse, FT8/FT4, RTTY, PSK, packet, APRS: all read recordings, none was tried live or on the air; SSTV over the air; several signals at once on a real band; pictures in MFSK; RSID and Video ID; macros taken over from Ham Radio Deluxe (no real file loaded); picture templates |
| Transmitting | Any transmission with a real transmitter; Morse keys, WinKeyer, keying over a serial line |
| Transceivers | Control of any real transceiver; band layouts and memories; own keys and push to talk; tuning knobs and MIDI controllers; macros; tools (tuning, sweep, voice messages, D-STAR); tuners, amplifiers, antenna switches; other programs using the transceiver; several transceivers at once |
| Handhelds | Programming any real handheld (about 590 models, compared with CHIRP's files only); the guide through a pass |
| Station | Remote station and home server with a real radio by a person outside the home; a real Tailscale account; a real mobile network; a monitor plugged into the Raspberry Pi |
| Public page | Listeners from the internet; FT8, Morse, statistics, going back in time, events, messages, bands chosen by visitors, several stations, map, widgets on a real website; moving in from a real WebSDR or OpenWebRX; DuckDNS, Cloudflare, Let's Encrypt |
| Logbook | Several logbooks and the sound of contacts; sync through Google Drive, iCloud and Nextcloud; online logs (LoTW, eQSL, QRZ, Club Log and others) with real accounts; awards and callbooks with a large real log and real accounts; DX cluster and band map with a real cluster; alarms by voice, light and e-mail; contests and contacts from WSJT-X and N1MM; printing cards and labels on paper |
| Programs | Calendar with nets and contests; the contact guide beside real contacts; the program lock |
| Devices | Windows with a real radio; Android on a real phone; screen readers with the readers themselves |

The main goal for satellites, talking through QO-100 in full duplex, is written but depends on a transmit-capable radio and
a dish that are not there yet.

## 3. Waits for the maintainer

- **Apple**: paid developer account, agreements, app record, privacy answers, EU trader status, API key. After that the
  first signed build and upload to TestFlight, which were never tried (the pipeline only ran unsigned). Open choices: free
  without ads, leaving out France at first (encryption declaration), whether the present bundle ID can be kept.
- **Google Play**: a new personal account needs 12 testers for 14 days before publishing. The APK on GitHub comes first; a
  first try on a real Android phone is open.
- **Signing key for updates**: to be made by the maintainer, then switched on one release later.
- **Trials with real things**: everything in part 2. Above all a transceiver, a transmit-capable SDR, a dish for QO-100,
  an outdoor satellite pass, real accounts for callbooks and online logs, a monitor at the Raspberry Pi.
- **Opinions asked and not answered yet**: whether the rebuilt Awards screen and the guide for adding a station are liked
  as built; whether there should be a public list of all stations (it needs somebody who looks after it); registering the
  app at Google for sync through Google Drive.
- **Handheld drivers**: the word to go on (see part 4).

## 4. Put off or left out on purpose

Put off by the maintainer:

- **More handheld drivers**: paused. Not done: Kenwood TK-7160/8160, TK-x180, TK-690/790/890, Yaesu FTM-350, Kenwood
  TM-D750, Icom IC-91/92AD, BTECH UV-PRO (Bluetooth), Baofeng's digital radios.
- **Winlink e-mail**: researched, not built, on hold.
- **Guide for switching from other programs**: left for version 2. Until then the import of Ham Radio Deluxe backups,
  macros and favourites is in the app but not announced.
- **QSL cards**: only saved as picture and PDF for now; no link to print shops or QSL services.
- **Google Play**: after the APK on GitHub. **Android as a whole**: planned for about the end of January 2027.
- **A second satellite test at home**: not repeated; the next one is outdoors with a proper antenna.

Left out for good, by decision:

- Flathub, other Linux stores and an own Flatpak source.
- Docked side panels (every top item changes the whole screen instead).
- Own or paid CI machines; Windows and macOS tests run only for a release.
- Anything that is not legal: no replay of GPS signals, no copying of access signals.
- GPL libraries in the iOS build.
- Handhelds whose channels are set by law or that are risky to write: GMRS and MURS radios, one repeater, one model that
  erases everything at a write, trunked Kenwood radios. HF transceivers do not fit the handheld programmer (a channel there
  has no mode).
- Transceivers that no document of the maker confirms: Alinco DX-SR8T and DX-SR9T, the Omni-VII over Ethernet, reading the
  scope of old Icoms (the sweep with the S meter does that job on any radio).
- Transmitting can never be switched on remotely or through MCP at a station; only by hand at the station itself.

## 5. Could not be confirmed

- The Android list in part 1, except the USB radio, is from notes of 2026-12-27 and was not checked against today's code.
- The notes say the home server and the public page were tried on a real Raspberry Pi 4 with a real RTL-SDR in the home
  network (2026-12-28), while `tried.toml` still says "Raspberry Pi: not started on a real one yet" and keeps the station
  entries unproven. One of the two is out of date; the list should be corrected by the maintainer.
- The gaps of awards and callbook are from notes of 2026-12-29, the leftovers of the public page from 2026-12-28; neither
  was checked line by line.
- The work lists of the comparison with Ham Radio Deluxe (eight areas, several hundred lines each) were reported as done
  by the work on each area. They were not gone through again for this document.
