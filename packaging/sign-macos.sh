#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Signs the Mac download with a Developer ID and has Apple notarize it, so that macOS opens it without a warning.
# build.yml uses it, see docs/signing.md.
#
#   packaging/sign-macos.sh ZIP    replaces the zip that packaging/package.sh made
#
# MACOS_SIGN_IDENTITY   name or SHA-1 of a Developer ID Application certificate
# MACOS_KEYCHAIN        the keychain that holds it, if it is not among those that are searched
# ASC_KEY               file with a key for the App Store Connect API, with ASC_KEY_ID and ASC_ISSUER
set -euo pipefail

zip=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
entitlements=$(cd "$(dirname "$0")" && pwd)/entitlements.plist
name=$(basename "$zip" .zip)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

ditto -x -k "$zip" "$work"
app="$work/$name/Perfect SDR.app"
station="$work/$name/perfect-sdr-station"

# The hardened runtime and a timestamp of Apple are conditions for notarizing. Each is one program without code inside.
for one in "$station" "$app"; do
  codesign --force --sign "$MACOS_SIGN_IDENTITY" ${MACOS_KEYCHAIN:+--keychain "$MACOS_KEYCHAIN"} \
    --options runtime --timestamp --entitlements "$entitlements" "$one"
  codesign --verify --strict --verbose=2 "$one"
done

# Apple looks at everything in the zip, also at the program beside the app.
ditto -c -k --keepParent "$work/$name" "$work/submit.zip"
key=(--key "$ASC_KEY" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER")
xcrun notarytool submit "$work/submit.zip" "${key[@]}" --wait --timeout 30m --output-format json > "$work/answer.json" || true
status=$(plutil -extract status raw "$work/answer.json" 2>/dev/null || true)
if [ "$status" != Accepted ]; then
  echo "Apple did not notarize the download: ${status:-no answer}" >&2
  id=$(plutil -extract id raw "$work/answer.json" 2>/dev/null || true)
  [ -z "$id" ] || xcrun notarytool log "$id" "${key[@]}" >&2 || true
  exit 1
fi

# The ticket goes into the app, so that it opens without the internet too. A zip or a bare program cannot carry one, so
# the zip is made after this and macOS asks Apple about the program beside the app.
xcrun stapler staple "$app"
xcrun stapler validate "$app"
spctl --assess --type execute -vv "$app"
codesign --verify --strict -R=notarized --check-notarization "$station"

ditto -c -k --keepParent "$work/$name" "$work/$name.zip"
mv "$work/$name.zip" "$zip"
