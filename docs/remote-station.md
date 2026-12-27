# Remote station

Use a radio that is somewhere else: a small computer beside it runs `perfect-sdr-station`, a program without a window.
It receives there and sends the sound and the waterfall to Perfect SDR on a computer, tablet or phone. The app tunes the
radio, and everything else works as with a stick on USB: the logbook, recordings of the sound, Morse code, SSTV.

`rtl_tcp` sends the whole signal of the radio, about 5 MB in a second, and has no password. A remote station sends 15 to
300 kB in a second, encrypted.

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

The file with the settings explains itself. The radio is one of these:

- A receiver on USB. It starts with the first RTL-SDR stick; `perfect-sdr-station --sticks` shows what to write for others,
  such as a HackRF or an Airspy.
- A radio on the network there, through `rtl_tcp` or a SpyServer.
- A **transceiver**. Its frequency and mode go through rigctld or the network port of an Icom, as in the app. Its sound
  comes in through a sound card, such as the one behind the USB socket of the transceiver.
  `perfect-sdr-station --sounds` shows what to write into the file. The waterfall is made from the sound, so it is as wide
  as the filter of the transceiver.

Update inside the app does not update this program: replace it with the one from the new download. One app is served at a time. When a second one connects with the password, it takes over, and the first one is told.

### Start it with the computer

On Linux with systemd, put this into `~/.config/systemd/user/perfect-sdr-station.service`, with the path of the program:

```ini
[Unit]
Description=Remote station of Perfect SDR

[Service]
ExecStart=/usr/bin/perfect-sdr-station
Restart=always
RestartSec=10

[Install]
WantedBy=default.target
```

```bash
systemctl --user enable --now perfect-sdr-station
loginctl enable-linger          # also when nobody is logged in
journalctl --user -u perfect-sdr-station
```

## In the app

**Remote station** is in Settings, Radios, on the start page, in the list of radios on a phone, and in the search. Stations
in the same network are listed by their name. Otherwise type the address, such as `192.168.1.20` or `shack.local`, with
`:port` if it is not 7388. The password is asked for once and stays on this device, in `accounts.json`.

Remote station data says how much is sent:

| | Sound | Waterfall | In a second |
|---|---|---|---|
| Low | Good for speech and Morse code | Coarse, 8 times a second | about 15 kB |
| Normal | Good | 12 times a second | about 40 kB |
| High | Not compressed | Fine, 25 times a second | up to 300 kB |

Assistants connect a station with the tool `radio` and find those in the network with `remote_stations`.

## From outside

Inside one network nothing has to be set up. From outside, use a VPN. Then the station is not visible to the internet:

- **A VPN in the router.** Many routers have WireGuard built in. Add the phone or laptop there, switch the VPN on when you
  are away, and use the same address as at home.
- **A VPN between the devices**, such as [Tailscale](https://tailscale.com) or [NetBird](https://netbird.io). It works without
  any change to the router, also behind a mobile network. Install it on both sides and use the address it gives to
  the computer beside the radio.

Without a VPN, forward one TCP port of the router to port 7388 of the computer. The password and the encryption are made
for that, but every program that can be reached from the internet is a risk, so a VPN is the better way.

Stations are only listed in the same network. Through a VPN, type the address.

## Password and encryption

- The password is never sent, also not in a scrambled form. Both sides prove with SPAKE2 that they know it, and get a new
  key from that for each connection. Who listens to the connection cannot try passwords on it later.
- Everything after that is encrypted with ChaCha20-Poly1305. Changed, repeated or missing parts end the connection.
- After five wrong passwords in a minute an address has to wait.
- The station makes a password of its own at the first start. One you choose needs at least 10 characters.
- A new password in `station.toml` counts after a restart of the program.

## When the connection breaks

Both sides notice within five seconds and the app connects again by itself. If the network is too slow, old sound and
pictures are left out, so that what you hear does not lag behind. Choose Low then.

## Limits

- It receives only. The transceiver is never made to transmit.
- One receiver on each station.
- The raw signal stays at the station: only the sound can be recorded, and scanning, rewinding and measuring see only
  what is sent.
- An iPhone or iPad does not list the stations in its network. Type the address there.
