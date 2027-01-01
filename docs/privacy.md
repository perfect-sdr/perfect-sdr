# Privacy policy of Perfect SDR

Valid from 27 December 2026, for the app on all systems.

**The developer of Perfect SDR collects no data about you.** There is no account, no advertising, no tracking and no usage
statistics. Only if you switch it on, the app sends reports of errors and crashes, which do not say who you are.

## What stays on your device

Your callsign, your place, the logbook, memories, settings, recordings, pictures, the error log and the error reports are files
on your device. You can delete them at any time. On an iPhone or iPad they are removed with the app, except for what you have copied elsewhere.

- **Microphone:** used only while you speak into the transmitter. The sound goes into a recording on your device, or to your radio if you switched on sending on the air.
- **Local network:** used to reach the radios, transceivers and network drives that you enter or choose.

## What the app loads from the internet

These services see the network address of your device, as with every connection, and the name and version of the app. The app
tells them neither your callsign nor your place, except for what you look for on the map in the settings, as described below,
and your own account of a callbook, which gets each callsign that is looked up.

| Service | What for | When |
|---|---|---|
| [CelesTrak](https://celestrak.org) and [SatNOGS DB](https://db.satnogs.org) | Orbits of satellites; the list of all satellites with their frequencies | Once a day, or as chosen in Settings, Orbits of satellites; the list once a week when the Satellites screen is used on a computer, or the list of all satellites is opened on a phone or tablet |
| [AMSAT](https://orbdata.amsat.org) and other addresses, only if you add them under Settings, Orbits of satellites | Whole lists of orbits | Together with the other orbits, not again within two hours, with AMSAT ten |
| [NOAA](https://www.swpc.noaa.gov) and [wspr.live](https://wspr.live) | Space weather and reception reports | The numbers of the sun and the magnetic field from NOAA every half hour; the rest on the Propagation screen, the reports also when "Band opens" is on. Can be set to by hand in Settings, Propagation |
| [GitHub](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) | New versions. Not on iPhone and iPad, and not in the app from the Microsoft Store | After the start and every six hours; can be switched off in Settings, About |
| [HamQTH](https://www.hamqth.com/privacy) or [QRZ.com](https://www.qrz.com/page/privacy.html) | Name and place behind a callsign | Only with your key or account in Settings, Callbook: when you look up a callsign or log a contact |
| [Tailscale](https://tailscale.com/privacy-policy) | Reaching your remote station from everywhere | Only when you switch it on for remote stations: it learns the name of the device and when it is connected. What you hear passes encrypted. A Headscale server of your own takes its place |
| [Country Files](https://www.country-files.com), [IOTA](https://www.iota-world.org), [POTA](https://pota.app), [SOTA](https://www.sota.org.uk) and [WWFF](https://wwff.co) | Countries of callsigns; names of islands, parks and summits | Only when you press the button for it |

Links in the app open in your browser. There the rules of the page you visit apply.

The address search in Settings, Callsign and place, and in the setup at the first start, sends the address you type to
[Photon](https://photon.komoot.io), a service of komoot in Germany, when you press Find. The app neither keeps it nor writes it
into the error log. The map there is on your device
until you make it so large that it shows streets. Those pictures come from [OpenStreetMap](https://www.openstreetmap.org), run by the
[OpenStreetMap Foundation](https://osmfoundation.org/wiki/Privacy_Policy), which sees what part of the map you look at. The
pictures stay on your device for about a week. If you type the grid locator, neither of them is asked.

## What you can switch on

All of this is off until you set it up.

- **Error reports** go to the developer once you switch on "Send error reports" in Settings, Error log. They are used only to find
  and fix errors.
  - A report has the error, where in the source code it happened, the time, the version of the app, the system and the kind of
    processor. There is no name or number for you or your device in it, and the app takes out callsigns, places, names, files and
    addresses. [More about it](errors.md).
  - Until you switch it on, reports are only kept on your device. Then those are sent too. "Show reports" shows every word of
    them, before and after they are sent, and can delete them from your device.
  - The reports are stored by [Sentry](https://sentry.io/privacy/) (Functional Software, Inc.) for the developer in Germany,
    and deleted after 30 days. Sentry sees the network address of your device, as with every connection, but is asked not to
    store it.
  - To stop, switch it off again. Because the reports do not say whose they are, the developer cannot find yours among them.
- **DX spots** come from the services you switch on. A **DX cluster** gets your callsign to sign in; others on it can see that you are
  connected, and everybody sees the spots you send. [PSK Reporter](https://pskreporter.info) gets the first four letters of your
  grid locator for "Heard around me", or your callsign for "Who hears me", every five minutes. [Parks on the Air](https://pota.app)
  is asked every two minutes and gets neither. To stop, switch them off on the DX spots screen.
- **Reports to PSK Reporter** tell [pskreporter.info](https://pskreporter.info), a public site of Philip Gladstone in the USA, which
  stations you hear in FT8 and FT4, and with a second switch those whose text you read in other digital modes and in Morse code. It gets
  your callsign, your grid locator, the name and version of the app, and for each station the callsign, grid locator, frequency, mode,
  strength and time. Everybody can see that on its map. To stop, switch off "Report to PSK Reporter" on the Digital screen, under Quick
  contacts in the menu of the list, and "Report text modes to PSK Reporter" in Settings > Digital modes; what was sent stays there.
- **Sync** copies the logbook, memories and some settings, with your callsign and place among them, to a folder, a server of your
  own, iCloud Drive or Google Drive, whichever you choose. Nothing of it goes to the developer. [What is copied](sync.md). To stop,
  choose "This device" in Settings, Sync, and delete the files where they were kept.
- **Online logs**: LoTW, eQSL, QRZ, Club Log, HRDLog, HamQTH or a Wavelog server of your own get your contacts with the callsign and
  locator of the other station and yours, once you have entered your access and switched sending on or pressed "Send all". Names,
  addresses and notes about others go only to your own Wavelog. The rules of the service apply to what is there. [What is sent](online-logs.md).
- **Radios and transceivers** in your network get the commands to tune them, and a transceiver also the user name and password
  you have entered for it.

The file of the error log only leaves your device if you send it to somebody.

## Children

The app collects no data that says who somebody is, and so none about children.

## Questions and changes

Ask through the [issues of the project](https://github.com/perfect-sdr/perfect-sdr/issues). They are public, so do not write anything
private there. Changes to this policy are on this page, and its
[history](https://github.com/perfect-sdr/perfect-sdr/commits/main/docs/privacy.md) shows every earlier version.
