# Remote station

Use a radio that is somewhere else: a small computer beside it runs `perfect-sdr-station`, a program without a window.
It receives there and sends the sound and the waterfall to Perfect SDR on a computer, tablet or phone. The app tunes the
radio, and everything else works as with a stick on USB: the logbook, recordings of the sound, Morse code, SSTV. If the radio can
transmit, you can also [send with it](#transmitting), and with a rotator at the station you can [turn its antenna](#rotator).

`rtl_tcp` sends the whole signal of the radio, about 5 MB in a second, and has no password. A remote station sends 15 to
300 kB in a second, encrypted.

## The quick way: share the radio of the app

If Perfect SDR already runs on the computer beside the radio, nothing else is needed:

1. There, choose the receiver of the radio, open **My stations, From outside your home** and switch on **Share this radio**. The page shows the password.
2. For the way from outside, switch on Tailscale on the same page and sign in, see [below](#tailscale-built-in).
3. On the phone or the other computer, open Remote access, choose the station from the list and type the password once.

The app beside the radio does not play it while it is shared, because a radio serves one program at a time. When you switch sharing
off, it comes back. Sharing goes on after a start of the app. The computer has to stay awake. A computer
without a screen uses the program below.

A transceiver that is set up on the page Transceiver goes along with **Share the transceiver too**: the other devices hear it through the
sound card chosen there and have all of its controls. This app leaves it alone meanwhile. It can also be shared without any other radio.

## Beside the radio

`perfect-sdr-station` comes with every download for Linux, Mac and Windows. In the `.deb` and `.rpm` it is installed with
the app; in the archives it lies beside the app and needs nothing else. From the source:
`cargo build --release -p perfect-sdr-station`.

Start it once:

```
$ perfect-sdr-station
Settings: /home/me/.config/perfect-sdr/station.toml
Password: xxxx-xxxx-xxxx-xxxx
"Remote station" waits for Perfect SDR at port 7388
```

The file with the settings explains itself. A station can have several radios, and each is one of these:

- A receiver on USB. `radio = "all"`, as in a new file, uses every one, also those that are plugged in later.
  `perfect-sdr-station --sticks` shows their names, to choose some: `radio = ["usb:00000001", "localhost:1234"]`.
- A radio on the network there, through `rtl_tcp` or a SpyServer.
- A **transceiver**, with all the controls it has in the app beside the computer. `control` says how it is reached: `"cable"` for a USB or
  serial cable, `"network"` for one with its own network port or behind a serial server, `"icom"`, `"rigctld"`, `"flrig"`, or
  `"omnirig"` on Windows. `perfect-sdr-station --transceivers` lists the models and the serial ports of the computer. Files for
  radios that are not in the list go into the folder `radios` beside `station.toml`.
  Its sound comes in through a sound card, such as the one behind its USB socket, and `perfect-sdr-station --sounds` shows
  what to write into the file. The waterfall is made from the sound, so it is as wide as the filter of the transceiver.

For an IC-7300 on a USB cable:

```toml
[transceiver]
control = "cable"
model = "icom-ic-7300"
port = "/dev/ttyUSB0"
```

The app does not update this program along with itself. The owner does that [from the app](#keep-it-up-to-date), or replaces it with the one from the new
download.

### Several devices at once

Up to 16 devices use a radio at the same time. Each has its own frequency, mode and filter inside the band that the radio
receives, and does not hear what the others do. One of them moves the band: the first that has come. Another one that tunes
outside of the band is told who that is, and can take the band over by pressing the message, on the page Remote access,
or with "Take over the band" in the search. The first one is told. When the device that moves the band goes, the one that is there the longest
gets it.

Only one device transmits at a time. A transceiver receives one frequency, so all hear the same there. An app older than this
takes the band when it connects.

If the station has several radios, they stand below it on the page Remote access once it is connected, each with a button of its own.

### Recording at the station

The station records by itself, also while no app is connected. In the app, open **Recordings** and choose the station instead of this device:

- **Record what I hear** begins at once and goes on until you stop it, also when you close the app.
- **Plan a recording** begins at a time in UTC: once, daily or weekly. Several frequencies are recorded at once if one radio reaches them together.
- **Satellites** records every pass of the ones you choose, and follows their Doppler shift. The station loads the orbits by itself. It needs your grid locator, and leaves out passes lower than **Lowest pass** in the settings.
- **Only when somebody talks** leaves out silence. Each signal becomes a file of its own.
- Files are played, downloaded, deleted, or marked with a star, so that they are never deleted by themselves.
- Choose the disk, for example one on USB, and how much space recordings may take. When it is full, the station stops, or deletes the oldest ones.

A recording goes before moving the band: who tunes away while one runs is told about it, and can stop it. What did not work is listed below the files.

### Let others use it

As the owner, open **Stations** in the menu and choose your station. Its parts are **Overview**, **Receivers**, **People**, **Public page** and **Journal**:

- **People:** type a name and press Add. The person gets a code such as `Anna/xxxx-xxxx-xxxx-xxxx` and types it
  where the app asks for the password. Your own password stays with you.
- Everybody may listen, and tune inside the band that the radio receives. You choose for each person whether they may also **move the
  band** for all, use the **recordings**, and **transmit**. Transmitting still has to be [allowed at the station](#transmitting) after each start.
  A change counts at once, and a person who is removed is disconnected.
- **Welcome text:** everybody reads it who connects, such as which antenna is on it.
- **Public page:** whether it is on, who reaches it and who listens stands at the top, see [public page](public-page.md).
- **Receivers:** everything that is plugged in at the station stands there. Switch on what it is to use, or add one of its network by its address.
- **Name, receivers and Tailscale** count after **Save and restart**, which it refuses while it records.
- **Journal** has what the station has written down.

This needs version 0.61 or newer, here and at the station.

### Another device of yours, without the password

You have the station on your computer and now want it on your phone, and the password is not at hand:

1. Keep the app open on the device that is connected, with a radio of the station running. It has to be one that came in with the
   password of the station.
2. On the new device open **Stations**, choose the station or write its address, and press **Ask a connected device**. It
   shows a number of six digits.
3. The connected device asks you, with the name of the new device and the same number. Press **Allow** if the numbers are
   the same. If they differ, somebody else is asking: press **Do not allow**.

The new device is connected then and needs no password later. It got a code of its own and stands under **People** with
the name of its system, such as `iPhone or iPad`. It may listen, move the band, record and transmit like you;
transmitting still has to be [allowed at the station](#transmitting). Managing the station stays with the password.
Remove it under People and its code is worth nothing any more.

A question waits two minutes, three devices can wait at the same time, and an address that asks more than five times in a
minute has to wait. Devices that came in with a code of their own are not asked, and neither is a visitor of the public
page. Both the station and the apps need a version that knows this; an older station says so.

### Keep it up to date

In **Overview**, **Update** has the station install the newest version and start again. While a
recording runs, or begins in a few minutes, it says so and does nothing. The station only asks GitHub for new versions while you look at this page.

If the station came as a `.deb`, only the administrator may replace it. `sudo perfect-sdr-station --install` sets up a small service for that, which
takes nothing but the newest version of this project. With an `.rpm`, load and install the new package at the station yourself.

### Start it with the computer

One command does it on Linux, macOS and Windows, and shows the password:

```bash
sudo perfect-sdr-station --install      # Linux
perfect-sdr-station --install           # macOS and Windows, begins after you sign in
```

Add `--tailscale` for the way from outside, or `--config FILE` for other settings. On Linux it is a service of systemd that
runs as you, also when nobody is signed in, and `journalctl -u perfect-sdr-station` shows what it says. `--uninstall` undoes it and
leaves settings and recordings alone. `perfect-sdr-station --password` shows the password again.

### Plug in a screen

The same computer is also a complete Perfect SDR. Take it along, plug in a screen and a mouse, and the app opens by itself and is
connected to the station. The station goes on recording meanwhile.

- **Without a desktop**, such as Raspberry Pi OS Lite: the app fills the screen. `--install` sets up the small program
  [cage](https://github.com/cage-kiosk/cage) for that. Nobody is asked for a password, so whoever plugs in a screen can use the app. **Shut down** in its
  menu switches the computer off. Unplug the screen, and the app ends.
- **With a desktop**: the app opens after you have signed in.

`--install --no-screen` leaves this out. `perfect-sdr --at-station` starts the app the same way by hand.

### Let everybody listen in a browser

The station can also have a [page for everybody](public-page.md), like a WebSDR: visitors listen in the browser without a password. It is off
until you switch it on.

## In the app

**My stations** shows your stations as cards. Its button **From outside your home** opens the page Remote access, which the start page
and the search lead to as well: the four ways from outside with their steps, and the switch that makes this computer a station. A phone has this page in its settings. A radio that is somewhere
else has ", remote" behind its name everywhere in the app. Stations in the same network are listed by their name, also on the start page and beside the radios. The app asks each address of the network, so a firewall such as ufw needs no rule for it. On a computer it also asks the devices of the Tailscale or NetBird that runs beside the app. Otherwise type the address, such as `192.168.1.20` or `shack.local`, with
`:port` if it is not 7388. The password is asked for once and stays on this device, in `accounts.json`.

If the station has a transceiver, its controls appear in the app as soon as it is connected: buttons, sliders, meters, the second
frequency, split, commands and macros, as with one beside the computer. The station on the page Remote access has a line that opens
them. Whoever moves the band of the radio also uses its controls; the others see them. If a transceiver beside your computer
is in use already, it stays, and Remote station under Transceiver connection changes over.

Below the name of a connected station stands how well the line carries: how long the way there and back takes, and how much goes
through it in a second.

To use a station on another device too, press the copy button beside it. The line it copies has the address and the password in it:
paste it into the field for the address there, and send it only to yourself.

Remote station data says how much is sent, and also how often the controls are read, from twice to twelve times a second:

| | Sound | Waterfall | In a second |
|---|---|---|---|
| Low | Good for speech and Morse code | Coarse, 8 times a second | about 15 kB |
| Normal | Good | 12 times a second | about 40 kB |
| High | Not compressed | Fine, 25 times a second | up to 300 kB |

Assistants connect a station with the tool `radio`, find them with `remote_stations`, and begin the sign-in at Tailscale with it.
The page has to be opened by you.

## From outside

Inside one network nothing has to be set up. There are four ways to the station from elsewhere. In all of them the
connection is encrypted between the app and the station, so nobody on the way can listen.

### Tailscale, built in

The easiest one. It needs an account at [Tailscale](https://tailscale.com), which is free for personal use, and nothing else:
no other app, no open port, no change to the router. It also works behind a mobile network. The account is yours, and
Perfect SDR runs no server of its own for it.

1. Beside the radio, start the station once with `perfect-sdr-station --tailscale`. It prints the address of a page. Open that page
   on any device and sign in. From then on the station does this by itself, also when it is started without the option.
2. In the app, open Remote access, choose Tailscale and press Sign in. The page opens in the browser. Sign in with the same
   account.
3. The station is in the list as "Through Tailscale". Choose it and type its password.

The app and the station only become devices of your account. The rest of the computer or phone does not use Tailscale through
them, and the other devices of your account reach nothing but the station's port. Tailscale asks for a new sign-in after
180 days; for the station you can switch that off in the list of machines, under Disable key expiry. Sign out forgets the access on a
device. In the account it stays in the list until you remove it there.

The first connection takes a few seconds. Mostly the data then goes through the relays of Tailscale, which is enough for sound and
waterfall.

### Headscale, a server of your own

[Headscale](https://headscale.net) does the same without the company. Type its address, which begins with `https://`, in Remote
access under Own server, and write it into `station.toml`:

```toml
tailscale = true
tailscale_server = "https://headscale.example.org"
tailscale_key = ""      # a pre-auth key, if you do not want to open a page
```

The page it shows contains the command that lets the device in. A certificate of your own counts if the system trusts it.

### NetBird, or any other VPN

[NetBird](https://netbird.io), with an account there or a server of your own, cannot be built into the app: it only exists as a program in
another language. Its own app does the same in a few steps:

1. Install NetBird on the computer beside the radio and run `netbird up`. Sign in on the page it shows.
2. Install NetBird on the phone or laptop and sign in with the same account.
3. In the app, open Remote access and type the name or the address that NetBird gives to the computer beside the radio, such as
   `raspberrypi.netbird.cloud` or `100.92.10.3`.

The app of Tailscale, ZeroTier and WireGuard work the same way. Many routers have WireGuard built in: add the phone there, switch
it on when you are away, and use the same address as at home.

### An open port

Forward one TCP port of the router to port 7388 of the computer beside the radio, and type the public name or address of your
network, with `:port` if it is not 7388. The password and the encryption are made for that, but every program that can be
reached from the internet is a risk, so the other ways are better. Behind a mobile network, and with some providers, it is not
possible at all.

## On a Raspberry Pi

A Raspberry Pi 4 or 5 or a mini PC is enough, and it need not have a screen. [A radio server on a Raspberry Pi or a mini PC](home-server.md)
shows it step by step, also what to know when you take it outside.

## Password and encryption

- The password is never sent, also not in a scrambled form. Both sides prove with SPAKE2 that they know it, and get a new
  key from that for each connection. Who listens to the connection cannot try passwords on it later.
- Everything after that is encrypted with ChaCha20-Poly1305. Changed, repeated or missing parts end the connection.
- After five wrong passwords in a minute an address has to wait.
- A device that asks to be let in has no password, so it and the station make their keys without one, and both show six
  digits made from those keys. Somebody in between would have other keys with each side, and the digits would differ. The
  device commits to its part before it sees the part of the station, so nobody can try until the digits fit.
- The station makes a password of its own at the first start. One you choose needs at least 10 characters.
- A new password in `station.toml` counts after a restart of the program.

## Transmitting

A Pluto, a HackRF or a transceiver at the station also sends what you say, type or start in the app: voice, Morse code, FT8, SSTV and
the other digital modes. Two people have to agree, or you twice:

1. **At the station**, by hand and again after each start: `perfect-sdr-station --transmitting on`, in a second terminal or
   over SSH while the station runs, or the switch **Other devices may transmit** below Share this radio. It cannot be switched on from the app
   that uses the station, and not by an assistant.
2. **In the app**, the switch Send on the air, as with a radio on this device.

`perfect-sdr-station --transmitting off` or the same switch ends it at once, also in the middle of a word.

The station takes the power off by itself when the app says nothing for a little more than a second, when the connection ends, and after the longest time you set in the app, at most ten minutes. The station does not wait for the network to
notice that it is broken. Even so, a program can hang and a computer can fail: do not leave a strong transmitter
without another way to switch it off, such as a plug you can reach by phone. In many countries the license has rules for
stations that nobody sits at.

For a transceiver:

- Morse code goes as text to its own keyer, so it needs a transceiver that has one.
- For voice and digital modes, `send_sound` in `station.toml` is the sound card that leads to the transceiver;
  `perfect-sdr-station --sounds` shows the names. `send_volume_db` makes it louder or quieter. Set it so that the ALC hardly moves.
- It is keyed through its control connection and sends where it receives. Its power is one of its controls.
- Controls that make it transmit by themselves, such as its tuner, need the same permission at the station, and end after 20 seconds.

## Rotator

The app shows where the antenna at the station points, and turns it through the same encrypted connection. The controller of the
rotator only has to be reachable from the station, by its serial port or in the network there.

**With the program beside the radio**, write the rotator into `station.toml`:

```toml
[rotator]
type = "Yaesu GS-232"       # called as in the app
address = "/dev/ttyUSB0"    # a serial port such as "COM3", or "host:port"
left = 0
right = 450
elevation = true
lowest = 0
highest = 90
parking = "180 0"
others_may_turn = true
```

| Setting | |
|---|---|
| `type` | `Yaesu GS-232`, `Yaesu GS-232, no answers`, `EasyComm 1`, `EasyComm 2`, `EasyComm 3, SatNOGS`, `SPID Rot2Prog, MD-01`, `SPID Rot1Prog`, `Hy-Gain DCU-1, Rotor-EZ`, `Green Heron RT-20, RT-21`, `M2 RC2800PX`, `M2 RC2800PRKX2SU`, `Prosistel D, CBOX`, `Radant AZ, AZV`, `Yaesu transceiver`, `Hamlib` or `PstRotator`. The last two are programs that have to run |
| `address` | Empty is this computer for Hamlib and PstRotator |
| `speed` | Of the serial port. 0 is the usual one of the type |
| `name` | How the rotator is called in the app. Empty is the type |
| `left`, `right` | Its ends in degrees: 0 and 360, 0 and 450 for an overlap, or -180 and 180 for a stop in the south. It is never turned beyond them |
| `elevation`, `lowest`, `highest` | Whether it can also raise the antenna, and between which degrees |
| `offset`, `elevation_offset` | What the controller says is so many degrees less than the real direction and elevation |
| `parking` | Direction, and elevation behind it. Empty is the place that is set in the controller |
| `others_may_turn` | Without `true` those who use the station only see where the antenna points |

**With Share this radio**, the rotator that is connected to the app beside the radio goes along. The switch **Other devices may turn
the antenna** below it lets others turn it. It is off again after each start.

Somebody may stand at the mast, so think of that before you allow it:

- Nothing turns by itself, neither at the start of the station nor when a connection comes back. Only an order from the app
  that uses the station does it.
- When the connection breaks during a turn, the antenna goes on to the place it was sent to and stops there. Orders that did
  not arrive are forgotten. A satellite is not followed any further until the app is back.
- When you switch Other devices may turn the antenna off, a turn that somebody else has begun stops at once.
- The station keeps its connection to the rotator as long as it runs, so another program needs `rotctld` or PstRotator in between to use the
  same controller.

## When the connection breaks

Both sides notice within five seconds and the app connects again by itself. If the network is too slow, old sound and
pictures are left out, so that what you hear does not lag behind. Choose Low then.

## Limits

- A transceiver sends on the frequency it receives on, without split.
- The raw signal stays at the station: only the sound can be recorded, and scanning, rewinding and measuring see only
  what is sent. The app that opens [on a screen at the station](#plug-in-a-screen) gets all of it.
- An iPhone, an iPad and a Mac ask once whether the app may look around in the network. Without that, type the address.
