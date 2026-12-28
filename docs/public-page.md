# A page for everybody

With a [remote station](remote-station.md) you can open a radio to the public: whoever visits the page listens in the browser, each on a
frequency of their own, without an app and without a password. It needs only `perfect-sdr-station` and a receiver. An old PC, a mini PC or a
Raspberry Pi is enough.

The page is off until you switch it on.

## Switch it on

In the app: open **Settings, Remote access**, press **Manage** beside your station, then **Public page**. Choose a band, write what visitors should
know about your station, and press **Save and restart**. The address of the page stands there afterwards.

Without the app: add this to the end of `station.toml` and start the station again. Newer files already have the lines, with a `#` in front.

```toml
[public]
callsign = "Q0ABC"
locator = "JO62"
antenna = "Dipole, 10 m above the ground"
radio = "RTL-SDR V3"
computer = "An old office PC"
text = "On the roof of the club."

[[public.band]]
name = "40 m"
center = 7100          # middle of the band in kHz
frequency = 7090       # where a visitor begins
mode = "LSB"
```

The station prints the address of the page, `http://localhost:7389/`. From other devices in the same network it is the address of the computer with
`:7389`, for example `http://192.168.1.20:7389/`.

For people outside of your network, forward one TCP port of the router to port 7389 of this computer, as for
[the station itself](remote-station.md#an-open-port). Whoever knows the address of the page then also knows the internet address of your home.
The port of the page and that of the app are separate: the page can be public while the station itself stays inside.

## What visitors can do

- See the waterfall of the whole band and look closer at a part of it, each as they like.
- Tune by a tap on the waterfall, by typing a frequency, with the arrow keys or with the mouse wheel over the frequency.
- Choose from the list **On the air now**. Who presses **Listen** without choosing begins on a strong signal, not in noise.
- LSB, USB, CW, AM, narrow and wide FM, the width of the filter, squelch, less noise, removing whistles and clicks.
- Record the sound as a WAV file on their own device. Frequency, mode, station and time are in the file.
- Keep frequencies, and copy a link that opens the same frequency and mode: `…/#f=7090&m=LSB`.

The page is in English, German and Turkish, and works on phones. It loads nothing from other servers, sets no cookies and
does not count visitors anywhere else. Choices are kept in the visitor's own browser.

## What visitors cannot do

They never move the band, never transmit, and see no recordings, no other radios and no names of the devices that use the station.

They hear only what is **open**. Without a word from you these are the amateur bands of Europe, Africa and the Middle East. The rest of the band has
neither sound nor picture. `open` changes that:

```toml
open = ["amateur", "broadcast"]
```

| Word | Opens |
|---|---|
| `"amateur"` | amateur bands of ITU region 1 |
| `"amateur americas"` | region 2 |
| `"amateur asia-pacific"` | region 3 |
| `"broadcast"` | radio stations for the public, long wave to FM |
| `"cb"` | citizens band |
| `"7000-7200"` | this range in kHz |

In many countries it is forbidden to listen to services that are not meant for everybody, or to pass on what they say. You answer for what
you open.

## You and your visitors

The band stays where `[[public.band]]` puts it. The app can use the station at the same time and tunes inside of the band like everybody else. When it has to go
elsewhere, it offers to take the band over. Visitors are told that the owner uses the radio, and when the app is gone the band
goes back. A planned recording moves the band as well.

## Who listens, and who may not

Under **Manage** in the app you see who listens now: the frequency, the internet address and for how long. Below stand the visits, hours and data of today
and of the last 30 days. Programs that control the app do the same with the tool `public_page`, but see only the beginning of the addresses.

- **Block for a day** closes the page for an address, and **For good** without an end. With IPv6 this means the whole home, not one device. **Let in again** takes it back.
- One address has at most 3 places, so that nobody takes all of them. `each` changes that.
- When all places are taken, new visitors wait. Whoever has touched nothing for an hour then gives the place away; while there is room, everybody may
  stay as long as they like. `idle` changes that.
- `minutes` limits how long one address can listen in a day. Usually there is no limit.

The addresses of visitors are only kept while they are there and until the end of the day, those of blocked ones in the file `station-visitors.json` beside the
settings. The numbers of the days are kept for 60 days, without addresses.

If a program such as nginx or Caddy stands in front of the page on another computer, write its address into `behind`, for example `behind = ["192.168.1.5"]`.
Then the page takes the visitor's address from the last entry of `X-Forwarded-For`. For programs on the same computer it does so by itself.

## Settings

In `[public]`:

| Setting | Meaning | Usual |
|---|---|---|
| `port`, `listen` | where the page is | 7389, every network |
| `on` | `false` switches it off and keeps the rest | `true` |
| `listeners` | most people at the same time | 10 |
| `each` | most of them from one address | 3 |
| `minutes` | most listening from one address in a day, 0 is no limit | 0 |
| `idle` | minutes without a touch, after which a place goes to others when all are taken | 60 |
| `behind` | programs on other computers that stand in front of the page | none |
| `open` | what they may hear | `["amateur"]` |
| `title`, `callsign`, `locator`, `antenna`, `radio`, `computer`, `text`, `link` | shown on the page if not empty; the title is otherwise the name of the station | |

In each `[[public.band]]`, one for each radio:

| Setting | Meaning | Usual |
|---|---|---|
| `name` | shown on the page | the frequency |
| `radio` | as in the list `radio` at the top of the file | the first one |
| `center` | middle of the band in kHz | |
| `width` | 960, 1920 or 2400 kHz | 960 |
| `frequency`, `mode` | where a visitor begins | the middle |
| `gain` | in dB, or `"auto"` | `"auto"` |
| `correction_ppm` | how much too fast the clock of the radio runs | 0 |
| `antenna` | of this band, if it differs | |

`http://…:7389/station.json` has the same facts and the number of listeners, for your own programs.

## How much it needs

- **Upload:** up to about 80 kbit/s for each listener, and about 60 with the page in the background, where only the sound is sent. Ten listeners need less than 1 Mbit/s.
- **Computer:** the waterfall is made once for all. A listener with sound takes about 4 to 5 % of one core of a 2.8 GHz server
  processor with a band of 960 kHz, and more with a wider one. Somebody who only looks costs nearly nothing.
- A page that nobody listens to and nobody sees gives its place back after a minute.
