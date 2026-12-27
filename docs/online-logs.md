# Online logs

The app sends contacts to online logbooks and fetches which of them were confirmed there. Set them up in Settings, Online logs. You
can use several at the same time, and each of your own callsigns has its own access.

| Service | What it needs | Sends | Corrects later changes | Fetches |
|---|---|---|---|---|
| [LoTW](https://lotw.arrl.org) | The program TQSL with your certificate; for confirmations the name and password of the website | On computers | Sends the contact again | Confirmations |
| [eQSL](https://www.eqsl.cc) | Password, and the QTH nickname if you have several places there | Yes | Sends the contact again | Cards in the inbox |
| [QRZ](https://logbook.qrz.com) | API key of the logbook, which needs a subscription | Yes | Yes | Confirmations |
| [Club Log](https://clublog.org) | API key from its settings | Yes | Yes | Matches with the logs of others |
| [HRDLog](https://www.hrdlog.net) | Upload code | Yes | Yes | No |
| Wavelog, Cloudlog | Address of your server, API key and station ID | Yes | Only another call, time, band or mode, as a second contact | Confirmations, only from Wavelog |
| [HamQTH](https://www.hamqth.com) | API key | Yes | Yes | No |

## What is sent, and when

- Nothing, until you switch on "Send new contacts" for a service or press "Send all".
- With the switch, contacts that you make from then on go out within seconds, to LoTW at most every ten minutes. Those from
  before wait for "Send all". Confirmations are fetched once a day with the other switch, or when you press "Fetch now".
- The services get the callsigns, time, band, frequency, mode, reports, locators, satellite, power, and references such as those of
  contests, islands and summits. Names, addresses, comments and notes stay on your device. Only your own Wavelog gets everything.
- For a contact through a satellite the band you sent on has to be in the contact.

## Without a connection, and after errors

There is no list of what waits: a contact waits as long as it has no note that it was sent. So nothing is lost if the app is
closed or the connection is gone, and your other devices know it too.

- Without a connection the app tries again after 1, 2, 5, 15 minutes and then every hour, or when the service says.
- If a service refuses the access, the app stops completely until you change it or press "Try again". Club Log and others lock out
  programs that keep asking.
- If a service does not want a single contact, the others go on. The page says why, and the contact is tried again after you
  have corrected it.

## What is noted in a contact

These are the usual fields of ADIF, so other programs understand them:

| Service | Sent | Confirmed |
|---|---|---|
| LoTW | `LOTW_QSL_SENT`, `LOTW_QSLSDATE` | `LOTW_QSL_RCVD`, `LOTW_QSLRDATE` |
| eQSL | `EQSL_QSL_SENT`, `EQSL_QSLSDATE` | `EQSL_QSL_RCVD`, `EQSL_QSLRDATE` |
| QRZ | `QRZCOM_QSO_UPLOAD_STATUS`, `…_DATE` | `QRZCOM_QSO_DOWNLOAD_STATUS`, `…_DATE` |
| Club Log | `CLUBLOG_QSO_UPLOAD_STATUS`, `…_DATE` | `APP_PERFECTSDR_CLUBLOG_MATCH`, `…_DATE` |
| HRDLog, HamQTH | `HRDLOG_…`, `HAMQTH_QSO_UPLOAD_STATUS`, `…_DATE` | |
| Wavelog | `APP_PERFECTSDR_WAVELOG_STATUS`, `…_DATE` | The fields of LoTW, eQSL and paper cards |

`APP_PERFECTSDR_ONLINE_…` keeps what exactly was sent, so that the app notices a later correction. A contact with the state `N` or `I`
is not sent, except that `N` means nothing for LoTW and eQSL. An empty locator and, from LoTW, the country, zones, state and
island are filled in from the confirmation. What you have written stays.

A confirmation belongs to a contact if callsign, band and kind of mode are the same and the times differ by no more than 30
minutes.

## Where the passwords are

In `online-logs.json`, see [storage.md](storage.md), which only you can read and which is never copied to other devices. They
go only to the service they belong to, always encrypted; a Wavelog without `https://` is allowed only in your own network.

## Where the protocols come from

- LoTW: [command line of TQSL](https://lotw.arrl.org/lotw-help/cmdline/),
  [queries](https://lotw.arrl.org/lotw-help/developer-query-qsos-qsls/)
- eQSL: [ImportADIF](https://www.eqsl.cc/qslcard/ImportADIF.txt), [DownloadInBox](https://www.eqsl.cc/qslcard/DownloadInBox.txt)
- QRZ: [Logbook API](https://www.qrz.com/docs/logbook/QRZLogbookAPI.html)
- Club Log: REST API in its [help pages](https://clublog.org)
- HRDLog: [description](http://www.iw1qlh.net/projects/hrdlog/HRDLognet_3.pdf)
- Wavelog: [API](https://docs.wavelog.org/developer/api/); HamQTH: [for developers](https://www.hamqth.com/developers.php)
