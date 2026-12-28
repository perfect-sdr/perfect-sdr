# A radio server on a Raspberry Pi or a mini PC

A small computer at home receives and records all day, without a screen. Your phone, tablet and other computers use its radio, at home and from
outside. Take the same computer along, plug in a screen and a mouse, and it is a complete radio with waterfall.

## What you need

- A Raspberry Pi 4 or 5 with a 64-bit system, or a mini PC with Debian or Ubuntu. Raspberry Pi OS Lite, which has no desktop, is fine.
- A receiver on USB. Several work at the same time, each with its own band.
- The power supply that belongs to the computer. A receiver takes its power from there too.
- For many recordings a disk on USB. Raw signals take about 10 MB in a second at 2.4 MHz, sound far less.

## Set it up

The app guides you: open **Stations**, **Add a station**, say which computer is beside the radio and how the radio is connected to it. It shows what to do there, with the line to run.
On a Raspberry Pi or a PC with Debian or Ubuntu that line does the first two of these steps:

1. Download the package from the [releases](https://github.com/perfect-sdr/perfect-sdr/releases): the file that ends with
   `linux-aarch64.deb` for a Raspberry Pi, or `linux-x86_64.deb` for a mini PC. Install it with `sudo apt install ./` and its name.
2. Plug in the receiver and run

   ```bash
   sudo perfect-sdr-station --install
   ```

   Write down the password it shows. From now on the station starts with the computer.
3. In Perfect SDR on your phone or computer, open **Stations**, choose the station from the list and type the password. If it is
   not there, type the address of the computer.

Everything else is done in the app.

## Change its settings

Open **Stations** in the menu and choose the station:

- **Name of the station**.
- **Receivers:** switch on what the station is to use of all that is plugged in, and leave out what another program needs, such as a receiver for
  aircraft. One of the network is added by its address, such as `sdr://192.168.1.20:5555`.
- **Tailscale** reaches the station from everywhere, without opening a port. After the restart, press **Sign in**.
- **Save and restart**. The station says no while it records.

There you also let [other people](remote-station.md#let-others-use-it) in and [update](remote-station.md#keep-it-up-to-date) the station.

## Let everybody listen

The station can have a [page for everybody](public-page.md), like a WebSDR. Visitors listen in their browser, without a password and without an app.

## Record

Open **Recordings** and choose the station instead of this device. It records frequencies at once or by a plan, and satellites when they pass,
also while no app is connected. You choose the disk, how much space it may take, and what happens when that is full. All of it is in
[Recording at the station](remote-station.md#recording-at-the-station).

## Take it outside

Unplug it after **Shut down**, and outside plug in a screen, a mouse and a power bank. The app opens by itself and uses the radio
of the same computer. Because nothing goes over a network, rewinding, scanning, measuring and recording the raw signal work as with a radio of its own.
The station goes on with its recordings meanwhile. [Plug in a screen](remote-station.md#plug-in-a-screen) says what happens with a desktop
and without one.

- **Internet is not needed.** Listening, decoding and the logbook work without it. The orbits of satellites are kept from the last time.
- **The clock:** a Raspberry Pi without a battery for its clock does not know the time without internet. Plans wait then, and the app says so. FT8 and
  satellite passes need the right time too. The hotspot of a phone is enough to set it, for a minute.
- **Wi-Fi without a desktop:** add the hotspot of your phone at home with `sudo nmtui`, and the computer finds it outside by itself.
- **Power:** when a Raspberry Pi gets too little, the app and the list of what the station has written down say so. A radio that vanishes now and then is mostly that.
  Use a power bank with at least 3 A, for a Raspberry Pi 5 rather 5 A, and a short cable.

## If something is wrong

| What | Where to look |
|---|---|
| The password is lost | `perfect-sdr-station --password` |
| Is it running, and what does it say | `systemctl status perfect-sdr-station`, `journalctl -u perfect-sdr-station`, or Stations, Journal in the app |
| The receiver is not there | `perfect-sdr-station --sticks` shows all on USB. Another program may use it |
| The sound breaks off | Wi-Fi can stand still for up to a second. Connect the station to the router with a cable, or switch off the power saving of its Wi-Fi: `sudo nmcli connection modify "NAME" 802-11-wireless.powersave 2`, with a name from `nmcli connection show`, then restart. The app keeps more sound in reserve by itself after the first gaps |
| No app on the screen | Run `sudo perfect-sdr-station --install` again. It says what is missing |
| The settings by hand | `~/.config/perfect-sdr/station.toml`, then `sudo systemctl restart perfect-sdr-station` |
| Get rid of it | `sudo perfect-sdr-station --uninstall`. Settings and recordings stay |
