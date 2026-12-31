# Google Play

What the Play Console asks for, so that nobody has to think of it twice. The texts are in [`en-US`](en-US); they follow
the ones for the App Store in [`apps/ios/store`](../../ios/store), without what the Android version cannot do yet. Read
them against the app once more before each upload.

| File | Field in the Play Console | Limit |
|---|---|---|
| [`title.txt`](en-US/title.txt) | App name | 30 characters |
| [`short_description.txt`](en-US/short_description.txt) | Short description | 80 characters |
| [`full_description.txt`](en-US/full_description.txt) | Full description | 4000 characters |

Pictures: the icon with 512 x 512 pixels, a feature graphic with 1024 x 500, at least two pictures of a phone and of a
tablet with 7 and with 10 inches. Use only the sample radios and a made-up callsign and place.

## The file to upload

Google Play takes no APK for a new app, only a bundle (`.aab`). Each release builds and signs one:
[`android.yml`](../../../.github/workflows/android.yml) keeps it with its run as the artifact `android-play` for 90 days. On
GitHub open Actions, the run "Release" of that version, and download `android-play` at its end. The file in the zip goes
into the Play Console.

By hand: `BUNDLETOOL=bundletool-all.jar apps/android/build.sh release`, then `apps/android/build.sh sign IN OUT`.

## The key

Google Play signs what users install with a key that Google keeps ("Play app signing"); the key of this project only
proves that an upload is ours. At the first upload the Play Console asks which key Google shall use:

- **A key that Google makes** (what the Play Console suggests). An app from Google Play and an APK from GitHub then
  have different signatures: who changes from one to the other has to remove the app first, which deletes its data on
  the phone.
- **The key of this project**, handed to Google once. Both have the same signature, and one updates the other. Google
  then holds a copy of the key.

The choice cannot be changed later.

## Once, in this order

1. Open a developer account at <https://play.google.com/console/signup>: personal, one fee, proof of identity, and
   the Play Console app on an Android phone to verify a device.
2. Create the app: name Perfect SDR, language English (United States), app, free. The package name
   `io.github.perfect_sdr` comes from the first upload and can never be changed.
3. Fill in "App content" with the answers below, and the store listing with the texts and pictures.
4. Closed testing: make a track, add the testers' Google addresses as a list, upload the bundle, send it to review.
   When Google has let it through, give the testers the link to join.
5. A personal account made after 13 November 2023 has to have
   [12 testers who stay in the closed test for 14 days in a row](https://support.google.com/googleplay/android-developer/answer/14151465).
   Then "Apply for production" appears on the dashboard. It asks how the test went and what was changed because of it.
6. After Google's answer, make the production release from the tested bundle.

## Answers for "App content"

- **Privacy policy:** <https://perfect-sdr.github.io/privacy.html>
- **Ads:** no.
- **App access:** everything works without an account. For the reviewer: start the app, press "Try sample signals" on the
  Listen screen; the waterfall shows four signals and a melody plays.
- **Target audience:** 18 and over. The app is not made for children.
- **News, health, finance, government:** none of them.
- **Category:** Tools. Contact: the address of the developer account and <https://perfect-sdr.github.io>.
- **Content rating:** a utility. No violence, no sexual content, no gambling, nothing to buy. One answer needs care:
  with a DX cluster switched on, users can send short public messages (spots) to other radio amateurs, so the question
  whether users can interact is answered with yes as long as the Android version has DX spots.
- **Data safety:**
  - Collected: "Crash logs" and "Diagnostics" under App info and performance. Optional (off until the user switches
    it on), not linked to the user, used for app functionality, not shared with other companies (Sentry only stores
    them for the developer).
  - Encrypted in transit: yes.
  - Deleting: reports do not say whose they are and are deleted after 30 days, so there is nothing to ask for.
  - Not collected: what the user sends to services they set up themselves (sync folder, online logs, DX clusters,
    PSK Reporter). The developer never gets it. [`docs/privacy.md`](../../../docs/privacy.md) lists all of it.
- **Permissions:** only internet. No location, no microphone, no files.

## Before the first upload

- The app says "New versions are on the page of the releases on GitHub". An app from Google Play should say that
  Google Play updates it.
- Decide the package name for good.
