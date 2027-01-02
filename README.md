# Perfect SDR

[![CI](https://github.com/perfect-sdr/perfect-sdr/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/perfect-sdr/perfect-sdr/actions/workflows/ci.yml)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue)](LICENSE)

A software-defined radio application for ham radio operators, written in Rust with [GPUI](https://gpui.rs).

It receives with RTL-SDR, Airspy, HackRF and SDRplay on USB, or with radios on the network, up to four at once, with a live spectrum and waterfall for each, and
plays FM, AM, SSB and Morse code (CW). It records the sound and the raw signal, and can go back a minute to play a signal you
missed. It shows where satellites are and when they pass, and follows their Doppler shift. It decodes SSTV pictures, the pictures of weather satellites, FT8 and
FT4, writes down Morse code, scans whole bands, shows the shortwave conditions, and keeps a logbook with QSL cards, memories and your settings.

It runs on Linux, macOS, Windows, Android, the iPad and the iPhone. With an ADALM-Pluto or a HackRF
it [sends on the air](#send-on-the-air), also through QO-100. Without one the Transmit part of the Listen screen records the signal you would send, so
that you can hear how you sound.

| <img src="docs/icons/computer.svg" alt="" width="40"> | <img src="docs/icons/android.svg" alt="" width="40"> | <img src="docs/icons/iphone-ipad.svg" alt="" width="40"> |
|:---:|:---:|:---:|
| **Windows, Mac, Linux** | **Android** | **iPhone and iPad** |
| [Download](#download) | [Test version on Google Play](#help-to-test-the-version-for-google-play) or [apk](#android-1) | [App Store](https://apps.apple.com/app/id6854371798) or [newest in TestFlight](https://testflight.apple.com/join/953jDsEZ) |

## Screens

The signals, callsigns and contacts in these pictures are made up; `--samples` shows the same signals without a radio.

### Desktop

One screen for each job in the menu at the left, and up to four radios at once, each with its own spectrum and waterfall. Every
part can also have a window of its own.

![Listen on the desktop: the receiver, the waterfalls of two radios, and the transmitter with the log below it](docs/screens/desktop-receive.png)

| Satellites | Logbook | SSTV |
|---|---|---|
| ![Satellites beside the map with the ISS, where to look and what to listen to](docs/screens/desktop-satellites.png) | ![Table of contacts, and below it what is known about one of them, with a map](docs/screens/desktop-logbook.png) | ![A picture that is being received beside the waterfall](docs/screens/desktop-sstv.png) |

### iPad

The menu with all screens is at the left. In landscape the receiver, the waterfall, transmit and the log are beside each
other, as on a computer. Upright the receiver is below the waterfall. Its values are also the buttons.

![Listen on the iPad with two radios](docs/screens/ipad-listen.png)

| Satellites | Logbook | Propagation | Upright |
|---|---|---|---|
| <img src="docs/screens/ipad-satellites.png" alt="Passes of satellites beside the map with the ISS" width="230"> | <img src="docs/screens/ipad-logbook.png" alt="List of contacts with a QSL card and a map" width="230"> | <img src="docs/screens/ipad-propagation.png" alt="Which shortwave bands are open, with a map" width="230"> | <img src="docs/screens/ipad-listen-upright.png" alt="Listen on an iPad held upright" width="130"> |

### iPhone

A bar at the bottom that you fill yourself, and every module on a page of its own behind **All**.

| Listen | All modules | Satellites | Logbook |
|---|---|---|---|
| <img src="docs/screens/iphone-listen.png" alt="Listen on the iPhone" width="200"> | <img src="docs/screens/iphone-modules.png" alt="All modules" width="200"> | <img src="docs/screens/iphone-satellites.png" alt="Map with a satellite" width="200"> | <img src="docs/screens/iphone-logbook.png" alt="List of contacts" width="200"> |

### Android

On a phone the app looks as on the iPhone, on a tablet as on the iPad.

![Listen on an Android tablet](docs/screens/android-tablet.png)

| Listen | All modules | Satellites | Logbook |
|---|---|---|---|
| <img src="docs/screens/android-listen.png" alt="Listen on an Android phone" width="200"> | <img src="docs/screens/android-modules.png" alt="All modules on an Android phone" width="200"> | <img src="docs/screens/android-satellites.png" alt="Next passes of satellites on an Android phone" width="200"> | <img src="docs/screens/android-logbook.png" alt="List of contacts on an Android phone" width="200"> |

## Download

Every [release](https://github.com/perfect-sdr/perfect-sdr/releases) has these downloads. Which one is for you:

| System | File ending |
|---|---|
| Windows (x86-64) | `windows-x86_64.zip` |
| Mac with an Apple chip (M1 or newer), macOS 14.2 or newer | `macos-aarch64.zip` |
| Debian, Ubuntu, Linux Mint, Raspberry Pi OS | `.deb` |
| Fedora | `.rpm` |
| Any Linux with Flatpak | `.flatpak` |
| Android 8 or newer, an early version | `android.apk` |
| Any other Linux, without installing | `.AppImage` |
| Linux, only the files | `.tar.gz` |

The Linux files exist for `x86_64` (usual PCs) and `aarch64` (64-bit ARM, such as a Raspberry Pi with a 64-bit system).
They need Ubuntu 22.04, Debian 12, Raspberry Pi OS 12 or anything newer, and a graphics driver with Vulkan.

### Linux

- `.deb`: `sudo apt install ./perfect-sdr-*.deb`. `.rpm`: `sudo dnf install ./perfect-sdr-*.rpm`.
- `.flatpak`: `flatpak install ./perfect-sdr-*.flatpak`. The first time it also loads a runtime from Flathub.
- `.AppImage`: allow it to run with `chmod +x perfect-sdr-*.AppImage`, then start it.
- `.tar.gz`: unpack it and start `bin/perfect-sdr`. To have it in the menu, copy it into your home folder with
  `cp -r bin share ~/.local/`.

For a stick on USB, install the package `rtl-sdr` of your distribution too: its udev rules give access to the stick. For an Airspy or a HackRF the packages are `airspy`, `airspyhf` and `hackrf`.
The `.deb` and `.rpm` usually bring it along.

### Mac

Newer versions are signed and notarized by Apple: unpack the download, move Perfect SDR into the Applications folder and open
it. An older version is not signed with an Apple developer account, so macOS blocks it the first time:

1. Unpack the download and move Perfect SDR into the Applications folder.
2. Open it. macOS says that it cannot check the app. Click Done, not Move to Trash.
3. Within an hour, open System Settings > Privacy & Security, scroll down to Security and click Open Anyway.
4. Confirm with your password. From then on it opens like any other app.

The steps are [from Apple](https://support.apple.com/guide/mac-help/mh40616/mac). They are needed once: updates from inside the
app do not ask again, only a new version loaded with the browser does.
For a radio in your network, macOS also asks whether the app may find devices on the local network: allow it.

### Windows

Unpack it and start `perfect-sdr.exe`. Windows warns about it, because it is not signed.
A stick on USB needs the WinUSB driver, for example from [Zadig](https://zadig.akeo.ie).

### iPad and iPhone

Get it from the [App Store](https://apps.apple.com/app/id6854371798). It is free and needs iPadOS or iOS 17 or newer.

The App Store has an older version than the other systems, because Apple checks each one first. The newest comes through
Apple's TestFlight: install [TestFlight](https://apps.apple.com/app/testflight/id899247664) from the App Store, then open
[the invitation](https://testflight.apple.com/join/953jDsEZ) on the iPad or iPhone. If it says that the test takes no testers,
Apple is still checking it: try again a day later. What goes wrong or is missing belongs in the
[issues](https://github.com/perfect-sdr/perfect-sdr/issues), or in TestFlight's own feedback.

Or build it yourself: with a Mac, Xcode and [Rust](https://rustup.rs) you can build the app and install it on
your own iPad or iPhone with iPadOS or iOS 17 or newer. The first lines of [apps/ios/build.sh](apps/ios/build.sh) say how. With a free Apple
account the app runs for 7 days, then it has to be installed again.

Swipe over the waterfall to move along the band, zoom with two fingers, tap a signal to listen to it, and rest the finger for
the menu. Recordings and pictures are in the Files app, under On My iPad or On My iPhone, Perfect SDR. The radio has to be in the network: on
USB is not possible, and neither are parts in windows of their own.

An iPad has a menu with all screens at the left, and works in landscape and upright. While you listen, the values of the
receiver are also the buttons: tap one, such as Mode or Squelch, and its settings open next to it. In landscape transmit and
the log are beside the waterfall, and the buttons above it open and close each part. Beside each other with another app the
iPad shows the layout of the phone.

A phone has a bar at the bottom. **All** at its left shows every module, each on a page of its own, and **Edit bar** there
chooses the four modules beside it: at first Listen, FT8, Logbook and Satellites. While you listen, tap the name of the radio
for radios and receivers, the star for saved frequencies, the frequency to type another one, and **Controls** for mode, filter,
squelch, gain, volume and the step. Settings of a module are behind **Set up** on its page.

### Android

The `.apk` is an early version for phones and tablets with Android 8 or newer and a 64-bit ARM chip. Open the download on the
device and allow once that your browser may install apps. It has the layouts of the iPhone and the iPad. The radio has to be in
the network. Install a newer `.apk` over the old one, your settings stay.

#### Help to test the version for Google Play

Google lets a new app into the Play Store only after 12 people have tested it for 14 days. With an Android phone or tablet
you can be one of them:

1. Join the group [perfectsdr](https://groups.google.com/g/perfectsdr) with the Google account of your device. Only its members
   can get the test version.
2. Open the [test page](https://play.google.com/apps/testing/io.github.perfect_sdr), choose **Become a tester**, and install the
   app from Google Play. If the page says that the app is not available, Google is still checking the test: try again a day later.
3. Keep it installed for 14 days or longer.

Remove the `.apk` from GitHub first, because Google Play cannot install over it. What goes wrong or is missing belongs in the
[issues](https://github.com/perfect-sdr/perfect-sdr/issues).

### Updates

The app asks GitHub shortly after the start and every six hours whether there is a newer version, and then shows a button at the
top. One click loads it, a second one restarts the app. The new version takes the place of the old one, which is
removed; settings, contacts and memories stay. The file or folder keeps its name, even if that has the old number in it.
Settings, About shows how it goes, and has the switch Look for new versions. The question says nothing about you.
Each system gets a new version as soon as its download is ready, so another computer may have it some minutes earlier.

| Installed from | Update |
|---|---|
| `macos-aarch64.zip`, `windows-x86_64.zip`, `.AppImage`, `.tar.gz` | In the app |
| `.deb`, `.rpm`, `.flatpak` | The app says that there is a new version and opens the page to load it |
| The source | `git pull` and build again |

Before the old version is replaced, the download is compared with the checksum GitHub gives for it, and the new version is
started once to see that it runs on this computer. The downloads have no signature of their own: whoever controls the
GitHub project controls the updates.

## Run

Needs a current stable Rust, a C compiler and the development files of ALSA, fontconfig, Wayland, X11 and xkbcommon. On Ubuntu 24.04:

```bash
sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
```

From the source:

```bash
cargo run --release -p perfect-sdr -- usb
cargo run --release -p perfect-sdr -- radio.local:1234
cargo run --release -p perfect-sdr -- sdr://radio.local:5555
cargo run --release -p perfect-sdr -- pluto://192.168.2.1
cargo run --release -p perfect-sdr -- kiwi://radio.local:8073
```

`usb` is the first radio that is plugged in. No other program may use it at the same time, also no `rtl_tcp`
on this computer. On Linux the udev rules of the rtl-sdr package give access to it. Tuners: R820T, R820T2, R860
(RTL-SDR v3) and FC0012 (cheap DVB-T sticks).

Other radios on USB, on Linux, Windows and macOS:

| Radio | Address | Range | What to know |
| --- | --- | --- | --- |
| Airspy R2, Airspy Mini | `usb:airspy` | 24 to 1800 MHz | |
| Airspy HF+, Discovery | `usb:airspyhf` | 9 kHz to 31 MHz, 60 to 260 MHz | |
| HackRF One | `usb:hackrf` | 1 to 6000 MHz | Its amplifier is only used by the highest steps of RF gain, never by Auto |
| SDRplay RSP | `usb:sdrplay` | 1 kHz to 2 GHz | Needs the [API of SDRplay](https://www.sdrplay.com/api/), version 3.08 or later. The first antenna input is used |
| Others | `usb:soapy` | | Needs [SoapySDR](https://github.com/pothosware/SoapySDR) 0.8 and the module of the radio |

They appear under Add radio by themselves. With more than one of a kind, the serial number follows after a `/`. Up to 2.4 MHz are
shown at once. On Windows an Airspy or HackRF needs the WinUSB driver.

For a stick on another computer, the other end is `rtl_tcp` from the rtl-sdr package: `rtl_tcp -a 0.0.0.0`. It has no login, so use it only in a trusted network.

`sdr://host:port` is a radio behind a SpyServer, which many people share on the internet; without a port it is 5555. Some owners fix the
band or the time one may listen, and some radios do not answer. WebSDR and OpenWebRX are web pages for a
browser and cannot be added.

`pluto://address` is an ADALM-Pluto or Pluto+ on the network, which also a Pluto on USB is: it gives the computer a network of its own, in which it has the
address 192.168.2.1. It receives and sends at the same time. With `?rx=2&tx=2` after the address, a radio with two sockets for each
direction uses the second ones.

More radios on the network, also for phones and tablets:

- `kiwi://host:port` is a KiwiSDR for shortwave, 12 kHz at a time; without a port it is 8073. Its owner decides how many programs
  are let in and for how long. If the address of its web page is `http://kiwi.example:8073`, enter `kiwi://kiwi.example:8073`.
- `hl2://host` is a Hermes Lite 2, or another radio with the first protocol of openHPSDR, 384 kHz at a time. It is only received,
  the transmitter stays off.
- `tci://host:port` is a transceiver behind a program with TCI, such as ExpertSDR3 for the SunSDR, 384 kHz at a time; without a
  port it is 50001. Turn TCI on in that program.

Public radios, beside Add radio, lists the [SpyServer](https://airspy.com/directory/) and KiwiSDR receivers that people share, with
their place, antenna, range, reception and free places. Choose at the top what you want to hear, and only the radios that suit it
are left, the best ones first. Connect then opens the right screen on the right frequency:

| | |
|---|---|
| QO-100 | the dish of somebody else, on the Morse beacon of the satellite and with the right LNB |
| DX spots | shortwave radios to hear the stations of the spots with; the spots themselves come over the internet |
| FT8 | 14.074 MHz while it is day at the radio, 7.074 MHz at night |
| SSTV | 14.230 MHz, radios with daylight first |
| Weather | 137.9 MHz, the radio with the next good pass of a Meteor satellite first |
| Digital | RTTY of the German weather service, day and night, or Morse code where that is out of reach |

The **sound card of a transceiver** is a radio too, see [Transceiver](#transceiver). If that is your only radio, nothing else is needed.

`station://host:port` is a remote station, see [below](#remote-station).

A click on the selected receiver at the top opens the list of radios, and Add radio there shows the sticks that are plugged in and takes addresses. Without an address on the command line the app
connects to the radios that were connected when it was closed, with the same receivers and settings. `--samples` adds radios
that make up their signals, to look around without a radio. `--mute` starts without sound.

### First start

The app begins with a short setup, and every page of it can be skipped. The first page has the language of the app, and then come:

1. **Your station**: callsign, name and grid locator. The app finds the locator from your address or a click on the map.
2. **Modules**: what the menu shows. Choose ready groups such as Make contacts, Satellites or Just listen, or switch single modules.
3. **Radio**: a stick that is plugged in, a radio in the network, a public radio, a transceiver, or sample signals to try the app.

All of it is in Settings too: Callsign and place, Modules, and Radios. A module that is left out loses nothing, and the search with
Ctrl+K still opens it. Settings, Modules also starts the setup again.

### Shortwave

An RTL-SDR v3 receives from 500 kHz on, on USB and through `rtl_tcp`. Below 24 MHz the app switches the stick to direct sampling
(Q branch) by itself, and back above. Things to know:

- It needs a stick made for this, such as the RTL-SDR v3, and an antenna for shortwave. Other sticks with the same tuner cannot be
  told apart: they can be tuned there too, but receive nothing.
- The tuner is bypassed, so RF gain has only two states: Auto lets the chip lift weak signals, anything else does not.
- The stick mirrors its range at 14.4 MHz. A strong station on 9.6 MHz can also appear on 19.2 MHz (28.8 minus 9.6), and the
  other way around. A filter in front of the stick helps.

### Scan

The Scan screen goes through more frequencies than a radio receives at once: a whole band, such as 430 to 440 MHz, or your
memories. It looks at all channels of 2 MHz at the same time and then moves on, so the 2 m band takes less than half a second a
round and 70 cm about two seconds.

- **Whole band** puts the parts together into one spectrum and one waterfall, in which each line is a round. Click in it to listen
  there, turn the mouse wheel to zoom and drag to move.
- A new band is first gone through once without a stop. After that, **when something is heard** the scan can only list
  it, listen until it ends or for a few seconds, or stay there. Go on leaves a signal, and Skip never stops there again.
- If you stop the scan on a signal, the receiver stays there. Otherwise it goes back to where it was, also after closing the app.
- **Found signals** says when and how often each was heard. Press a line to listen to it, or save it as a memory.

There is no sound while it searches, short signals between two rounds are missed, and a line exactly in the middle of a part is
left out, because radios make one there themselves. On a slow network choose the Scan speed Thorough, or signals can appear
in the wrong place. The step counts from the first frequency. Listening to some services is not allowed in every country.

### Satellites

Enter your grid locator, such as JO40 or JO40ab, in Settings, Callsign and place. The Satellites screen then shows the passes of the ISS,
SO-50, RS-44, AO-7, FO-29, Meteor-M2 3 and Meteor-M2 4 over your station, and where QO-100 stands in your sky. While a satellite is followed,
a receiver on one of its frequencies moves along with the Doppler shift. **All satellites**
lists every one that sends something, about 1,300, to search by name or number and to narrow down to those one can send to, SSTV,
weather or fixed ones. The star makes one a favorite, and the favorites are in front. **Orbit data** switches whole groups, such as
the CubeSats AO-73, AO-91, JO-97 and SONATE-2.

**Listen** at a signal opens a page made for it: pictures for SSTV, the frequency to send on, a microphone test and the log for
repeaters and transponders, recording for the rest. The button at the upper left leads back, and the
radio to what it received before, unless it is recording. This is on computers. The list of all satellites is on phones and
tablets too: under the passes, **All satellites** or **Add satellite**.

The buttons above the map choose what you see. On a phone they are lines below the passes.

| View | What it shows |
|---|---|
| Map | All favorites with their tracks and footprints, sun, moon and night. Below it the course of the pass: elevation, azimuth, height or distance |
| In the sky now | Azimuth, elevation, distance, height, range rate and Doppler shift of every satellite, sorted by any column |
| Next passes | Up to 1,000 passes of one satellite, with a bell for an alarm and a circle for a recording |
| Schedule | The passes of all favorites beside each other, for 1 to 96 hours |
| With others | When a satellite is in view of you and of your friends at the same time |
| Satellite data | Frequencies, tones, groups, web pages and orbital elements. Everything can be changed, and a satellite can be added by hand |
| Radio | Which radio gets which frequency, converters and transverters, and fine corrections |

- **Now** moves the sky to any time, and lets it run faster.
- Tables can be copied, printed and saved as text or CSV, and passes go into your calendar.
- **Alarms** rings before a satellite rises, for one satellite, a group or a single pass, and can say aloud where the satellite is.
- **On the map** chooses the picture, the tracks and the names. On a computer it also opens Google Earth, which then follows the satellite.
- A radio that receives and sends at the same time is switched to its satellite mode. Two radios can share the work, one for each way.
- Settings, Satellites, **Send satellite data to programs** gives other programs the direction and both frequencies, over the network or,
  on Windows, by DDE.

Tick a pass in the list and it is recorded by itself, from rise to set; **Record every pass** under Recording does that for all of them.
The receiver of the Satellites screen is tuned to the satellite and goes back afterwards. **Record as** chooses sound, spectrum or
both. The app and your desktop remind you before the satellite you follow rises, and before a pass that will be recorded.

The orbits come from [CelesTrak](https://celestrak.org), once a day while the app runs, or as chosen in Settings, Orbits of satellites. When
it does not answer, they come from [SatNOGS DB](https://db.satnogs.org) (CC BY-SA 4.0), as do the names and frequencies of all satellites. They are
kept in the settings folder, so everything also works without internet, for about two weeks well. Your location is not sent. Settings,
Orbits of satellites adds other lists, such as that of AMSAT, and files of your own, as TLE or CSV, and shows how old the elements of each satellite are.

### Send on the air

An ADALM-Pluto, Pluto+ or HackRF sends the voice and Morse code from the Transmit part of the Listen screen and from the satellites. It also sends FT8,
digital modes, APRS and SSTV pictures.
Everything is recorded only, as a test, until you switch on **Send on the air** there. The switch is off at every start, needs your callsign, and
no program can switch it on through MCP. You need an amateur radio license that is valid where you are.

- **Transmit power** goes from 40 dB below all the radio has to all of it. Start low.
- The app sends only within the ham bands, and ends when you tune out of them. Escape or Stop ends it at once.
- **Send on** in the Transmit part chooses the frequency, for example with the shift of a repeater. Through a satellite the app adds the Doppler
  shift and the other sideband by itself.
- Through **QO-100** it sends only while the beacon is locked and where the band plan allows the mode. It lowers the power while you are stronger than the beacon,
  and ends with less power when LEILA's siren sounds. **Send correction** in Settings, Transmit moves your signal if it does not come
  down exactly where you listen.
- A HackRF hears nothing while it sends. Through QO-100 it needs a second radio to receive.
- Both are weak transmitters without filters. Use a filter for the band, also in front of an amplifier.

### QO-100

QO-100 sends on 10489.5 to 10490 MHz, which a converter (LNB) at the dish brings down to the reach of the radio. Enter its
frequency in Settings, Satellites, usually 9750 MHz. Then choose QO-100 on the Satellites screen. As this satellite stands still,
the map and the passes make room for its transponder, with the frequencies it really sends on. **Go to** tunes to a part of the band
plan with the mode that belongs there; a click or typing a frequency such as 10489.7 works too.

- **Beacon lock** finds the beacon in the middle of the transponder, measures how far converter and radio have drifted, and
  moves the receiver along. It needs about two seconds and finds the beacon up to 800 kHz beside its place.
- **Signal here** compares the station you hear with the beacon. Nobody may be stronger than that, which is also what the dashed
  line in the spectrum shows.
- **Dish** tells where to point it from your grid locator, and how far to turn the LNB. **Aim by sound** plays a tone that rises as
  the beacon gets stronger, so you can turn the dish without looking at the screen.
- **Send** shows the send frequency and whether the
  [band plan](https://amsat-dl.org/en/p4-a-nb-transponder-bandplan-and-operating-guidelines) allows your mode there. Speak a test
  records your signal, as in the Transmit part of the Listen screen. With a Pluto or a HackRF it goes [on the air](#send-on-the-air).
- **LEILA** is a guard on the ground that puts a siren on stations that are too strong. The app recognizes the siren
  on the station you hear and says so.

To try it without a dish, let the computer make up the satellite and connect the app to `127.0.0.1:1234`:

```bash
cargo run --release -p perfect-sdr-engine --example qo100
```

To try sending, let it make up a Pluto as well, which hears itself through the satellite, and connect the app to `pluto://127.0.0.1`:

```bash
cargo run --release -p perfect-sdr-engine --example pluto
```

### Shortwave conditions

The Propagation screen helps to tell whether a silent shortwave radio is to blame, or the ionosphere. With your grid locator from
Settings, Callsign and place it shows how far each band reached around you in the last hour, the state of the closest amateur band for the
broadcast bands, the sun and the magnetic field, and which of the 18 beacons of the NCDXF and the IARU sends right now. The beacons
work without internet; those on 24.930 and 28.200 MHz can be heard with any RTL-SDR, the other three with one made for shortwave.

Reception reports of [WSPR](https://en.wikipedia.org/wiki/WSPR_(amateur_radio_software)) come from [wspr.live](https://wspr.live), space weather
from [NOAA](https://www.swpc.noaa.gov), every half hour, or only with Refresh, as chosen in Settings, Propagation. While the screen is closed only the few numbers of the
sun and the magnetic field are loaded.
Your location is not sent: everybody asks for the whole world, and the app picks out what is around you. Good, fair and poor
are our own estimate from how many parts of the world were reached. **wspr.live does not allow commercial use**, so
whoever sells an app made from this one needs another source.

The view **Sun** has the last 30 days (solar flux, sunspots, their area, new regions, A index and Kp), the X-rays with the last flare,
the solar wind, and the solar cycle since 1749 with its forecast. The map can show aurora and where shortwave is absorbed. Below
Listen and the logbook a line has the numbers of now and the next sunrise or sunset at your place. **Tell me when** in Settings, Propagation
gives a message when a band opens, a magnetic storm or a radio blackout begins, or aurora is possible at your place.

The **map** has day and night with the grey line between them, as wide as you want it, the place of the sun, grid squares, the way to
everybody who was heard, the highest frequency that comes back (MUF, foF2) and how far your own signal reaches on a band. It is flat, or
around your station, where every straight line is the way of the radio waves. An own picture of the earth can be its ground. Click a place for its
distance, direction, sunrise and sunset, and when the grey line lies over both ends; double-click it to turn the antenna there. **Map
time** moves all of it to another hour or day. The map of the contacts in the logbook has the same, and the Files window
of the logbook exports contacts for Google Earth and other maps (KML, GeoJSON).

**Forecast** tells for each band and hour how likely a contact is with a callsign, a DX spot or a locator, the short or the long way, with
your power, antenna and mode. It is an own estimate from the sun and the magnetic field. **Beacons** has the whole three minutes of the
18 beacons, follows one of them from band to band, and notes which of them the app has heard by itself.

The **Radio Screen** has the map, the frequencies of your radio and the clocks in large letters. It can come by itself when nobody has
used the app for a while (Settings, Appearance).

### Shortwave stations

Propagation, Broadcast shows which stations send on shortwave now, in which language, for whom and from where, with the distance
to the transmitter. Press a line to listen. Search and choose by band and language, or let the list follow the frequency of the
receiver. On a computer the list can stand beside the waterfall in a window of its own (View, Shortwave stations), and the
waterfall shows the names of the stations at their frequencies.

The schedules are those of [EiBi](http://www.eibispace.de), collected by Eike Bierwirth and free for everybody. The app loads the file of the
season when the list is opened for the first time and then once a week, and works without internet from then on.

### Handheld radios

The Handhelds screen is the list of all your handheld radios. Each one has a code for its sticker, such as #001, a name, its maker and
model with a drawing, chosen from more than 300, serial number, where it is, and a note. Beside it stands what is in it and when it was read. The list is on all your
devices if they are synced. Radios of any maker can be in it.

These are also programmed over their cable, without another program:

| Radio | Channels |
| --- | --- |
| Baofeng UV-5R, UV-5R Plus, UV-5RA, UV-5RE, UV-5X, UV-5RX3, 5RX, UV-5G Pro, GT-3, GT-5R, F-11, BF-F8HP, UV-6, UV-6R, UV-82, UV-82HP, UV-82X3, Baojie BJ-UV55 | 128 |
| Baofeng UV-9R, UV-9R Plus, UV-9R Pro, BF-A58, BF-A58S, UV-82III, UV-S9X3 | 128 |
| Retevis RT-5R, RT6, Radioddity UV-5G, MTC UV-5R-3, BTECH UV-5X3, GMRS-V1, MURS-V1 | up to 128 |
| BTECH GMRS-V2, MURS-V2 | 200 |
| Baofeng UV-17, UV-13 Pro, Radtel RT-620 | 999 |
| Radioddity GA-510 V2 | 128 |
| Baofeng UV-17 Pro, UV-17 Pro GPS, UV-17R, UV-17R Plus, UV-21 Pro, UV-21 Pro V2, UV-21 Pro GPS, UV-25, UV-28, UV-28 Plus, UV-32 | 1000 |
| Baofeng UV-5RM, UV-5RM Plus, UV-5RH, 5RM, K5 Plus, BF-F8HP Pro, GM-5RH, GM-21, MaxTalker MT-5RM, P15, Radioddity UV-5G Plus, GM-30 Plus, GM-30 Pro | 1000 |
| Baofeng BF-5RH Pro, UV-5RH Pro, UV-5RM Pro, UV-5RM Plus GPS | 640 |
| Baofeng UV-5R Mini, UV-5G Mini, BF-K6 | 999 |
| TIDRADIO TD-H3, TD-H8 of all generations, TD-H9, TD-UV68, Radtel RT-730 | 199 |
| Radtel RT-470, RT-470L, RT-470X, RT-495, RT-630, Hiroyasu HI-8811, Anysecu UV-A37, Abbree AR-730, Radioddity GS-10B | 256 |
| Radtel RT-490, MML JC-8629, Socotran FB-8629, Jianpai 8800 Plus, Boristone 8RS, Abbree AR-869, HamGeek HG-590 | 255 |
| Radtel RT-900, RT-910, RT-920, Bajeton BJ7800, Talkpod A36plus | 512 to 999 |
| Radioddity GA-510, GS-5B, TIDRADIO TD-H6, Retevis RA85, RA685, Abbree AR-F5, SenhaiX 8800, Cignus XTR-5, Anysecu AC-580 | 128 |
| TYT TH-UV88, TH-UV98, Retevis RT85, RA89, RA89R, P2, P62, Explorer QRZ-1 | 200 |
| Wouxun KG-UV8D, KG-UV8D Plus, KG-UV8E, KG-UV8H, KG-UV9D Plus, KG-UV9K, KG-UV9PX, KG-UV9GX, KG-UV9G Pro, KG-935G, KG-935G Plus, KG-935H, KG-WV50, for cars KG-XS20G, KG-XS20G Plus, KG-XS20H, KG-UV980P, KG-UV920P-A, KG-1000G, KG-1000G Plus | 999 |
| Wouxun KG-UV96G | 400 |
| Wouxun KG-UVD1P, KG-UV2D, KG-UV3D, KG-UV6D, KG-UV6X, KG-805G, KG-816, KG-818 | 128 to 199 |
| Yaesu FT-4XR, FT-4XE, FT-4VR, FT-65R, FT-65E, FT-25R | 200 |
| Yaesu FT-60R, FT-60E, VX-6R, VX-6E, VX-3R, VX-3E, and for cars FT-7800R, FT-7800E, FT-7900R, FT-7900E | 999 to 1000 |
| Yaesu VX-7R, VX-5R | 220 to 450 |
| For cars: Yaesu FT-8800R, FT-8800E, FT-8900R, FT-8900E | 799 to 1024 |
| For cars: Yaesu FT-8100R | 198 |
| For cars: Yaesu FT-8000R | 100 |
| For cars: Yaesu FT-7100M | 240 |
| Yaesu VX-150, VX-170, VX-177, and for cars FT-1802M | 200 |
| Yaesu VX-1R | 52 |
| Yaesu VX-2R, VX-2E | 1000 |
| Yaesu FT-50R | 100 |
| For cars: Yaesu FT-1500M | 130 |
| For cars: Yaesu FT-90R | 180 |
| For cars: Yaesu FT-2800M | 200 |
| For cars: Yaesu FT-2900R, FT-2900E, FT-1900R, FT-1900E | 200 |
| Yaesu VX-8R, VX-8E, VX-8DR, VX-8DE, VX-8GR, VX-8GE | 900 |
| Yaesu FT-70DR, FT-70DE, FT1DR, FT1DE, FT2DR, FT2DE, FT3DR, FT3DE, FT5DR, FT5DE | 900 |
| Icom IC-V80, IC-V80E, IC-V86, IC-V82, IC-U82, IC-T10, IC-T70A, IC-T70E | 200 to 300 |
| Icom IC-T7H, IC-T8A, IC-Q7A, IC-Q7E, IC-W32A, IC-W32E | 60 to 200 |
| Icom IC-2300H, IC-2200H | 200 |
| Icom IC-2100H, IC-208H, IC-E208, ID-800H | 100 to 500 |
| Icom IC-E90, IC-T90, IC-T90A, IC-P7, IC-E7 | 500 to 1000 |
| Icom IC-2730A, IC-2730E | 1000 |
| Icom IC-2720H | 200 |
| Icom IC-2820H | 500 |
| Icom ID-31A, ID-51A, ID-51E, also Plus and Plus2 | 500 |
| Icom ID-4100A, ID-4100E, ID-5100A, ID-5100E, ID-880H, ID-80H | 1000 |
| For cars: BTECH UV-2501, UV-2501+220, UV-5001, UV-25X2, UV-25X4, UV-50X2, QYT KT8900, KT8900R, KT8900D, KT7900D, KT5800, KT980 Plus, KT-UV980, KT-WP12, KT-5000, WACCOM MINI-8900, Juentai JT-6188 Mini and Plus, Sainsonic GT-890, Zastone MP-300, Luiton LT-588UV, Jetstream JT2705M, Surecom S-KT8900D, Radioddity QB25, Anysecu WP-9900, and the handheld QYT KT-8R | 200 |
| For cars: AnyTone AT-778UV, Retevis RT95, CRT Micron UV, Midland DBR2500, Yedro YC-M04VUS | 200 |
| For cars: AnyTone AT-5888UV, Intek HR-2040, Polmar DB-50M, Powerwerx DB-750X | 750 |
| For cars: TYT TH-9000D and TH-9000D Plus, Luiton LT-580, Retevis RT9000D | 200 |
| For cars: TYT TH-9800, TH-7800 | 800 |
| For cars: Retevis MA1 | 999 |
| For cars: Yaesu FTM-3200DR, FTM-3200DE, FTM-7250DR, FTM-7250DE | 199 |
| Kenwood TH-D72A, TH-D72E, and for cars: TM-D710A, TM-D710E, TM-D710GA, TM-D710GE, TM-V71A, TM-V71E | 1000 |
| Kenwood TH-D74A, TH-D74E, TH-D75A, TH-D75E | 1000 |
| Kenwood TH-F6A, TH-F7E | 400 |
| Kenwood TH-K20A, TH-K20E | 200 |
| Kenwood TH-D7A, TH-D7E, TH-G71A, TH-G71E, and for cars: TM-D700A, TM-D700E, TM-G707A, TM-G707E | 180 to 200 |
| For cars: Kenwood TM-V7A, TM-V7E | 280 |
| Kenwood TH-K2AT, TH-K2A, TH-K2E, TH-K2ET, and for cars: TM-271A, TM-271E, TM-281A, TM-281E, TM-471A, TM-471E | 50 to 100 |
| For cars: Leixen VV-898, VV-898S, VV-898E, LUITON LT-898UV, Jetstream JT270M, JT270MH | 198 to 199 |
| Retevis RB15, RB615 | 99 |
| Retevis RT1, RT26, Boblov X3Plus | 16 |
| Retevis RT23, RT87 | 128 |
| TDXone TD-Q8A, Boristone BR-3, Lanchonlh HG-UV98 | 128 |
| Radioddity R2, Retevis RT24 (also the newer one that charges over USB-C), RT24V, H777S | 6 to 16 |
| TYT TH-UVF8F, TH-UVF8D, TH-UVF1, Rugged RH5R-V2 | 128 |
| Quansheng UV-K5, UV-K5 (8), UV-K5 (99), UV-K6, UV-K1, Retevis RA79, MaxTalker TK-6 | 200 |
| Quansheng UV-K5 with the program F4HWN 4 | 200 |
| Quansheng TG-UV2+ | 200 |
| Quansheng TK11 | 999 |
| AnyTone TERMN-8R, OBLTR-8R | 200 |
| For cars, 4 m band: AnyTone AT-5189 | 250 |
| For cars: AnyTone AT-5888UVIII | 750 |
| TIDRADIO TD-M11 | 22 or 16 |
| Puxing PX-888K | 128 |
| For cars: BTECH UV-50X3 | 2 x 500 |
| For cars: Retevis RT98, AnyTone AT-779UV | 199 |
| Retevis HA1UV, HA2, Ailunce HA2 | 1024 |
| TYT UVL-15W | 1000 |
| Ruyage UV58 Plus, Radtel RT-890, Iradio UV-5118 Plus | 999 |
| Abbree AR-518, Iradio UV-5118, Hiroyasu UV-5118, Socotran UV-5118, Jianpai FT-UV78, Radtel RT-850, Ruyage UV58 | 128 |
| Quansheng UV-K1 and UV-K5 V3 with the program F4HWN 6.3 or 7.0, or Dondji | 1024 |
| Baofeng UV-B5, UV-B6 | 99 |
| Baofeng UV-3R | 99 |
| TYT TH-350, TH-UV3R, TH-UV3R-25 | 128 |
| TYT TH-UV8000D, TH-UV8000E | 128 |
| Baofeng BF-888S, BF-M4, BF-1901, BF-1904, BF-1909, BF-V8A, BF-T20, W31E, Retevis H777, H777 Plus, H777 V4 | 16 |
| Baofeng MP31 | 38 |
| Ansoko A-8S, Arcshell AR-5, AR-6, Greaval GV-8S, GV-9S, Maverick RA-100, RA-425, MaxTalker MT-8S, Radioddity GA-2S, Tenway TW-325, Zartek ZA-758 | 16 |
| Puxing PX-777, PX-328, PX-2R | 128 |
| Alinco DJ-G7T, DJ-G7E | 1000 |
| For cars: Alinco DR-735T, DR-735E | 1000 |
| For cars: BridgeCom BCM-220 | 250 |
| Kenwood TK-260G, TK-270G, TK-272G, TK-278G, TK-360G, TK-370G, TK-372G, TK-378G, TK-388G | up to 128 |
| For cars: Kenwood TK-760G, TK-762G, TK-768G, TK-860G, TK-862G, TK-868G | up to 128 |
| Kenwood TK-280, TK-380, TK-2140K, TK-3140K, TK-3140K2, TK-3140K3 and for cars TK-780, TK-880: the first group | 250 |
| Kenwood TK-270, TK-278, TK-370, TK-378 | 32 |
| Kenwood TK-272, TK-372 | 10 |
| Kenwood TK-260, TK-360 | 4 |
| For cars: Kenwood TK-760, TK-768, TK-860, TK-868 | 32 |
| For cars: Kenwood TK-762, TK-862 | 2 |
| For cars: Kenwood TK-7108, TK-8108 | 8 |
| For cars: Kenwood TK-7102, TK-8102 | 4 |
| Weierwei VEV-V8 Plus | 199 |
| Weierwei VEV-V6 | 128 |
| KSUN M6 | 80 |
| KYD NC-630A, Plant-Tours MT-700 | 16 |
| KYD IP-620 | 200 |
| Feidaxin FD-268A, FD-268B, FD-288A, FD-288B, FD-150A, FD-160A, FD-450A, FD-460A, FD-460UH | 99 |
| For cars: Zastone ZT-D9000 | 512 |
| For cars: Baojie BJ-9900 | 256 |
| For cars: Luiton LT-725UV, Baojie BJ-218 (also Zastone, Hesenate), BJ-318 | 256 |
| Alinco DJ-596, DJ-175, and for cars DR-135T, DR-235T, DR-435T, DR-03T, DR-06T, Jetstream JT220M | 100 |
| Baofeng BF-T8, BF-U9, Arcshell AR-8, Retevis RB27 | 99 |
| Baofeng BF-T1 | 20 |
| Retevis RT15, RT18, RT20, RT21, RT21H, RT22, RT29, RT86, RT86A, RT86S, RT622, RB26, RB48, RB75, RB85, RB89, RB626, RB648, Radtel T18, Abbree AR-63, LUITON LT-316, TIDRADIO TD-M8, WLN KD-C1, KD-C1T, Zastone ZT-X6 | 16 to 32 |
| For FRS, GMRS, MURS and PMR446: Baofeng BF-T20FRS, BTECH FRS-A1, FRS-B1, Retevis H777H, RB17, RB17A, RB17P, RB17V, RB18, RB19, RB19P, RB23, RB27B, RB27V, RB28, RB28B, RB29, RB87, RB617, RB618, RB619, RB627B, RB628, RB628B, RB629, RT16, RT19, RT22S, RT40B, RT47, RT47V, RT68, RT76, RT619, RT647, RT668. The law has set their frequencies, so that only tones, names and power are changed | 5 to 128 |

Choose the model in the details of the radio, plug the cable in, switch
the radio on and press **Read**: its channels are listed, and a backup of everything in it is saved in Documents, Perfect SDR,
Handheld radios. Every radio has its own backups, and **Put back** makes it as it was then. If another radio of the list is on the
cable than the chosen one, the app says so.

The Yaesu FT-60, VX-1, VX-2, VX-3, VX-5, VX-6, VX-7, VX-8, VX-150, VX-170, VX-177, FT-50R, FT-90R, FT-7100M, FT-8000R, FT-8100R, FT-1500M, FT-1802M, FT-1900, FT-2800M, FT-2900, FT-70D, FT1D, FT2D, FT3D, FT5D, FT-7800, FT-7900, FT-8800, FT-8900, FTM-3200D and FTM-7250D cannot be asked for their memory. They are put into their copy mode by hand, and the app says which key to press when. The VX radios, the FT-70D to FT5D and the two FTM show on their own display whether a copy arrived. An FT2D with the second version of its program is in the list as "Yaesu FT2DR v2". Later VV-898S and VV-898E have two lists of channels: choose "Leixen VV-898S Dual Bank" for them, which the app also says when it reads one, and find the second list after the first, from 100 on. The FT-8800 has 512 channels for each of its sides: those of the right side come after those of the left one, from 513 on, and which channels its scan passes stays as it is. The Kenwood radios are asked for one channel after the other, at the speed that is set for their PC port: a backup of them holds their channels, and their other settings stay in the radio. The TH-K2 and the TM-271, TM-281 and TM-471 are programmed as they come, with names and half of their channels.

- **Channels** are changed in a form: name, receive and send frequency, tones, power and bandwidth. **Write** saves another backup, writes
  only what is different and checks it. A radio with other channels than the one that was read is not touched.
- **Satellites** in FM, such as the ISS, SO-50 or AO-91, become a row of channels with the Doppler shift for receiving and
  sending, and with the tone of the repeater. The same row fits every pass.
- **Passes** are listed with their height, and for the chosen one a table says at which time to switch to which channel or frequency,
  and where to point the antenna. **Print** puts it on paper. **Start** is for outside, on a phone or tablet: it counts down to the
  pass, then shows the channel in large letters, says each new one aloud, and needs no internet.
- **Files** of CHIRP can be read: lists of channels (CSV) and backups of the radios in this table (IMG).

Phones and tablets cannot use the cable. They can use a serial port in the network, and show the list, the channels and what fits in a pass.

### DX spots

The DX spots screen shows who is on the air where, as a list and as maps of the bands. Press a callsign to listen there; it also
goes into the line of the logbook, with the reference of a park or a summit. While you listen, the callsigns stand on the waterfall
and can be pressed too. The list can also stand below the waterfall and below the logbook.

The screen is made for people who have never used a DX cluster. Before a source is on it says what a spot is and has one button
to begin with. The list says each station in plain words: who it is and where, the mode and the band, and who heard it how far
from you. **Best chance** shows the stations that were heard near you, the nearest listener first, because what is heard near you
is what you may hear too; **New for you**, **Parks and summits** and **Everything** are the other choices. Press a station and the
card beside the list says what to do next: listen, answer, write it into the logbook. Sources, filters, alarms and everything
else have a button each, and **Table** shows the same stations with all columns and the band maps.

Choose the sources, which are off at first:

- **DX cluster** stays connected to one or several nodes where people tell each other whom they hear. About 50 nodes are ready to
  choose, and any DX Spider, CC Cluster or AR-Cluster node can be added, with a password if it wants one. The node gets your callsign.
  **Skimmer spots** adds what the automatic receivers of the [Reverse Beacon Network](https://www.reversebeacon.net) hear.
- **POTA spots** are stations in parks, from [Parks on the Air](https://pota.app), asked every two minutes. **WWFF spots** are stations
  in nature reserves.
- **Web cluster** brings the spots over the web where a cluster cannot be reached. Data provided by [HamQTH.com](https://www.hamqth.com).
- **PSK Reporter** shows what receivers near you hear, or who hears you, from [pskreporter.info](https://pskreporter.info), asked
  every five minutes. It gets the first four letters of your locator, or your callsign.

What else there is:

- **The list** has more than 40 columns to choose from, such as distance, direction, zones, prefix and what is worked and confirmed at all,
  on the band and in the mode. The right mouse button or a long press opens everything that can be done with a spot: look it up, log it,
  turn the antenna, spot it again, leave it out.
- **Filters** have names. Each one joins bands, modes, words, callsigns, countries, continents, members of LoTW and eQSL, and what is
  new for your log. They can be saved to a file.
- **Alarms** ring for callsigns (`3Y*` means all that begin with 3Y), references, countries, or whatever is new for your log. Each one
  chooses its ways: a message of the system, a sound, a voice, an e-mail, a light on USB or a message to another program in the network.
  Mail, sounds and voice are set up in Settings, Alarms. **Silence** stops them all for a while.
- **Band maps**: up to ten, each with its own band, filter and age. They follow a receiver or stay on a band. Drag over the scale to see
  a part of it. Alt and the arrow keys go to the next spot, with Shift to the next one that is new for your log.
- **World map** shows where the stations are, with night and grey line, and the way to the one you press.
- **Overview** counts the spots of each band and shows announcements, reports about the sun and who hears you. **Console** shows
  everything the node says and takes commands.
- **Send a spot** tells the others whom you hear, also with split. A station in a park can be spotted again at Parks on the Air.
- If a spot says where the station listens, such as `up 2`, a transceiver can be set to split.

### Transceiver

Controls a transceiver beside the computer: frequency, mode, meters and whatever else it has (volume, power, filter, AGC, split, second
frequency, antenna tuner, Morse keyer). It has a screen of its own and is set up in Settings, Transceiver. Every digit of the frequency
turns with the wheel, a click or the arrow keys, or type a frequency in MHz. There are two fine tuning bars, a bar for every band, all
meters with their peak, and a button, list or slider for everything the radio can do. Change this page arranges them, makes buttons of
your own and sets of sliders, for each model separately, and saves the arrangement as a file.

Menu reads and changes the settings in the radio's own menu: by name for the IC-7300, FT-991A, FTDX10 and TS-590SG, by the number in the
manual for many others. Most radios can be switched on and off from here too.

Macros do several things with one press, one step in each line: a mode, a frequency, any control, a command from the manual, a pause or
Morse code. They come in groups, for all radios or for one model, and have buttons on the page Radio. Take a snapshot keeps how the whole
radio is set, to bring it back later. The macro files of Ham Radio Deluxe can be taken over. The command tester shows every byte that goes
to the radio and comes back.

Connections keeps as many radios as you like, each with its own way, model, buttons and macros, and several can be connected at the same
time. One can lead and the others follow, with a distance between them for a transverter. Find my radio tries every serial port and
speed.

Programs lets others use the radio through this app, several at the same time, so that WSJT-X, a logger and the app do not fight over
one port. It speaks as rigctld of Hamlib, as Ham Radio Deluxe, as a Kenwood TS-2000 or TS-480 in the network, on a serial port or on a
made-up one, and in lines of JSON for scripts. Without a transceiver, programs can tune the receiver of the app. It can also offer a
serial port with a keyer or a rotator on the network. All of it is off at first and only reachable from the same computer, and programs
transmit only while Allow transmitting is on.

Tools is for what you do now and then. Everything that transmits needs Allow transmitting.

- **Tune**: a weak carrier for an amplifier or an antenna tuner, with power and SWR beside it. It ends by itself, and power and mode are
  as before.
- **Sweep and search**: the radio steps through a band and draws a picture of it with its S meter, or stops where it hears a signal.
  Works with every radio that tells how strong a signal is, also without an SDR.
- **Voice messages**: 12 of them, from the microphone or a WAV file, repeated until somebody answers. The memories in the radio too.
- **D-STAR**: callsigns, repeaters, the message, and a list of who was heard, for the Icoms that have it.
- **Beside the radio**: antenna tuners of Elecraft and LDG, amplifiers of Elecraft and SPE, and the Antenna Genius. They follow the band
  of the radio, and the antenna is chosen by band.
- **SDR at the IF output**: the receiver stays at the IF, the picture shows the band around the radio, and tuning one tunes the other.
- **Radio files**: write a file for a radio that is missing, line by line, and try each line with the radio.

These are the ways to your radio:

- **USB or serial cable**: Icom, Kenwood, Yaesu, Elecraft, Xiegu, Ten-Tec and others, more than 160 models. Choose the model and the
  port. No other program is needed. On Linux your user has to be in the group that may use serial ports (`dialout` or `uucp`).
- **Network**: radios with a network port of their own, and every other model whose serial port is offered on the network, for example by
  `ser2net` on a Raspberry Pi. Works from phones and tablets too.
- **Icom network**: IC-705, IC-7610, IC-9700, IC-905 and others with network control. Set up a user in the menu of the radio.
- **[Hamlib](https://hamlib.github.io)**: start its server with the number of your radio, for example
  `rigctld -m 3073 -r /dev/ttyUSB0`. Leave the address empty if it runs on the same computer. rigctld has no login, so use it only in a
  network you trust.
- **flrig**, and **OmniRig** on Windows, if one of them already controls your radio.
- **Made-up radio**: any of the models inside the app, to try everything without a radio.

Another radio is a file: see [the radio files](crates/rig/src/radios/README.md).

**Receive with the transceiver** makes a radio of the app out of its sound, for the waterfall, the digital modes, Morse code, FT8 and
pictures. Choose the sound card at Sound from the radio, often USB Audio CODEC, and press Use. It is also offered where you add a radio.
It shows the 4 kHz beside the frequency on the dial, or what the filter of the radio lets through of it: click a signal there to read it, and tune further away
to tune the transceiver. If the app is not connected to the transceiver, type the dial frequency and the mode, and the app says when you
have to turn the dial. The input level should reach about 75 % on strong signals; the lamp beside it lights up when the sound is too loud.
You hear nothing twice, because this radio starts muted. What you send goes back to the same transceiver while Allow transmitting is on. A sound card
that was pulled out comes back by itself. Computers, iPad and iPhone can do this. A program that controls the app cannot choose the sound
card, because it could be a microphone.

A **(tr)uSDX** with firmware 2.00u or newer needs no sound card: one USB cable carries its commands and its sound in both directions. Choose
the model (tr)uSDX and uSDX and the port, connect it, and press Use at Receive with the transceiver. It gives and takes sound only while the
app needs it, its own loudspeaker stays on, and its frequency cannot be changed while it transmits.

**Transmitting** is off after every start. Switch on Allow transmitting to key the radio, speak through it or send Morse code with its
keyer. The radio is let go when the connection breaks, the app hangs, or the longest transmission is over. You need a licence for the
frequency you send on.

**Keyer** in the settings is for a keyer beside the radio, which works with and without a connection to the transceiver:

- **WinKeyer** of K1EL, versions 1 to 3, on a serial port or through a serial server on the network (`192.168.1.20:4001`, 1200 baud, 2 stop
  bits), so also from a phone. Speed, paddle, PTT and sidetone are set in the app, which shows what the paddle
  sends. From version 3.1 it also keys RTTY.
- **Serial line** keys Morse code with DTR or RTS, and true FSK for RTTY with 45, 50 or 75 baud with DTR, RTS or TX data. PTT is
  the other wire or the transceiver. It can be the port the transceiver is already connected to.

Interface box sets which line does what for a RIGblaster Advantage, microHAM, Navigator or SignaLink USB.

Follow transceiver keeps the radio and the selected receiver together: turn the knob and the app goes along, click in the spectrum
and the radio does, or both. Connecting never changes what the radio is tuned to. With a satellite, the radio gets the
frequency with the Doppler shift.

Spectrum of the transceiver takes over what newer Icoms and Kenwoods draw on their own screen, and shows it as a radio of the app
with a waterfall, for radios with two receivers one for each. Satellite send frequency keeps the second frequency of the radio, or its only one, on the frequency where the
satellite hears you, corrected for the Doppler shift during the whole pass.

### Antenna rotator

The Rotator screen turns an antenna to a callsign, a country, a locator, a direction you type, or a place you double click on the
map. Two dials show where the antenna points and where it is going, and a click on them turns it. The world map or a great-circle map around your station
shows the beam, with land or a picture of your own as the ground, locator fields, the night and the DX spots. The buttons
Turn and Long path stand wherever the app shows a station: in the logbook, the DX spots, FT8, APRS and the callbook.

- **On a USB or serial cable, or through a serial server in the network:** Yaesu GS-232A and GS-232B, EasyComm I, II and III, SPID Rot1Prog
  and Rot2Prog, Hy-Gain DCU-1 and Rotor-EZ, Green Heron RT-20 and RT-21, M2 RC2800, Prosistel, Radant, and rotators that are plugged into
  a Yaesu transceiver. Many controllers of other makers and homemade ones imitate one of these.
- **Through a program:** `rotctld` of [Hamlib](https://hamlib.github.io), which knows most of the others, or PstRotator with its UDP
  control switched on. Neither has a login, so use them only in a trusted network.
- **At a [remote station](#remote-station):** whoever uses the radio there sees its antenna, and turns it if that is allowed at the station.

Several rotators can stay connected. Give each one its bands, and the app chooses the right one when you change the band. Directions you
need often get a name of their own, and everything that goes to the controller and comes back can be read in a log, where you can also type commands
to calibrate it.

Phones and tablets reach the rotator through the network. **Follow the satellite** goes to where the satellite rises three minutes early, keeps
the antenna on it and can park it afterwards. Before each pass the app works out whether the antenna gets there best straight, turned
around with the elevation beyond 90°, or through the overlap, so that it does not have to go all the way around in the middle of a pass.
It never goes beyond the ends you enter for your rotator. Turning it by hand or pressing Stop ends the following, and after
a start of the app it is always off.

Other programs can turn the antenna through the app: loggers and satellite trackers as if it were `rotctld` or PstRotator, and contest
programs with the messages of N1MM. On Windows the app also follows trackers that offer their directions over DDE. All of this is off until
you switch it on in Settings.

### Remote station

Leave the radio where the antenna is and listen from anywhere: `perfect-sdr-station`, a program without a window that comes with
the downloads for computers, runs beside an SDR on USB or a transceiver with a sound card. It sends the sound and the waterfall to the app on
any device, which tunes the radio. The connection is encrypted and needs a password.

A transceiver there has all of its controls in the app: buttons, sliders, meters, the second frequency, split and commands.

If the app itself already runs beside the radio, the switch Share this radio does the same.

If the radio can transmit, you can send with it from anywhere, once somebody at the station has allowed that by hand. The power goes off by itself
when the connection breaks.

My stations lists the stations in the same network. From outside, open Remote access there, press Sign in and use your own
Tailscale account: it is built into the app and the station, so there is no port to open and nothing else to install. A Headscale server of your
own, NetBird, any other VPN or an open port work too. 15 kB in a second are enough for a mobile network. How to set it up is in [docs/remote-station.md](docs/remote-station.md). On a Raspberry Pi or a mini PC it is a server that records all day, and a complete radio once you plug in a screen: [docs/home-server.md](docs/home-server.md).

The station can also open a radio to everybody, like a WebSDR: visitors listen in the browser, each on a frequency of their own, with the waterfall, all
modes, a list of what is on the air now, recording, and links to a frequency. It is off until you switch it on. See
[docs/public-page.md](docs/public-page.md). Whoever has a WebSDR or OpenWebRX already takes the settings along:
[docs/move-from-websdr.md](docs/move-from-websdr.md). Clubs can put a player, the receiver, a card or a badge of the station on their own websites.

### Parts in windows of their own

Every part, for example a waterfall, the satellite map or the receivers, can be taken out of the main window: with the
small button in its corner, or on the Listen screen under View, Layouts and own windows. F11 or Full screen fills the monitor the window is on, Escape goes back.
Put back, or closing the window, returns the part to its screen. Windows are opened again at the next start.

### Layouts and pictures of the window

**Save or delete a layout** under View, Layouts and own windows, keeps how the window is arranged under a name: panels, sizes, the placing of the radios and
the parts in windows of their own. Each saved layout then has a button there. **Screenshot** under More on the Listen screen saves a picture of the
window in `Perfect SDR` in your pictures folder; only on Linux.

### Calendar

The Calendar screen keeps nets, contests and other appointments, once or repeated, in UTC or in your own time. It shows them as a list or a
month, together with planned recordings and the satellite passes that are recorded. It reminds you with a notification and a short sound.
If you want it, the app does something when the time comes: tune the receiver, the transceiver or both, record, run a macro of the
transceiver or open a screen. Files of other calendars (.ics) can be read and written. The app has to run for all of this.

### Program lock

Settings, Program lock keeps others away from your station with a password. Ctrl+Shift+L (Cmd+Shift+L on a Mac) covers the window, or it
locks by itself when nobody has used it for a while. Receiving and recording go on, what you are sending ends, and transmitting is no
longer allowed. Knobs and other programs can change nothing until the lock is open. It keeps people away from the window and does not
protect the files on the computer. The settings page says how to get in again without the password.

### Bands and memories

Every band has a button, on the Listen screen and for the transceiver. It remembers the last three places on the band with their mode:
press it again for the next one. Settings, Bands chooses the layout: IARU region 1, 2 or 3, which goes by your locator, or the bands of a
licence in Germany, Turkey and the USA. Copy one to change bands, their order and what each part is for, and save it as a file. The app
can set the mode by the part of the band, play a sound when you leave the bands, and refuse to send outside of them.

Saved keeps frequencies in folders inside folders. A memory can also hold the filter, the shift of a repeater, the tone, the second
frequency and the controls of the transceiver, which are set when you take it. Useful frequencies come with the app: calling
frequencies, time signals and more. Folders can be hidden, sorted by hand, by name or by frequency, and go out and come in as JSON, CSV or a file for
CHIRP; lists of favourites of Ham Radio Deluxe come in too. The names stand in the spectrum, and a click goes there. Ctrl+F7 marks a frequency without a
name, and Ctrl+F5 and Ctrl+F6 go through the marks. The page Radio of the transceiver has the same memories for the transceiver alone.

### Logbook, memories and QSL cards

Type a callsign in the Logbook screen and press Enter: date, time, frequency and mode are filled in, and the contact is on
the disk before the fields are empty again. Without a radio, frequency and mode are typed beside them. The strip above the list has
everything else: change and delete, import and export, choose several, look up, send online, fetch confirmations.
Contacts through a satellite are saved with both frequencies: the one you heard and, in **Sent on MHz**, the one you sent on.
For QO-100 the app fills it in.

The list is a table. **Columns** puts any field into it, and a press on the name above a column sorts by it. **View** shows
contacts that belong together, such as those of the last 30 days or without a card, and keeps your own views. The right
mouse button opens a menu for a contact, and Shift and Ctrl choose several. Below or beside the table stands what is known
about the contact: which bands and modes you worked with that station and its country, earlier contacts, cards and online
logs, all fields, the QSL card and the map. A phone shows the same on the page of the contact, and the table with **Table**.

The search understands fields too: `band:20m,40m date>=2026-05 -mode:cw is:confirmed`. `each:country` leaves one contact for each country. Every field has the name it has in ADIF.
`OR` between two parts takes either of them.

**Import** takes over the logbook of another program: ADIF and ADX files, tables as CSV, and from Ham Radio Deluxe also the
backup (XML) and the database file. It first shows what is in the file. For contacts that are there already you choose: fill
in what is missing, leave them out, take those of the file, or add them again. One press takes all of it back.

**Several logbooks** under More keeps contacts apart, such as those of a club or an expedition. The open one is what the list, awards,
files and online logs are about. Backups and your other devices have all of them.

With **Record contacts** under New contacts the app records the sound while you write a contact down, and the contact has a button to
play it. A contact marked as a listener report counts for no award.

Open **More → Statistics** in the Logbook. **Analytics** and **My radio recap** use the contacts in the filtered list.
Choose a UTC day, Monday-based week, month, year or custom date range. All time includes undated contacts.
The previous period uses the same filters. Select a chart bar or an active calendar day to see its contacts.
Distances use the two recorded grid squares when available, otherwise the logged distance. The map draws up to 500
distinct routes from the four-character squares of each contact's MY_GRIDSQUARE and GRIDSQUARE. If either is missing,
the contact still counts but has no route. In an empty log, **Sample data** lets you try both views from Berlin, Tokyo,
San Francisco or Istanbul without adding contacts or changing your station settings.

In **My radio recap**, choose Aurora or Topographic and a language. **Save PNG** writes a story (1080 × 1920),
portrait (1080 × 1350) or square (1080 × 1080) in Perfect SDR under Pictures. **Copy image** puts the picture on the clipboard.
The picture is made locally. Your callsign (when the list has one station callsign) and approximate routes (Topographic)
are optional. Other operators' names and callsigns stay out of the picture.

**Logbook tools** in Statistics opens the rest. **Tools** above the contacts has the same parts by name, grouped as
Contacts, Send and print, List and Logbook; each opens as a page with the way back to the logbook above it.

- **Statistics** of the contacts in the list, by band, mode, country, year and hour.
- **All fields** of ADIF 3.1.6 for each contact, and fields of your own.
- **Change several** contacts in one step, fill in country, zones, distance or what the callbook knows, mark cards and online
  logs as sent or received, and take that back.
- **Contest log** with running numbers, a warning for stations you worked already, the rate, and a Cabrillo file for the organizers.
- **Files** with three choices. Export writes the contacts in the list as ADIF, XML or a table, as a map, or for POTA, SOTA and
  WWFF. Import takes over the logbook of another program. Backup saves the whole logbook, also by itself every day, and
  brings one back.
- **Cards and labels**: labels for QSL cards in the order of a bureau, straight to the printer.
- **Other programs**: contacts from WSJT-X, JTDX, JTAlert, MSHV and N1MM land in the logbook the moment you log them there. Off until you switch it on.
  The other way round, every contact you log here can go on to other programs, as messages like those of N1MM or as ADIF.
- **New contacts**: what each of them gets by itself, such as your radio, country and zones, or the solar values.

If you have several callsigns, add them under Settings, Callsign and place. The logbook shows the contacts of
the callsign in use. Above the list you can switch to all contacts. Every card design works for all your callsigns.

A QSL card is saved as a PNG picture of 1680 by 1080 dots in `Perfect SDR` in your pictures folder; backups of the logbook
go to `Perfect SDR` in your documents folder. Everything else is in the folder for settings of your system, on Linux
`~/.config/perfect-sdr`. How contacts are written there, and why nothing is lost when the power fails, is in
[docs/storage.md](docs/storage.md).

**QSL cards** in the menu (on a phone under All) shows the designs of the cards. Five come with the app: Letterpress, Great circle
map, Photo, Morse and Satellite. Choose **Use** to make a design active. **New design** begins with a template or an almost
empty card. **Edit a copy** opens a template and creates a personal copy on the first change. If the template was active, its copy
becomes active. **Edit** opens your own design. You can move and change everything and add text, pictures and details of the
contact. You can preview designs with each of your callsigns. The active design applies to all contacts unless you choose a
different one for a specific contact in the logbook. Each design is a text file. See [cards/README.md](cards/README.md).

What is done with the cards of your contacts is in the logbook, under **Cards**. Choose contacts there, or take all that still need a
card: **Save as pictures** makes pictures, **Print** puts them into a PDF file, four in real size (14 by 9 cm) on an A4 page, and opens it
with your PDF program, and **Mark as sent** notes that they went out.

The Awards screen begins with three answers: which awards you have reached, which ones you are close to, and what to do next,
such as asking for the confirmations that are still out. Below are all awards, DXCC, WAS, WAZ, WAC, VUCC, WPX, IOTA, POTA, SOTA,
WWFF, the German DLD and others. An award shows the way of its countries, zones or parks from worked to confirmed and granted;
press a step to see only those, and a line to see its contacts and on which bands you have it. An award is a small text file, and
you can [add your own](crates/entity/awards/README.md) under **Set up**. Type a callsign there to see its country, zones, distance
and bearing. With a
free key from [HamQTH](https://www.hamqth.com) or your account at [QRZ.com](https://www.qrz.com), entered in Settings, Callbook,
the app also finds name and place and fills them in while you log.

**Country list** on the same screen has all countries of the DXCC list, also the deleted ones, with prefixes, zones, dates and what you
have of them. Beside it you keep callsigns that are somewhere else than their letters say, go back to an older country file, and load
the lists of LoTW, eQSL, Club Log, SKCC and FISTS users. Where these come from is in
[crates/entity/data/README.md](crates/entity/data/README.md).

### Online logs

The Online logs screen sends your contacts to LoTW (with TQSL on a computer), eQSL, QRZ, Club Log, HRDLog, Wavelog, Cloudlog,
HamQTH and QRZCQ, and fetches what was confirmed. For each service it lists what is not there yet, what was refused and why, what is
only there and can be added to your logbook, what you deleted here but not there, and what is confirmed, with the pictures of your
eQSL cards. HRDLog, HamQTH and Wavelog can show others where you are on the air. Each of your callsigns has its own access, and
contacts wait while there is no connection: [docs/online-logs.md](docs/online-logs.md).

### Sync between devices

Settings > Sync brings the logbook, the memories, your station and the look of the app to the same state on all your devices:
through a folder they share (iCloud Drive on macOS and Windows, Dropbox, Syncthing and others), through a server of your own
with WebDAV, or through Google Drive in builds that are registered at Google. It is off at first, every device keeps a full
copy, and nothing is lost without a connection. What is copied and how: [docs/sync.md](docs/sync.md).

### When something goes wrong

The app writes errors, warnings and crashes into a file that is still there after it was closed: Settings, Error log, Open the
log. Passwords, your callsign, your place and the names of your computers are left out. If you want to help, switch on Send error
reports there: the developer then gets errors and crashes, without anything that says who you are. That is off by default, and
Show reports has every word of them. More in [docs/errors.md](docs/errors.md).

The app collects no data about you. What it stores and what it loads: [docs/privacy.md](docs/privacy.md).

### Sound and recordings

- **Modes**: WFM, NFM, AM, USB, LSB and CW. For USB and LSB the frequency is that of the suppressed carrier. In CW a signal on the
  frequency is heard as a tone of 700 Hz. Steps of 0.1 and 1 kHz, under Step beside the frequency, help to tune them.
- **Filter**: drag the slider, or the edges of the channel in the spectrum.
- **AGC**: makes weak and strong signals equally loud in AM, SSB and CW. Off is a fixed gain of 40 dB, limited so that strong signals do
  not get louder than with the others.
- **Noise reduction** lowers steady hiss, the **noise blanker** cuts out clicks, and the **notch** removes whistles: up to four steady
  ones by itself, or the tone chosen with its slider. They apply to all radios.
- **Rewind**: the app keeps the last minute of everything the radio receives. Click a signal in the waterfall with the right mouse button
  and choose Listen from here to hear what you missed, or go back with Go back 10 s, the left arrow key, or by dragging the seconds
  beside the waterfall. Any frequency and mode in the band can be tuned in the past too. SSTV and running recordings stay in the
  present. Another band, End or Live ends it. The past is only in memory, up to 290 MB per minute and radio; Settings,
  Recording changes how much is kept, or switches it off.
- **Recordings begin earlier**: a recording contains the 5 seconds before the button was pressed (Settings, Recording: 3 to 10 seconds, or
  off). If you listen to the past, it begins at what you hear instead. The raw signal goes back at most to where the radio moved
  to this part of the band.
- **Play back**: The Recordings screen lists your recordings. Sound is just played. A recording of the spectrum becomes a radio
  of its own, whose receiver you can tune inside the recorded band, with any mode and filter. Recordings of other programs work
  too if their name has the frequency, such as `145800000Hz`, and their sample rate is a multiple of 240,000. Sound can be WAV,
  FLAC, Opus or MP3.
- **A part again and again**: pull over the picture of the sound to repeat a part, or press From here and To here while it plays. Sound
  also plays at half to twice the speed with the same pitch.
- **Facts in the file**: each recording says its frequency, mode, time, radio, your callsign and a note, and other players show them.
  Details changes the title, the note, the callsign, the radio and the name of the file.
- **Tidy up**: find recordings by any of these words, sort them, make folders, and copy, move or delete several at once with Select.
- **Without a radio**: Try sample signals on the start page plays four signals that the app makes itself.
- **Calibrate**: sticks are often a little off frequency. Tune to a signal whose frequency you know, type it in Settings, Radios and correction
  and press Calibrate, or enter the correction in ppm. Each radio has its own.
- **Sound**: Settings, Sound chooses the speaker, with a test sound, the level of both sides, a main volume, filters against hum
  and hiss, the same sound in both ears, left and right swapped, and how much sound is kept in reserve against gaps. If the
  chosen speaker is unplugged, the system default plays until it is back.
- **Recording**: Audio records the sound of the selected radio as FLAC, WAV, Opus or MP3, no matter how loud it is played. Settings, Recording
  chooses the quality and the bandwidth, begins a new file after some time or size, and can leave out what the squelch hides. Pause,
  Restart and Reset are on the Recordings screen and on the page Radio of the transceiver. Spectrum records
  everything the radio receives as a WAV file with I and Q, about 10 MB per second at 2.4 MHz; when the radio moves to another
  part of the band, a new file begins. The files are in `Perfect SDR` in the music folder, which can be changed in Settings,
  Recording. Above 4 GB they are RF64 files, which not every program reads.
- **Plan a recording** on the Recordings screen records at a time you choose, once, every day or every week: enter date and start in UTC, how
  long, the frequency and the mode, and press Add. The app has to run then, with a radio. The receiver of the Receive screen is
  tuned for it and goes back afterwards.

### Measuring and identifying signals

Measure, under More on the Listen screen, turns the mouse into a measuring tool: drag a box over a signal in the spectrum or the waterfall. A
card beside it shows the middle, width, duration and height of the box, and how wide and how strong the signal in it is. The
edges can be dragged, a click still tunes, and Escape takes the box away. In the waterfall the box moves along with the signal.

"What is this signal?" on the card or in the right mouse button menu, or under More for the receiver's frequency, listens for
about three seconds and guesses the kind of signal:

- Bare carrier, Morse code, AM, USB, LSB, narrow FM, FM broadcast, packet radio, SSTV, on-off keyed data, data with 2 or 4
  frequencies, data with 2 or 4 phases, or something that looks like noise. For data it also measures the changes per second and
  names a well-known use, if there is one with these values.
- "Fits well", "Possible" and "Unsure" say how well the signal fits. It is a guess, not a proof: many systems look alike.
- It only looks at the shape of the signal. Nothing is decoded, and no content is shown.
- It listens to the present. A box can also measure the past of a rewound waterfall, but not identify it.
- If the app has a mode for it, "Listen in" tunes to the signal with that mode.

### Morse code

In CW the Listen screen writes down the Morse code you hear, below the waterfall, with its speed in words per minute.

- It reads 6 to 50 words per minute, finds the speed by itself and copes with uneven keying by hand.
- It follows the strongest tone in the filter. If several stations are heard, make the filter narrower.
- The newest letters are gray while they may still change. Tuning to another station begins a new line.
- `<SK>` is the end of a contact, `<KN>` means that only the called station shall answer, `<AS>` asks to wait, and `<HH>` is a
  mistake of the sender.
- Volume, squelch and noise reduction do not affect it. Very weak signals and crowded frequencies give wrong letters.
- **Write** opens a line for text to send in Morse code, see [Sending text](#sending-text).

### Digital

The **Digital** screen has everything that is sent as data instead of speech. First choose at the top what you want to do:

| | |
| --- | --- |
| Quick contacts | FT8 and FT4: short messages, and a contact that goes on by itself |
| Typed chat | PSK31, RTTY, Olivia and many others: you type to each other |
| Morse code | read and sent as text |
| Positions | APRS and packet radio: who is where, weather and messages |

All four look the same. The waterfall shows the signals, **Who is on the air** lists every station that is heard, and beside it is
the talk with the station you chose. Choose a usual frequency at the top and press a station. The button with the three dots at the
list and at the talk has what is needed less often. The line at the bottom says whether your messages go on the air or into a
recording, and **Change** beside it switches that. On a phone the list comes first, and a station opens its talk.

In **Typed chat**, **Morse code** and **Positions**, decoding starts automatically. **Stop** pauses the digital readers,
including the other open text tabs. The waterfall stays live and the conversation stays on screen. Press **Read** to resume
at the same frequency. Choosing a different mode or returning from Listen starts decoding again. **Quick contacts** has
its own **Read** and **Stop** controls.

### FT8 and FT4

**Quick contacts** reads the short messages of FT8 and FT4, everybody in a channel of 4 kHz at once. Choose a band there: the receiver
of this screen is tuned to its usual frequency and reading begins. It goes on without sound while another screen is open.

- The callsigns stand on the waterfall beside their signals. The list says in plain words what each station does, how far away it is
  and how well it is heard. **All messages** in the menu of the list shows every message with its time and tone instead.
- **Add to logbook** writes the sender into the logbook, with time, frequency, mode, grid locator and reports. The list tells
  who is in there already, on this band or on another one.
- **CQ** and **For me** show only calls to everybody or messages for your callsign.
- Letters behind each message tell what a contact would bring: a new country, zone, grid, state or prefix, at all or on this band.
  **Needed** shows only the stations you look for, **What is needed** says what counts, and an alarm can tell you about them.
- Signals down to about 20 dB below the noise are read, also several on top of each other.
- All stations send at the same moments, so the clock of the computer has to be right to about a second. The screen says so if it
  is not. Recordings of FT8 can be read too, there the app finds the moments by the signals.
- **Call everybody** sends a CQ, **Answer** replies to a station. The rest of the contact goes on by itself, from the reports
  to the goodbye, and is then written into the logbook. After eight times without an answer it ends, and Escape ends it at once.
- The own signal lies where nobody was heard. A click on a free place of the waterfall moves it.
- It sends with an SDR that can transmit, after "Send on the air" was switched on, or with a transceiver, after "Allow
  transmitting" was. Both are off at every start. The transceiver is tuned to the receiver's frequency and put into its data
  mode. Without either, one message goes into a recording.
- **Report to PSK Reporter** tells [pskreporter.info](https://pskreporter.info) every five minutes who you hear, with your callsign
  and grid locator. It is off until you switch it on, and recordings are never reported.

To read WAV recordings of single slots without the app:

```bash
cargo run --release -p perfect-sdr-dsp --example ft8 -- recording.wav
```

### Digital modes and APRS

**Typed chat**, **Morse code** and **Positions** read and answer stations that send text as tones. Choose the mode and one of its usual
frequencies at the top, and press a station in the list or a signal in the waterfall. **Digital decoder** in the Mode menu shows the
same text below the waterfall of the Listen screen.

| Modes | |
| --- | --- |
| Morse code | also all signals of a band at once |
| RTTY | 45, 50, 75 and 100 baud, with 170 Hz and wider shifts |
| PSK31, 63, 125, 250, 500 | also as QPSK |
| Olivia, Contestia, RTTYM | for very weak signals, 4 to 64 tones |
| MFSK, DominoEX, THOR, Throb, MT63, FSQ | MFSK16, 32 and 64 also with pictures between the text |
| Hell | drawn as a picture, because its letters are meant for the eye |
| Packet radio (AX.25), APRS | 1200 and 9600 baud on VHF and UHF, 300 baud on shortwave |

- In USB or LSB, click a signal in the waterfall to read it. It does not have to be exact: the decoder finds the middle and follows it.
  A right click or a long press shows what else can be done there.
- **Tabs** read several modes at the same time. Each has the places Main, A and B for three stations, and text is sent at Main.
- All signals of the mode in the 40 kHz around the receiver are read at the same time, and Morse code too. That fills the list, and
  **Only the chosen signal** in its menu ends it. The callsigns stand beside the signals, with what a contact would bring.
- **Read again** goes through the last minute at the marked place once more, for what you missed.
- Strength, IMD, quality and a tuning picture show how well a signal is heard. **RSID** tells the mode of a station and offers to switch.
- **Save** writes the text into a file in your documents folder, and **Saved texts** lists them.
- **Other sideband** is for a station that sends upside down.
- **Receive APRS** tunes to the APRS frequency of your region. It shows who is where, with distance and direction from your station,
  speed, weather and messages.

JS8 is left out, because there is no description of it that may be used here.

#### Sending text

The line below the talk is for your text, on the Listen screen **Write** opens it. What you type there is sent with Enter, in the chosen mode at the marked place in the
waterfall, or in Morse code while the receiver is in CW. You can go on typing while it is sent.

- It goes out with an SDR that can transmit, after "Send on the air" was switched on, or with a transceiver, after "Allow
  transmitting" was. Both are off at every start. The transceiver is tuned to the receiver's frequency and put into its data
  mode. Without either it goes into a recording. Escape or **Stop** ends it at once.
- **Send** stays on the air after the text, **Auto** goes back to receiving. **Pause** stops in the middle and gives back what was not sent.
  Options has sending letter by letter, a tone of its own beside the one that is read, repeating, RSID and Video ID.
- **Picture** sends one between the text, in MFSK16, 32 and 64. Those that arrive are shown below the text and saved with the SSTV pictures.
- **Macros** are texts that are sent with a press on their button or with F1 to F12. They come in sets that can be saved, shared and
  loaded, also from XML files of Ham Radio Deluxe. Words in braces are filled in, such as `{mycall}`, `{call}`, `{name}`, `{rst}` or
  `{time}`, and some do something: `{log}` saves the contact, `{repeat:15}` calls again after 15 seconds. The editor lists them all.
  A macro can also set the transceiver.
- Without a serial line or a keyer, a transceiver sends Morse code with its own keyer, or as tones in USB.
- In USB and LSB the signal has to lie 300 to 2700 Hz beside the frequency.
- With APRS, type the callsign of a station to send it a message, or none for a status that everybody sees. **Position** sends the
  place of your grid locator. Packets are sent with 1200 baud in NFM and with 300 baud in USB, but not with 9600 baud.

#### Contacts and stations heard

A click on a word of the received text puts it into the contact that you are making, as callsign, name, QTH, locator, report, number or
exchange. The callsign is looked up, and the app says whether it would be a new country, band or mode, how far away the station is and
in which direction. **Turn the antenna** points a rotator there. Tab goes through the fields, and Enter saves the contact with
frequency, begin and end, and with the mode as ADIF knows it, such as PSK31 or OLIVIA 8/500. In contest mode numbers and exchange are
filled in.

- **Heard stations** lists the callsigns in the text of all digital modes and of Morse code, with band, country and what a contact would
  bring. A callsign counts after DE or CQ, or once it was read twice. **Save as text** writes the list into your documents folder. It is
  empty after a start.
- **Alarms** ring for words such as CQ DX, for callsigns, for beginnings of callsigns such as 3Y*, for your own callsign and for new
  countries. Each can be switched off alone, and the text it was found in stands out.
- **Report text modes to PSK Reporter** tells [pskreporter.info](https://pskreporter.info) every five minutes whose text you read, as
  with FT8. It is off until you switch it on, and recordings are never reported.
### Pictures of weather satellites

The satellites Meteor-M2 3 and Meteor-M2 4 send what they see below them while they pass (LRPT). Open **Weather** and choose 137.9 MHz,
or 137.1 MHz, their reserve. The picture appears by itself, line by line, and is saved when the satellite is gone: in color and once
for each of the three channels that it sends, as PNG files in `Perfect SDR/Weather` in your pictures folder. This also works while
another screen is open.

- **Antenna**: a simple V-shaped dipole for 137 MHz with a free view of the sky is enough for high passes. The ordinary antenna for
  2 m receives them weaker.
- **Not needed**: tuning exactly, following the Doppler shift, or choosing the symbol rate. 72,000 and 80,000 symbols per second are
  recognized.
- **North is up** if your grid locator is set and the orbits are loaded. The screen then also says when the next satellite comes.
- **Later**: record the spectrum of a pass, and play it again under Recordings with a receiver on 137.9 MHz. It gives the same picture.

### SSTV pictures

Tune to a station that sends pictures, for example the ISS on 145.800 MHz in NFM. The SSTV screen draws each picture while it
arrives, and saves it when it ends as a PNG file in `Perfect SDR/SSTV` in your pictures folder. This also works while another
screen is open, on every connected radio, in NFM, AM, USB and LSB. SSTV has a receiver of its own, so you can listen to something
else meanwhile, also on the same radio while both are in the band it receives. Volume, squelch, notch and noise reduction do not affect
the picture.

- **Recognized by themselves**: Robot 36 and 72, Martin 1 and 2, Scottie 1, 2 and DX, PD50 to PD290, Pasokon P3, P5 and P7,
  Wraase SC2-120 and SC2-180.
- **Beginning missed**: the app usually finds out the mode from the lines after a few seconds, and draws from the first line it
  heard. If the signal is too weak for that, choose the mode by hand under Picture mode.
- **Corrected by themselves**: slant, a receiver that is up to 200 Hz off the frequency, and gaps when the network loses samples.

Beside the signal are two tabs: **Receive** and **Transmit**. While one is open, the other says how far a picture is that arrives or
leaves. To send a picture, choose a template or a JPEG or PNG file under **Transmit**, or open a saved picture under **Receive** and
choose **Send this picture**. It is cut to the size of the mode, in any of the
modes above, and your callsign is written at its top. **Templates** put words, frames and the picture you received into one for CQ, a
report or the goodbye, and can be changed and saved. **Correct** at a received picture puts it straight by hand or reads it once more
in another mode. A picture leaves the same way as [text](#sending-text). Modes that take longer than
"Longest transmission" in Settings > Transmit need a higher value there.

**Decode sound file** under **Receive** finds the pictures in a recording from anywhere, without a radio: one of another program, of
a phone or from the internet, as WAV, MP3, FLAC, OGG, Opus, M4A or AIFF with any sample rate. The file is read much faster than it
plays, and each picture in it is saved beside the received ones. Picture mode also counts here for pictures whose beginning is missing.

To decode a WAV recording of the app, without the app:

```bash
cargo run --release -p perfect-sdr-dsp --example sstv -- recording.wav
```

### Themes

Receive > View > Theme changes the look of the whole app, and Signal display how the spectrum is drawn. Five themes come
with the app: Graphite, White, Night station, Space postcard, and Amber and walnut. A theme is a small text file, and you can make
your own while the app shows every change as soon as you save it: see [themes/README.md](themes/README.md).

### Languages

The app speaks English, German and Turkish. It takes the language of the device, and English where it does not know that one. The first
page of the setup and Settings, Language choose another at once. Contacts, comments, addresses and decoded texts stay as they were written, and the search
finds a function by its English name too. Other programs always speak English with the app. How to correct a translation or add a
language is in [CONTRIBUTING.md](CONTRIBUTING.md#translations).

### Keyboard and screen readers

Everything in the app can be reached without a mouse. Tab goes to the next button or field and Shift+Tab to the one before, with a
frame around it. Space or Enter presses it, the arrow keys move a slider and go through the contacts, the satellites and other long
lists. Escape closes what is open and then gives the keys back to the radio, where M mutes and the arrow keys tune. Whatever is open
above the screen keeps the keyboard until it is closed. Ctrl+K finds any function by its name.

Screen readers get the names, the values and what is switched on, in the language of the app: Narrator and NVDA on Windows, VoiceOver
on a Mac, an iPhone and an iPad, TalkBack on Android, and Orca on Linux. The frequency of a receiver is one value that the arrow keys
change. A spectrum, a waterfall and a map are only named, because they are pictures.

### Own keys, mouse wheel and tuning knobs

Settings, Keyboard lists every key. Give any function that Ctrl+K knows a key of its own, also a macro, a mode or a value of the
transceiver, a digit of the frequency or push to talk, which sends as long as the key is down. If the key belongs to something else,
the app asks first. The list can be saved as a file and brought to another computer.

The wheel tunes by the step you chose, or by a step for each kind of mode. Shift makes it twice as far and Ctrl (Cmd on a Mac) five
times, and it can turn the other way round. Click the upper or lower half of a digit to change it and hold it to go on; then the
arrow keys change this digit and go to the next one.

Settings, Knobs and pads uses a Griffin PowerMate, Contour ShuttleXpress or ShuttlePro, FlexControl, or any MIDI controller. Press
**Learn**, turn or press something on it, and choose what it does. On Linux a wheel on USB needs
a rule before your user may read it. Put this line into `/etc/udev/rules.d/60-knobs.rules` and plug the wheel in again; MIDI needs none:

```
KERNEL=="hidraw*", ATTRS{idVendor}=="077d|0b33|05f3", TAG+="uaccess"
```

### Control by Claude and other assistants (MCP)

Settings, Control by other programs, Control through MCP starts a [Model Context Protocol](https://modelcontextprotocol.io) server at
`http://127.0.0.1:7373/mcp`; `--mcp` does the same for one run and `--mcp=PORT` on another port. It is off by default.
In this folder Claude Code finds it by itself (`.mcp.json`), elsewhere:

```bash
claude mcp add --transport http perfect-sdr http://127.0.0.1:7373/mcp
```

An assistant can read the state, update the app, scan bands, use radios, receivers, screens, switches and options, search and change the logbook and the memories, find and run every function that Ctrl+K knows, look at and send SSTV pictures, find those in sound files, look at pictures of weather satellites, read and send digital modes and APRS, read, call and answer in FT8 and FT4, measure and record the sound of
each side, measure and identify signals, and take pictures of the window (only on Linux). For everything else it can click and type in the window.
Without a password any program on this computer can connect while it is on. With an **MCP password** they have to send it, and
**Add to Claude Code** copies a command that does. No web page can connect, and no other computer unless you allow it: enter its
address, or that of your home network, such as `192.168.1.0/24`, under **Computers that may connect**, and choose a password with
at least 12 letters. **New password** makes a good one up and copies it. Only private networks are accepted, because nothing is encrypted on the way:

```bash
claude mcp add --transport http perfect-sdr http://192.168.1.10:7373/mcp --header "Authorization: Bearer PASSWORD"
```

The microphone can only be switched on by hand, in the app.

| Action | How |
|---|---|
| Find any function, setting, band or memory | Ctrl+K (Cmd+K on a Mac), then type a part of its name. Also takes a frequency, or a value such as `volume 40` |
| Menu bar on a Mac | Everything common is also in the menus at the top of the screen, with the usual keys such as Cmd+, for the settings and Cmd+1 to Cmd+7 for the screens |
| Tune | Click in the spectrum or waterfall. The bright strip under the mouse shows how much would be heard |
| Move the receiver | Drag its channel in the spectrum or waterfall. At the edge of the picture the band comes along |
| Step to the next channel | Mouse wheel over the spectrum, or the arrow keys |
| Listen to a signal you missed | Right mouse button on it in the waterfall, Listen from here |
| Go to the next spot on the band | Alt and the up or down arrow key; with Shift the next one that is new for your log |
| Go back and ahead in time | Left and right arrow keys, or drag the seconds beside the waterfall; Shift and the mouse wheel; End for the present |
| Enter a frequency | Type it in MHz, then Enter |
| Change one digit | Mouse wheel over the digit, or click its upper or lower half |
| Change the filter width | Drag an edge of the channel in the spectrum |
| Move along the band | Drag in the spectrum or waterfall beside the receiver, or switch on Navigator under View and drag the strip below the waterfall. The receiver keeps its frequency; further away than the radio receives at once it is silent, and a button leads back |
| Make weak signals brighter or darker | Floor and Contrast under View, or switch on Level scale there and drag the scale beside the waterfall |
| Make a box larger or smaller | Drag the border between two boxes; double-click it for the usual size |
| Divide spectrum and waterfall | Drag the frequency scale between them |
| Change the look | View on the Listen screen: colors, speed, style, persistence; Settings, Appearance: theme, 3D, smoothing, resolution |
| Change the QSL card | Open a preview in QSL cards. Drag what is on the card, pull its corner, or press the arrows. Ctrl+Z takes a step back |
| Measure a signal | More, Measure, then drag a box over it |
| Find out what a signal is | Right mouse button on it, What is this signal? |
| More | Right mouse button in the spectrum |
| Mark a frequency, next mark, mark before | Ctrl+F7, Ctrl+F5, Ctrl+F6 |
| Next receiver, mute, stop, log a contact | Ctrl+Tab, M, Space, Ctrl+L |
| Reach every button without a mouse | Tab and Shift+Tab, then Space or Enter; see [Keyboard and screen readers](#keyboard-and-screen-readers) |
| Make room for the waterfall | Receiver, Transmit and Log at the upper right of the Listen screen open and close the parts beside it |
| Record how you would sound | Ctrl+Enter (Cmd+Enter on a Mac) on the Listen screen, also while you type a contact. Again or Escape stops |
| Change the language | Settings, Language |
| Explain a control | Settings, Help, Show info buttons |
| See the version | Settings, About, or `perfect-sdr --version` |
| Update the app | The button in the menu when there is a new version, or Settings, About |

## Structure

| Crate | Contents |
|---|---|
| `crates/dsp` | Filters, demodulators, modulators, Morse code, gain control, noise reduction, spectrum, SSTV decoder, pictures of weather satellites, FT8 and FT4, kinds of signals, beacon and siren of QO-100. Pure computation |
| `crates/orbit` | Positions, passes and Doppler shift of satellites, sun and moon. Pure computation |
| `crates/dde` | Gives data to old Windows programs by DDE |
| `crates/propagation` | Shortwave conditions: beacons, reception reports, sun and magnetic field. Pure computation |
| `crates/cluster` | Who is on the air where: DX cluster over telnet, answers of POTA, WWFF, HamQTH and PSK Reporter, filters and alarms |
| `crates/notify` | Tells about an alarm: e-mail, voice, sounds, lights on USB and messages in the network |
| `crates/source` | Receivers, behind the traits `SampleStream` and `Control`. `rtl_usb`, `airspy`, `airspyhf` and `hackrf` on USB, `sdrplay` and `soapy` through installed libraries, `rtl_tcp`, `spyserver`, `kiwi`, `hermes` and `tci` for the network |
| `crates/engine` | Connection, tuning, scanning, audio output, the microphone, recordings, test transmissions and the threads. Everything an interface needs |
| `crates/rig` | Transceivers: serial, network, rigctld, flrig, OmniRig. Each model is a file in `src/radios` |
| `crates/remote` | The encrypted connection between the app and a remote station, and how stations are found in the network |
| `crates/tailnet` | The user's own Tailscale or Headscale network, for reaching a remote station from everywhere |
| `crates/rotor` | Turns an antenna: 16 kinds of controllers and programs, the best way through a pass, and servers for other programs |
| `crates/knob` | Tuning knobs, jog wheels and MIDI controllers |
| `crates/handheld` | Reads and writes the memory of handheld radios, keeps backups, and makes channels for satellites |
| `crates/knob` | Tuning knobs, jog wheels and MIDI controllers: finding them, and what is turned and pressed |
| `crates/entity` | Countries, zones and distances, 25 awards as files, what was worked before, and the answers of HamQTH and QRZ.com. Pure computation |
| `crates/logbook` | Contacts, how they are kept on the disk, and ADIF files |
| `crates/upload` | Sends contacts to online logbooks and fetches confirmations |
| `crates/sync` | Copies those files between devices: a shared folder, WebDAV, Google Drive |
| `apps/desktop` | The app for computers, the iPad and the iPhone: the GPUI interface and the settings file |
| `apps/station` | The program beside the radio of a remote station, without a window |
| `crates/android` | The part of GPUI for Android: window, touches, keys, clipboard |
| `apps/ios` | What only the iPad and the iPhone need: how the app is built, signed and installed there |
| `apps/android` | How the app is built for Android phones and tablets, an early version |

The radio receives 2.4 MHz at once if the network carries it (about 5 MB/s), else 1.92 or 0.96 MHz. When the connection was
good for half a minute it tries more again, and less often each time that fails. Bandwidth under the three dots of a
radio sets a fixed width.

One `Engine` is one radio. Several can run at the same time, each with its own receiver, and one `AudioOutput` plays them
together. The desktop app connects up to four, for example `perfect-sdr usb radio.local:1234`, and remembers
address, frequency, mode and volume of each. Of several receivers on one radio, only the one that was chosen or tuned last has
sound. The engine can look for SSTV pictures on another channel than the one that is heard.

Every screen has a receiver of its own and works with that one and its radio; a screen on which nobody chose goes along with
Receive. `choice.rs` keeps the choices, and `receiver_choice` in `ribbon.rs` shows them in the windows of the parts, `radio_button` in `tablet.rs` beside the name of
each screen. A new screen or tool starts from `receiver()` or `current()`, says which radio it uses if it goes on
with one by itself, as the scan does, and never takes "the first" or "the last" one. What runs in the background names its
screen with `At::On`, because another one may be open.

The desktop app has one full screen per job: Receive, Scan, Satellites, Propagation, SSTV, Digital, Weather, Logbook, QSL cards, DX spots, Awards, Handhelds; the transmitter and the log are parts of Receive (`tablet/beside.rs`). The screens are in the menu at
the left with Recordings, Search and Settings, and the radios keep playing when the screen changes. In `apps/desktop/src`, `station.rs` holds the state and what the controls
do. `screen.rs` draws the window. `tablet.rs` and the files in `tablet` lay out the screens for the computer and the iPad: both have the
same menu, `desk.rs` and `desk_screens.rs` hold what only a computer has, and `tight`, `wide` and `letters` in `theme.rs` make sizes smaller for
a mouse. `phone.rs` and `phone` do it for the iPhone. The parts themselves come from `controls.rs`, `satellites.rs`,
`propagation.rs`, `logbook.rs`, `scan.rs`, `sstv.rs`, `rewind.rs`, `transmit.rs`, `panels.rs` and `dialogs.rs`, with the public radios from `shared.rs` and the movable borders from `borders.rs`. `scope.rs` is the spectrum with its waterfall, `measure.rs` the box to measure in it, `draw.rs` holds the drawing tools
and the world map, and `sample.rs` makes up signals. `update.rs` replaces the app with a newer version. `orbit.rs` knows the satellites and
their passes, `qo100.rs` follows the beacon of QO-100 and knows its band plan (`assets/qo100-band-plan.txt`), `talk.rs` draws its screen, `passes.rs` records passes and reminds of them, `schedule.rs` records at chosen times, and `orbit_data.rs` loads and keeps their orbits; `propagation_data.rs` does the same for shortwave conditions. `cluster.rs` and the folder beside it collect the DX spots, filter them, ring the alarms and draw the band maps, `scope/spots.rs` their names on the waterfall. `windows.rs` gives parts their own
windows. `records.rs` keeps contacts and memories, `keep.rs` the controls, `card.rs` reads the designs of QSL cards in `cards` and draws them, `cards.rs` shows and changes them, `tablet/card_editor.rs` is their editor, and `print.rs` puts them on pages. `awards.rs` counts awards and tells what a contact would be worth, `lookup.rs` asks the callbook. `layouts.rs` keeps arrangements of the window by name. `themes.rs` reads the themes in `themes`, and drawing code asks it for colors by what they are for. `mcp.rs` is the server for other programs and `commands.rs` what they can do; a test there checks that every
switch and option is known. `search.rs` is the search of Ctrl+K. `words.rs` translates every text in the moment it is shown. `search.rs` asks `ribbon.rs`, the settings and the lists in
`commands.rs` what there is, so new buttons made with `pictures` or `choices` and new settings are found without further
work. `ribbon.rs` draws nothing in the main window; it is the list of functions by screen. An entry with its own click handler uses `does` instead of `act` for that.

`crates` holds what all apps share and knows nothing about the interface. `apps` holds one folder per app.

Receive without an interface, into a WAV file:

```bash
cargo run --release -p perfect-sdr-engine --example record -- radio.local:1234 100.0 wfm 10 out.wav
```

## Test

```bash
cargo test --release --workspace
```

The tests need no receiver: small servers in the tests play the parts of `rtl_tcp`, SpyServer, KiwiSDR, Hermes Lite 2 and TCI.

After adding or updating a library, check that its license fits:

```bash
python3 scripts/check_licenses.py
```

## Known limits

- Mono only, no RDS.
- 0.5 to 1766 MHz with an RTL-SDR v3, 24 to 1766 MHz with most others. The RTL-SDR Blog V4 is not supported on shortwave.
- When signals are identified, weak AM can look like a bare carrier, and weak data is often only recognized as data. Signals of sample radios cannot be identified.
- When you rewind, a satellite that moves fast is heard with the Doppler shift of now, so it can be a little off the frequency. Sample radios have no past.
- Levels of a real radio are relative to its full scale (dB, not dBm), and the S-meter is not calibrated.
- The frequencies of the eleven satellites named above are part of the app and can be out of date.
- How LEILA's siren on QO-100 sounds exactly is not published: the app listens for any two tones that take turns evenly.
- Only the screen of QO-100 shows the frequencies of the satellite. The spectrum of the other screens shows those that arrive at the
  radio, around 740 MHz, and is not moved by the drift.
- The band plan is a rough one for Europe (IARU region 1). It does not say what you are allowed to use.
- On some networks a connection can be slow for as long as it lasts. The app notices within a second and connects again,
  up to five times in a row; if that does not help it says how much of the signal arrives.

## Contributing

Bug reports, tests with real radios and code are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md). Please report security problems
privately, see [SECURITY.md](SECURITY.md).

## License

[Mozilla Public License 2.0](LICENSE). Changes to these files stay open, and the app can be offered in the App Store.

The fonts are in `apps/desktop/assets/fonts`, each with its license beside it: Roboto, Ultra and Special Elite under the Apache License 2.0; Saira,
Saira Condensed, Work Sans, Bowlby One, Old Standard, Bebas Neue and Limelight under the SIL Open Font License 1.1.
The world map `apps/desktop/assets/land.txt` with `antarctica.txt` comes from [Natural Earth](https://www.naturalearthdata.com) (public domain)
through world-atlas, see `land.LICENSE.txt` beside it. The finer map in the settings, `atlas.txt`, comes from Natural Earth
directly, see `atlas.LICENSE.txt`. The address search there asks [Photon](https://photon.komoot.io) with data of
[OpenStreetMap](https://www.openstreetmap.org/copyright) (ODbL), which also has the pictures of the streets.
The photo on one of the QSL cards is by NASA/JPL-Caltech, see [cards/README.md](cards/README.md).

`vendor` has changed copies of two parts of GPUI, Apache License 2.0; `CHANGES.md` in each folder says what and why.

Libraries that are only available under the GPL, LGPL or AGPL are not used, because their terms conflict with those of the
App Store. This includes `librtlsdr`, so `crates/source/src/rtl_usb` is a driver of its own on top of `nusb` (MIT or Apache-2.0).
The files `chip.rs` and `r82xx.rs` are adapted from [rtlsdr-nusb](https://github.com/bastibl/rtlsdr-nusb), which is based
on [webrtlsdr](https://github.com/jtarrio/webrtlsdr) and Google's Radio Receiver, and stay under the
[Apache License 2.0](LICENSES/Apache-2.0.txt). `fc0012.rs` was written for this project. Drivers with a permissive license
whose own text says that they are ported from or match `librtlsdr` were not used.
