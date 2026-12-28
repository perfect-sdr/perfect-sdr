# Moving in from WebSDR or OpenWebRX

You run a WebSDR or an OpenWebRX and want to show your radios with Perfect SDR instead. The station reads your old settings and makes its
[page for everybody](public-page.md) of them. The computer, the antenna, the receivers and the address of your page stay. Nothing of the old program is changed, so you can go back at
any time.

## Step by step

1. **Install the station beside the old program.** It needs a 64-bit computer. How it goes on a mini PC or a Raspberry Pi is in [a radio server at home](home-server.md). Do not start it yet,
   the old program still holds the radios.
2. **Look what can come along.** Nothing is changed by that:

   ```sh
   perfect-sdr-station --import
   ```

   It looks for WebSDR in the home folders and for OpenWebRX in `/var/lib/openwebrx`. If yours is somewhere else, name the folder or the file:

   ```sh
   perfect-sdr-station --import /srv/radio/websdr/websdr.cfg
   ```

   It shows the bands, the radios and the texts it has found, and below **Good to know** what cannot come along.
3. **Take it over.** The same again with `--save`:

   ```sh
   perfect-sdr-station --import --save
   ```

   It writes the settings into `station.toml` with the page still off. What was in the file before is beside it in `station.toml.before-import`.
4. **Stop the old program**, and take care that it does not start with the computer any more. Leave `rtl_tcp` running if your WebSDR uses it: the station takes the place of WebSDR there. A program that
   writes a pipe also goes on.
5. **Switch the page on.** Write `on = true` below `[public]` in `station.toml` and start the station with `perfect-sdr-station`. If it works, `sudo perfect-sdr-station --install` starts it with the computer from then on.
6. **Look at the page** as a visitor does. Compare a few signals, and listen for a while.

To go back, stop the station and start the old program again.

In the app it is the same without a command line: **Settings, Remote access, Manage, Move in from WebSDR or OpenWebRX**. There the station has to run already, and the old program may go on until the last step.

## What comes along

| | WebSDR | OpenWebRX |
|---|---|---|
| Settings | `websdr.cfg` | `settings.json` |
| Bands with middle, width and antenna | yes | the first profile of each radio |
| Where visitors begin | `initial` | `start_freq`, `start_mod` |
| RTL-SDR through `rtl_tcp` | yes, with `ppm` | yes |
| Receivers on USB | | RTL-SDR, Airspy, Airspy HF+, HackRF, SDRplay |
| Receivers on the network | | Hermes Lite 2, Pluto |
| Sound cards with I and Q | with the ALSA name, `$hw:1,0` | FiFi SDR |
| Pipes of other programs | yes | |
| One channel from zero (`noniq`), swapped channels (`swapiq`) | yes | |
| Converters | `progfreq` | `lfo_offset` |
| Most visitors, idle time, port | yes | most visitors |
| Description, locator, logo | yes | yes |
| Name on the internet | `hostname` | |
| Names of frequencies | `stationinfo.txt` | `bookmarks.json` |

Links with a frequency in them look different: `#f=7090&m=LSB`. The address of the page itself stays the same, if WebSDR had a port of 1024 or higher. A page at port 80 belongs to the administrator of the computer. Then lead port 80 of the
router to port 7389 of the station.

## What does not

- Pages you have designed yourself, the chat and the logbook of WebSDR, and the decoders and the map of OpenWebRX.
- The place in the list of websdr.org, which is only for WebSDR.
- Several profiles for one receiver. Each receiver has one band for visitors, and every visitor hears it at the same time.
- Bands that are not open to visitors. Usually only the amateur bands are, see [what visitors may hear](public-page.md#what-visitors-cannot-do). Write what you want into `open` below `[public]` and take the settings over again.
- The S meter. WebSDR and Perfect SDR count differently. Listen to a signal whose strength in dBm you know, and write the difference between that and what the page shows as `meter` into the band. The page then shows S and dBm.
- `delay`, `equalize`, `balance`, `hpf` and OSS sound cards.
- Computers with 32 bits.

## Radios by hand

Older radios can also be written into `station.toml` without WebSDR. In `radio` they look like this:

| Radio | Address |
|---|---|
| Sound card with I and Q, the middle at 7050 kHz | `iq:hw:1,0?center=7050&rate=96000` |
| The same with swapped channels | `iq:hw:1,0?center=7050&rate=96000&swap` |
| Sound card with one channel that begins at zero, for very long waves | `iq:hw:1,0?center=0&rate=96000&mono` |
| Pipe that another program fills with 16-bit I and Q | `iq:/tmp/radio?center=3650&rate=192000` |
| Any radio behind a converter that adds 125 MHz | `shift:125000:usb:00000001` |
| Any radio behind a converter for 10 GHz that takes 9750 MHz away | `shift:-9750000:usb:00000001` |

Sound cards need the program `arecord`, which is in the package `alsa-utils`. `arecord -l` shows their numbers. These radios cannot be tuned, they stay where their crystal or their program has put them.
