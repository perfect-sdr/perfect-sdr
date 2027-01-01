# Microsoft Store

The Windows download from GitHub has no signature that Windows trusts, so Windows warns before its first start. An app
from the Microsoft Store is signed by Microsoft, for free, and installs without a warning. The Store wants a package
(`.msix`) for that, which is made here. What Partner Center asks for is written down below, so that nobody has to think
of it twice.

- [`AppxManifest.xml`](AppxManifest.xml) describes the package: both programs, the logos, and what the app may do.
- [`assets`](assets) are the logos, drawn by [`build_icons.py`](../../apps/desktop/assets/icon/build_icons.py).
- [`pack.ps1`](pack.ps1) makes the package from the Windows download. Its first lines say how to start it.
- [`store/en-US`](store/en-US) has the texts for the listing.

## What is different in the package

- **New versions come from the Store.** The app does not ask GitHub and never puts a new version in its own place; the
  settings say so. The same goes for `perfect-sdr-station`.
- **Settings, logbook and recordings stay in `%APPDATA%\perfect-sdr`**, the same folder the download from GitHub uses,
  see [storage](../../docs/storage.md). Who has used the download finds everything again, both can be used in turn,
  and removing the app deletes nothing. Windows would otherwise keep new files of a package in a copy of its own and
  delete that with the app; the manifest switches this off for files.
- **`perfect-sdr` and `perfect-sdr-station` work in a terminal**, with all their options, as names that Windows adds
  for the package. Programs that start the app have to use that name: the folder of the package itself is closed to them.
  The Store takes only one app in a package, so both names start the app, which starts the station when it is called
  by that name. `perfect-sdr --station` does the same.
- **The version has another number.** A package wants four numbers, the Store refuses a first one of 0 and keeps the
  last one for itself. So 0.109.2 is 1.109.2.0 in the Store, and 1.0.0 will be 2.0.0.0. The app itself shows its own.
- Radios on USB still need the WinUSB driver, as with the download.

The download from GitHub is not installed, it is a folder. Windows cannot know of it, so somebody who takes the app from
the Store should delete that folder by hand. Both use the same settings, so nothing is lost either way.

## The file to upload

Each release builds the package in the job "Pack for the Microsoft Store" of
[`build.yml`](../../.github/workflows/build.yml). It first makes a package that names nobody, signs it with a
certificate made for that run, installs it on the runner and checks that both programs start from it, that the app
leaves new versions to the Store, and that the settings are in the real folder and stay after removing the app. Then it
makes the package for the Store, which is not signed: the Store replaces every signature with its own. That one is not
a download. It stays with the run as the artifact `windows-store` for 90 days. On GitHub open Actions, the run
"Release" of that version, and download `windows-store` at its end. The `.msix` in the zip goes into Partner Center.

The name and the publisher in that package are the ones Partner Center shows on the page "Product identity" of the
app. They stand in the step "Pack with the name the Store knows" of `build.yml`; they are not secret, every installed
package shows them. Partner Center refuses a package in which one of them differs by a single character.

## Once, in this order

Everything is done in a browser. No computer with Windows is needed.

1. Open a developer account at <https://storedeveloper.microsoft.com>: "Get started for free", "Individual developer",
   with a personal Microsoft account. It is free only when started at this address. Microsoft checks an identity
   document and a selfie, taken with a phone.
2. In [Partner Center](https://aka.ms/submitwindowsapp) choose "New product", "MSIX or PWA app", and reserve the name
   `Perfect SDR`. A reserved name is lost if nothing is submitted within three months.
3. Put the three values of "Product identity" into `build.yml`. The next release has the artifact `windows-store`.
4. Start a submission and fill in its pages with the answers below. Upload the `.msix` under Packages. Partner Center
   checks the name, the publisher and the version at once.
5. Submit it for certification. Because of the two restricted capabilities a person looks at the first submission,
   which can take some days. Updates usually do not need that approval again.
6. For each later version: a new submission with the new `.msix` and "What's new in this version".

Microsoft has an API for submissions. It is not used yet: the first submission has to be made by hand anyway.

## Answers for the submission

**Pricing and availability:** free, all markets, visible in the Store. No trial, no sale.

**Properties:**

- Category: Utilities + tools.
- Privacy policy: <https://perfect-sdr.github.io/privacy.html>. The question whether the app collects personal
  information is answered with yes while error reports can be switched on, as for the other stores.
- Website: <https://perfect-sdr.github.io>. Support: <https://github.com/perfect-sdr/perfect-sdr/issues>.
- System requirements: none are required. Recommended hardware is in [`hardware.txt`](store/en-US/hardware.txt).

**Age ratings:** a utility. No violence, no sexual content, no gambling, nothing to buy. One answer needs care: with a
DX cluster switched on, users can send short public messages (spots) to other radio amateurs, so the question whether
users can interact is answered with yes.

**Packages:** the `.msix` from `windows-store`. Device family: Windows 10/11 Desktop only.

**Store listing:** the package names English, German and Turkish, so Partner Center asks for a listing in each. The
same files are in [`de-DE`](store/de-DE) and [`tr-TR`](store/tr-TR). A language without a listing can be removed there
under "Add/remove languages"; the app keeps it.

| File | Field | Limit |
|---|---|---|
| [`description.txt`](store/en-US/description.txt) | Description | 10,000 characters, no links |
| [`short_description.txt`](store/en-US/short_description.txt) | Short description | best under 270 characters |
| [`features.txt`](store/en-US/features.txt) | Product features, one line each | 20 features of 200 characters |
| [`search_terms.txt`](store/en-US/search_terms.txt) | Search terms, one line each | 7 terms of 30 characters, 21 words in all |
| [`hardware.txt`](store/en-US/hardware.txt) | Additional system requirements, recommended hardware | 11 items of 200 characters |

Screenshots: at least one, better four, as PNG with 1366 x 768 pixels or more. The desktop pictures in
[`docs/screens`](../../docs/screens) fit as they are: `desktop-receive.png`, `desktop-satellites.png`,
`desktop-logbook.png`, `desktop-sstv.png`. Use only the sample radios and a made-up callsign and place for new ones.
The Store takes the logos from the package. Copyright: the name of the developer account; the license is the Mozilla
Public License 2.0.

**Submission options:**

- Notes for certification: [`certification_notes.txt`](store/en-US/certification_notes.txt).
- Restricted capabilities: [`restricted_capabilities.txt`](store/en-US/restricted_capabilities.txt) has the reason for
  each of the two. If Microsoft does not approve `unvirtualizedResources`, remove it and the line
  `desktop6:FileSystemWriteVirtualization` from the manifest: the app then works the same, but Windows keeps new files
  in a copy that belongs to the package, and the trial in `pack.ps1` has to expect the settings there.
