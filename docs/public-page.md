# A page for everybody

With a [remote station](remote-station.md) you can open a radio to the public: whoever visits the page listens in the browser, each on a
frequency of their own, without an app and without a password. It needs only `perfect-sdr-station` and a receiver. An old PC, a mini PC or a
Raspberry Pi is enough.

The page is off until you switch it on. If you have a WebSDR or an OpenWebRX already, the station can [take over its settings](move-from-websdr.md).

## Switch it on

In the app: open **Stations** in the menu, choose your station, then **Public page**. The page has a screen of its own. At the top stands whether it is
on, who can reach it, its addresses, how many listen, and whatever needs your attention. At the left are its parts, each with a line that says what is set now:

| Part | What is there |
|---|---|
| **Now** | who listens, whom you blocked, a line for all visitors, what they wrote to you, the numbers of the last days |
| **Bands** | what visitors hear: every band of every receiver, with all its settings |
| **Permissions and limits** | what may be heard, how many listen and for how long, what the page offers |
| **What the page shows** | callsign, antenna, text, logo, color, with a small picture of the page beside it |
| **Internet address** | the way from your home network to a name with encryption, step by step |
| **Events and members** | nets and kept places |
| **Other sites** | websites that may show your receiver, other stations on your page |

Open **Bands**, press **Add a band** and choose one or several, write below **What the page shows** what visitors should know, then press **Switch on**.
What you change counts after **Save and restart**; the bar at the bottom says which parts are not saved yet.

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
[the station itself](remote-station.md#an-open-port). Whoever knows the address of the page then also knows the internet address of your home, unless
you [hide it](#hide-the-address-of-your-home).
The port of the page and that of the app are separate: the page can be public while the station itself stays inside.

## A name on the internet

Most homes get a new internet address now and then, and nobody can remember it anyway. The station can keep a name at the address of your home (DDNS), so
the page is always at the same place. Your router may do this already. Then choose **No service** and only write down the name.

1. Get a name. [DuckDNS](https://www.duckdns.org/) and [deSEC](https://desec.io/) give you one for free. With
   [Cloudflare](https://dash.cloudflare.com/) you use a domain of your own.
2. Copy the token that the service shows. At Cloudflare make an API token that may only edit the DNS of this one domain (**Zone, DNS, Edit**).
3. In the app, below **Public page**, **Address on the internet**: choose the service, write name and token, press **Save and restart**. Below it stands where the name leads, or what is wrong.

Without the app it is a section in `station.toml`:

```toml
[public.domain]
name = "q0abc.duckdns.org"
service = "duckdns"
token = "…"
certificate = true
outside = 443
```

| Setting | Meaning | Usual |
|---|---|---|
| `name` | the name on the internet | |
| `service` | `"duckdns"`, `"desec"`, `"cloudflare"`, `"dyndns2"` for most others such as No-IP, or `"none"` | `"none"` |
| `token` | the secret of the service, with `dyndns2` your password there | |
| `user`, `server` | only for `dyndns2`, for example `"dynupdate.no-ip.com"` | |
| `ipv4`, `ipv6` | which addresses the name gets | only IPv4 |
| `certificate` | encryption, see below | `false` |
| `hidden` | only for Cloudflare, see below | `false` |
| `outside` | the port at the router, if it is another one than `port` | the same |

The token stays in the settings of the station. The app never gets it back, and neither do other programs. The station asks Cloudflare's 1.1.1.1 every five
minutes which address your home has, and tells the service only when it is a new one, and once a day.

If your provider gives you no IPv4 address of your own (DS-Lite, CGNAT), no port can be opened for IPv4. Then use `ipv6 = true` and open the port for IPv6, which
reaches only visitors who have IPv6 too, or one of the ways [without an open port](#hide-the-address-of-your-home).

### Encryption

With **Encrypted page** (`certificate = true`) the station gets a certificate from [Let's Encrypt](https://letsencrypt.org/) and renews it by itself. With that you
accept [their terms](https://letsencrypt.org/repository/). The name then stands in public lists of certificates, as with every website.

- With DuckDNS, deSEC and Cloudflare nothing else is needed. The first certificate takes a few minutes.
- With other services and without one, Let's Encrypt looks at the page itself, always at port 80. So the router has to lead port 80 to port 7389 of the station, also later.
- Lead port 443 of the router to port 7389 and write `outside = 443`. The address is then only `https://q0abc.duckdns.org/`.

Encrypted and plain visitors use the same port. At home, `http://192.168.1.20:7389/` goes on working. If no certificate can be had, the station tries again after three hours, and
the page works without one meanwhile.

## Hide the address of your home

A name does not hide anything: everybody can ask where it leads. Your address says roughly where you live and who your provider is. To hide it, something else has to
stand in front of the page. These ways do that, each with an account of your own:

| Way | Open port | Needs | Good to know |
|---|---|---|---|
| Cloudflare in front | yes | your own domain at Cloudflare | **Hide my address** in the app |
| Cloudflare Tunnel | no | your own domain at Cloudflare | a program beside the station |
| Tailscale Funnel | no | an account at Tailscale | limited data, the address ends with `.ts.net` |
| A rented server | no | a server and some practice | you decide everything |

Who hides the address with Cloudflare or a rented server should not have it in old places: a name that led to your home before is still known to some.

**Cloudflare in front.** Choose Cloudflare in the app, switch on **Hide my address** and **Encrypted page**, and lead port 443 of the router to port 7389. At Cloudflare set **SSL/TLS** to
**Full (strict)**.

**Cloudflare Tunnel.** In the dashboard of Cloudflare: **Networking, Tunnels, Create a tunnel**. It shows a command for the computer of the station. Then add a **published application** with your
name and the service URL `http://localhost:7389`. In the app choose **No service**, because the tunnel looks after the name.

**Tailscale Funnel.** With [Tailscale](https://tailscale.com/docs/features/tailscale-funnel) installed on the computer of the station:

```sh
tailscale funnel --bg 7389
```

It shows the address of the page. MagicDNS, HTTPS and Funnel have to be allowed for your network, and the command says so if they are not.

**A rented server.** Let it reach the station through WireGuard or a tunnel of `ssh -R`, and put Caddy or nginx in front there. If it reaches the page from another address than the computer of the
station itself, write that address into `behind`.

All of them tell the station the real address of a visitor, so blocking and limits work as usual.

## What visitors can do

- See the waterfall of the whole band and look closer at a part of it, each as they like.
- Tune by a tap on the waterfall, by typing a frequency, with the arrow keys or with the mouse wheel over the frequency.
- Choose from the list **On the air now**. Who presses **Listen** without choosing begins on a strong signal, not in noise.
  A narrow signal that hardly ever pauses is left out, because it is mostly a disturbance from a power supply or a computer.
- Go back: **10 s back** plays again what was just said, on any frequency of the band, up to 30 seconds. The waterfall stays in the present.
- Read along: the station reads FT8 and FT4 in the band and shows each message with strength, country and distance. It also reads everybody who sends
  Morse code in 40 kHz of the band, and shows their text, speed and callsign, which then stands on the waterfall too.
- See which events are planned, go to their frequency with one press, and write to you if you [allow it](#what-visitors-write).
- LSB, USB, CW, AM, narrow and wide FM, the width of the filter, squelch, less noise, removing whistles and clicks.
- Record the sound as a WAV file on their own device. Frequency, mode, station and time are in the file.
- Keep frequencies, and copy a link that opens the same frequency and mode: `…/#f=7090&m=LSB`.

The page is in English, German and Turkish, and works on phones. It loads nothing from other servers, sets no cookies and
does not count visitors anywhere else. Choices are kept in the visitor's own browser.

## What visitors cannot do

They never move the band, other than between the bands you have named if you [let them choose](#bands-that-visitors-choose), never transmit, and see no recordings, no other radios and no names of the devices that use the station.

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

## On other websites

Clubs, schools and friends can show your station on their own pages. At the bottom of the page stands **Put it on your website**, and in the app the button **Widgets**: choose
what to show, look at the preview, and copy the code. `/widgets` behind the address of your page is the same.

| Widget | Shows | Needs your permission |
|---|---|---|
| Badge | name, bands and listeners in a small picture | no |
| Station card | antenna, bands, listeners and a button to your page | no |
| How lively the bands are | the signals in each band right now | no |
| Read messages | FT8, FT4 and Morse code as they arrive | no |
| Next event | the next [event](#events-and-kept-places) with the time until then | no |
| Map | whom the station hears in FT8 and FT4, and where it is night | no |
| Player | one frequency, such as a net, a repeater or a beacon, with a small waterfall | yes |
| Receiver | the whole page | yes |

The player and the receiver appear only on websites that you name. In the app write them into **Websites with the receiver**, such as `club.example 5, school.example`. In
`station.toml`:

```toml
[public.sites]
"club.example" = 5      # at most 5 listeners from there at the same time
"school.example" = 0    # no limit of its own
```

`"*"` is every website. A name also stands for the one with `www.` in front, but not for others below it. Everywhere else a link to your page stays in that place, also when the
station is off.

- Nobody takes a place before pressing **Listen**. Until then the widgets show a picture that is at most a minute old.
- **Read messages** and **Map** keep the radio running as long as somebody looks at them.
- Whoever starts a second player on the same page stops the first one.
- There you see through which website somebody listens.
- Colours, language and size follow the website or are chosen with the code. It sets no cookies there and loads nothing from others.
- A website with `https://` shows widgets only from a page that is [encrypted](#encryption) too.

The code is one link and one small script. Where scripts are not allowed, there is an `<iframe>` or, for the badge, only a picture.

## You and your visitors

The band stays where `[[public.band]]` puts it. The app can use the station at the same time and tunes inside of the band like everybody else. When it has to go
elsewhere, it takes the band over by itself and says so. Visitors are told that the owner uses the radio, and when the app is gone the band
goes back. A planned recording moves the band as well.

### A line for everybody

**Line for the visitors** puts a sentence at the top of the page, such as "Antenna work until 18:00". It appears at once for all who are there, without a restart, and stays
until you take it away.

### What visitors write

With **Messages to you**, or `messages = true`, the page has a form: name or callsign, how you can answer, and the message. You read and delete the messages on the same page. The station sends
no mail and answers nobody by itself. It keeps at most 200 messages in `station-visitors.json`, until you delete them, and takes at most three an hour from one address. Never do what a message asks for only because
it stands there: everybody can write one.

## Bands by time

One radio can show another band at night. Give it two entries of `[[public.band]]`, and `times` to one of them. The one without times is there otherwise:

```toml
[[public.band]]
name = "20 m"
center = 14185

[[public.band]]
name = "80 m"
center = 3655
times = ["sunset-sunrise"]
```

Visitors see when the next change comes, and shortly before it a notice. Who listens then is taken along to the new band.

| Times | Meaning |
|---|---|
| `"18:00-06:00"` | every day, also over midnight |
| `"Sun 09:00-10:30"`, `"Mon-Fri 8:00-16:00"` | on these days of the week |
| `"2027-01-03 09:00-10:30"` | once |
| `"sunset-sunrise"` | by the sun at the `locator` |

They are in the time of the station's computer. With `UTC` at the end they are in UTC. The page shows them to all in their own time.

### Bands that visitors choose

Instead of the clock, or together with it, visitors can change the band of a radio with a press on the band. In the app this is **Who changes the band**
below **Bands**, in the file one line in `[public]`:

```toml
choose = "alone"
```

| `choose` | Who changes the band |
|---|---|
| not there, or `"clock"` | only the clock |
| `"alone"` | somebody who is the only listener of that radio, so nobody takes the band away from others |
| `"most"` | more than half of those who listen to that radio; each address counts once, and a wish counts for five minutes |

A chosen band stays at least five minutes. When the clock changes the band, or nobody listens any more after those minutes, the radio is where the clock
wants it again. With `choose` several bands of one radio may be without times; the first of them is there when nobody has chosen.

## Events and kept places

A net, a class or a contest stands on the page with its next time, and visitors go to its frequency with one press. In the app it is under **Events and kept places**. In `station.toml`:

```toml
[[public.event]]
name = "Sunday net"
text = "Everybody is welcome"
times = ["Sun 09:00-10:30"]
frequency = 7090          # in kHz
mode = "LSB"
places = 5                # kept for those who come with the code
code = "choose-your-own"  # 8 to 64 letters, digits, - and _

[[public.members]]        # may come at any time
name = "Club members"
places = 3
code = "another-long-code"
```

Without `places` and `code` an event is only announced. With them the places are kept from ten minutes before the event until its end, for those who open the page with `?code=choose-your-own` behind the address. In
the app **Copy link** gives this link. If all other places are taken by then, the guest goes who has touched nothing for the longest time, and the page tells them why. Whoever has the link can pass it on, so change the code when it has gone too far.

## Several stations on one page

A club with receivers in several places, or friends, can show each other. **Other stations on the page** in the app takes their addresses. In `station.toml`:

```toml
[public]
color = "#4f9de0"                          # of buttons and links
donate = "https://club.example/support"    # "Support this station" on the page

[[public.station]]
link = "https://hill.example"

[[public.station]]
name = "Valley"                            # otherwise the name that it has itself
link = "https://valley.example:7389"
```

The page then has a list **More stations** with their bands, distance and free places. Those that have the frequency you listen to come first, with the strength of the signal there, so visitors find who hears
it best. One press goes there with the same frequency and mode.

**All on one page**, or `/stations` behind the address, shows all of them together:

- **One frequency, several stations:** press one station, then another. The frequency stays, so visitors hear at once who receives it best. The keys 1 to 9 do the same.
  **One station in each ear** plays two of them at once.
- **Map:** where the stations are, whom they read in FT8 and FT4, and where it is night.
- **Who is heard where:** each callsign with its strength at every station.

To be heard there too, the other station has to name yours in its own list, or in `[public.sites]`. Until then it is only a link. A page with `https://` cannot play a station without encryption.

Your station asks the others every 30 seconds while somebody looks, so visitors tell the others nothing before they go there. Pages of other programs can stand in the list too, but only as a link. The colour works for the widgets and the
badge as well. One that is too dark to be read is made lighter.

## Who listens, and who may not

Under **Public page**, **Listeners and messages** in the app you see who listens now: the frequency, the internet address and for how long. Below stand the visits, hours and data of today
and of the last 30 days, at which hours most is heard, and which frequencies, bands and websites. Behind Cloudflare it also shows the countries.
The station adds up only times, never whose they are. With `statistics = true` visitors see the hours and the frequencies too. Programs that control the app do the same with the tool `public_page`, but see only the beginning of the addresses.

- **Block for a day** closes the page for an address, and **For good** without an end. With IPv6 this means the whole home, not one device. **Let in again** takes it back.
- One address has at most 3 places, so that nobody takes all of them. `each` changes that.
- When all places are taken, new visitors wait. Whoever has touched nothing for an hour then gives the place away; while there is room, everybody may
  stay as long as they like. `idle` changes that.
- `minutes` limits how long one address can listen in a day. Usually there is no limit.

The addresses of visitors are only kept while they are there and until the end of the day, those of blocked ones in the file `station-visitors.json` beside the
settings. That file also has the messages of visitors until you delete them. The numbers of the days are kept for 60 days, without addresses.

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
| `decode` | what the station reads for all visitors: `"FT8"`, `"FT4"`, `"CW"` for Morse code, or `[]` for nothing | all three |
| `choose` | who of the visitors [changes the band](#bands-that-visitors-choose) of a radio with several: `"alone"` or `"most"` | only the clock |
| `rewind` | seconds that visitors can go back, up to 600, 0 switches it off | 30 |
| `statistics` | `true`: visitors see what was heard most in the last 30 days, and at which hours | `false` |
| `messages` | `true`: visitors can [write to you](#what-visitors-write) | `false` |
| `[[public.event]]`, `[[public.members]]` | [events and kept places](#events-and-kept-places) | none |
| `donate` | a link where visitors can give something for the station | none |
| `color` | of buttons and links, such as `"#4f9de0"` | yellow |
| `[[public.station]]` | [other stations on the page](#several-stations-on-one-page) | none |
| `logo` | a picture beside the settings (PNG, JPEG, WebP or GIF, at most 1 MB) | none |
| `[public.sites]` | [websites that may show the receiver](#on-other-websites) | none |
| `[public.domain]` | [a name on the internet](#a-name-on-the-internet) | none |
| `title`, `callsign`, `locator`, `antenna`, `radio`, `computer`, `text`, `link` | shown on the page if not empty; the title is otherwise the name of the station | |

In each `[[public.band]]`, one for each radio or [several by time](#bands-by-time):

| Setting | Meaning | Usual |
|---|---|---|
| `name` | shown on the page | the frequency |
| `radio` | as in the list `radio` at the top of the file | the first one |
| `center` | middle of the band in kHz | |
| `width` | what visitors see of it, at most 2400 kHz | 960 |
| `frequency`, `mode` | where a visitor begins | the middle |
| `times` | when it is there, if several bands [share a radio](#bands-by-time) | always |
| `gain` | in dB, or `"auto"` | `"auto"` |
| `correction_ppm` | how much too fast the clock of the radio runs | 0 |
| `antenna` | of this band, if it differs | |
| `first` | `true`: visitors who have not chosen begin in this band | the first one in the file |
| `meter` | what is added to the strength of signals to have it in dBm. The page then also shows S | dB of the receiver |

### Names of frequencies

A file `station-labels.txt` beside the settings puts names into the waterfall, for example of beacons, nets and repeaters. A tap on a name goes there. Each line has the frequency in kHz, the mode if you want, and the name:

```
14100cw International beacons
7090lsb Net of our club, Sundays 9:00
145500fm Calling
```

Changes are on the page within a minute, without a new start.

`http://…:7389/stations.json` has what is known of the other stations. `http://…:7389/station.json` has the same facts and the number of listeners, for your own programs. `http://…:7389/now.json` says what is on the air
in each band, and `http://…:7389/decodes.json` has the messages of the last hour and the Morse code of the last minute. All of them may be read by scripts of other websites.

## How much it needs

- **Upload:** up to about 80 kbit/s for each listener, and about 60 with the page in the background, where only the sound is sent. Wide FM has more high tones and needs up to 115. Ten listeners need about 1 Mbit/s.
- **Computer:** the waterfall and the first filter are made once for all. A listener with sound takes between 1 and 2 % of one core of a 2.8 GHz server
  processor, so 40 of them about half a core. Wide FM needs more. Listeners who hear the same frequency with the same
  settings share the work. Somebody who only looks costs nearly nothing.
- **Raspberry Pi:** a Raspberry Pi 4 with an RTL-SDR and a band of 2400 kHz needs about 70 % of one core for the first listener, and gets warm. Give it a heat sink or a
  fan before you open the page to the internet. A narrower band (`width`) is less work.
- **Memory:** going back needs 2 MB for each second of a band of 960 kHz, so 58 MB for the usual 30 seconds, only while somebody is there.
- **Reading FT8 and FT4:** once for all, only while somebody is there.
- **Reading Morse code:** the same, about 1 % of a processor core for each station that sends. A slow computer reads fewer of them, the strongest.
- A page that nobody listens to and nobody sees gives its place back after a minute.
