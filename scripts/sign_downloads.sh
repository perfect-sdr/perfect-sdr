#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Signs the downloads of a version, or checks that this was done. attach.yml uses it, see docs/updates.md.
#
#   scripts/sign_downloads.sh sign KEY TAG FOLDER PLATFORM    writes FOLDER/perfect-sdr-TAG-PLATFORM-signed.txt
#   scripts/sign_downloads.sh check TAG FOLDER PLATFORM       fails if the app would not accept the downloads there
set -euo pipefail

signers=${SIGNERS:-$(dirname "$0")/../apps/desktop/assets/update-signers}
purpose=perfect-sdr-update
begin='-----BEGIN SSH SIGNATURE-----'

# The checksums of all downloads, as the app compares them.
list() {
  echo "perfect-sdr $1"
  (cd "$2" && for file in *; do
    [[ "$file" == *-signed.txt ]] || sha256sum -- "$file"
  done)
}

action=${1:-} && shift || true
case "$action" in
  sign)
    key=$1 tag=$2 folder=$3 platform=$4
    text=$(mktemp)
    trap 'rm -f "$text" "$text.sig"' EXIT
    list "$tag" "$folder" > "$text"
    ssh-keygen -q -Y sign -f "$key" -n "$purpose" "$text"
    cat "$text" "$text.sig" > "$folder/perfect-sdr-$tag-$platform-signed.txt"
    ;;
  check)
    tag=$1 folder=$2 platform=$3
    if ! grep -q '^[^#]' "$signers"; then
      echo "The app knows no key yet, so the downloads need no signature."
      exit 0
    fi
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    file="$folder/perfect-sdr-$tag-$platform-signed.txt"
    [ -e "$file" ] || { echo "$file is missing, and the app would refuse the update" >&2; exit 1; }
    sed "/^$begin/,\$d" "$file" > "$work/text"
    sed -n "/^$begin/,\$p" "$file" > "$work/sig"
    list "$tag" "$folder" | cmp - "$work/text"
    grep '^[^#]' "$signers" > "$work/signers"
    ssh-keygen -Y verify -f "$work/signers" -I perfect-sdr -n "$purpose" -s "$work/sig" < "$work/text"
    ;;
  *)
    sed -n '3,7p' "$0" >&2
    exit 2
    ;;
esac
