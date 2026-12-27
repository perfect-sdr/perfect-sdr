# Signed updates

The app replaces itself with a newer version only if the download is the one that the project has published. It compares the
checksum that GitHub gives. A version that knows the key of the project also wants a signature made with that key, so that nobody
can slip in another download, not even somebody who gets into the account on GitHub.

## What is published

Each kind of computer has a file such as `perfect-sdr-v1.2.3-linux-x86_64-signed.txt` beside its downloads: the version, the
SHA-256 checksums, and below them a signature of `ssh-keygen`. The keys the app trusts are in
[`apps/desktop/assets/update-signers`](../apps/desktop/assets/update-signers). While that file has no key, nothing is signed and
only the checksums count. Versions from before that ignore the signed files and update as they always did.

To check downloads by hand, with nothing else in the folder `FOLDER` than the files for one kind of computer:

```bash
scripts/sign_downloads.sh check v1.2.3 FOLDER linux-x86_64
```

## Set up the key, once

1. On the computer of the person who keeps the key, outside of the repository:

   ```bash
   scripts/make_update_key.sh ~/perfect-sdr-update.key
   ```

   Keep the file and its password in two safe places. Without them installed apps cannot update themselves any more, and everybody has to
   load the next version by hand.
2. On GitHub, Settings, Environments, make the environment `updates` and allow only the branch `main`. Add the secrets `UPDATE_KEY`,
   the whole file, and `UPDATE_KEY_PASSWORD`.
3. In Settings, Secrets and variables, Actions, Variables, add `UPDATE_KEY` with the value `yes`. From the next version on the downloads are signed.
4. When a signed version is out, put the line that the script has printed into `apps/desktop/assets/update-signers`. Apps from the version
   after that refuse everything else, and a version whose downloads do not have the signature is not published.

## Replace the key

Add the line of the new key and publish a version that is still signed with the old one. When people have it, change the secrets.
Remove the old line later. If the old key was stolen, remove its line at once: apps that only know the old key then have to be
updated by hand.
