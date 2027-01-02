# Signed downloads for macOS

macOS only opens a download without a warning if Apple knows who made it. So the Mac download of a version is signed with
the Developer ID certificate of the project and notarized by Apple. This is another signature than the one in
[Signed updates](updates.md), which the app itself checks before it replaces itself. That one is made afterwards, over the
finished zip.

The Windows download is not signed yet.

## What happens in a release

1. `build.yml` compiles and packs as always. The app has an ad-hoc signature then, which names no developer.
2. Its job "Sign for macOS" takes that zip and runs [`packaging/sign-macos.sh`](../packaging/sign-macos.sh): it signs the
   app and `perfect-sdr-station` with the hardened runtime and a timestamp, sends both to Apple, waits for the answer, puts
   Apple's ticket into the app and makes the zip again. Nothing is compiled in this job, so no library sees the certificate.
3. `attach.yml` makes the checksums and the update signature over that final zip and publishes it.

The job only runs for a version on `main` and while the variable `MACOS_DEVELOPER_ID` is set. A build that is only tried, and
every build while the variable is missing, keeps the ad-hoc signature as before.

If the variable `OWN_RUNNERS` names macOS, our own Mac builds the download first, see the job `own-macos` in
[`release.yml`](../.github/workflows/release.yml). It signs with the same script and with keys that are files on that Mac,
or leaves the zip unsigned, and then the job above signs it. If that Mac delivers nothing, GitHub builds and signs as
described here.

[`packaging/entitlements.plist`](../packaging/entitlements.plist) says what the app may do under the hardened runtime: use the
microphone, and load libraries that another developer signed. The second is for SoapySDR and the SDRplay API, which people
install themselves.

Installed apps update to a signed version like to any other. macOS takes the signed app for a new one once, so it asks again
for the microphone and the local network.

## Set it up, once

It needs the paid membership in the Apple Developer Program. Only the account holder can make this kind of certificate.

1. Make a private key and a request, outside of the repository:

   ```bash
   /usr/bin/openssl genrsa -out developer-id.key 2048
   /usr/bin/openssl req -new -key developer-id.key -out developer-id.csr -subj "/CN=Perfect SDR Developer ID/C=DE"
   ```

2. At [Certificates](https://developer.apple.com/account/resources/certificates/add) choose "Developer ID Application", upload
   the request and download the certificate.
3. Put key, certificate and Apple's [intermediate certificate](https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer)
   into one file with a long password. Use the `openssl` of macOS: the file of OpenSSL 3 from Homebrew is refused by `security`.

   ```bash
   /usr/bin/openssl x509 -inform DER -in developerID_application.cer -out developer-id.pem
   /usr/bin/openssl x509 -inform DER -in DeveloperIDG2CA.cer -out g2.pem
   /usr/bin/openssl pkcs12 -export -inkey developer-id.key -in developer-id.pem -certfile g2.pem -out developer-id.p12
   ```

4. On GitHub the environment `app-store` already has the key for the App Store Connect API, see
   [the iPhone and iPad app](../apps/ios/README.md), and allows only the branch `main`. Add there:

   ```bash
   base64 -i developer-id.p12 | gh secret set MACOS_CERTIFICATE --env app-store
   gh secret set MACOS_CERTIFICATE_PASSWORD --env app-store
   ```

5. Set the repository variable `MACOS_DEVELOPER_ID` to the SHA-1 of the certificate. It switches signing on, and the job
   refuses a certificate with another one.

   ```bash
   /usr/bin/openssl x509 -in developer-id.pem -noout -fingerprint -sha1 | tr -d : | cut -d= -f2 | gh variable set MACOS_DEVELOPER_ID
   ```

To stop signing, delete the variable. To try the script on a Mac with the certificate in a keychain:

```bash
export MACOS_SIGN_IDENTITY="Developer ID Application" ASC_KEY=~/AuthKey_ID.p8 ASC_KEY_ID=ID ASC_ISSUER=ISSUER
packaging/sign-macos.sh dist/perfect-sdr-v1.2.3-macos-aarch64.zip
```

## When the certificate runs out

The date is in the list of certificates at Apple. Apps that were signed before stay valid, because of the timestamp, but
new versions cannot be signed any more. Make a new certificate with the steps above, with the old key or a new one, and replace
both secrets and the variable. If the key gets out, revoke the certificate at Apple at once: that also blocks every version
signed with it, so publish a new version with the new certificate right away.

## When Apple does not notarize

The job prints Apple's log with the reason for each file. Usual reasons:

- An agreement is waiting at [developer.apple.com](https://developer.apple.com/account). The account holder has to accept it.
- The key for the App Store Connect API was revoked or has run out: make a new one and replace `ASC_KEY`, `ASC_KEY_ID` and
  `ASC_ISSUER`.
- A program in the zip is not signed with the hardened runtime and a timestamp. Everything that can be started has to go
  through `sign-macos.sh`.
- Apple's service is slow or down, see [System Status](https://developer.apple.com/system-status/). Run the job again.

The downloads of the other systems are attached on their own. The version only becomes the latest once the Mac download is
there too, so run the failed job again instead of leaving it.
