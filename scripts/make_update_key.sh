#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Makes the key that signs the updates, once, on the computer of the person who keeps it: scripts/make_update_key.sh FILE
# Asks for a new password. What to do then is in docs/updates.md.
set -euo pipefail

file=${1:?is where to write the key, outside of the repository}
[ ! -e "$file" ] || { echo "$file is there already" >&2; exit 1; }
umask 077
ssh-keygen -q -t ed25519 -a 200 -C "" -f "$file"
# An empty answer is allowed there.
if ssh-keygen -y -P "" -f "$file" > /dev/null 2>&1; then
  rm -f "$file" "$file.pub"
  echo "The key needs a password" >&2
  exit 1
fi
echo "The line for apps/desktop/assets/update-signers, which is no secret:"
echo "perfect-sdr namespaces=\"perfect-sdr-update\" $(cut -d ' ' -f 1,2 "$file.pub")"
