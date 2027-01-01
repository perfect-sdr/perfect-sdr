#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Puts a signed bundle into the closed test of Google Play. It never touches production.

    play.py BUNDLE VERSION_CODE [NOTES]

NOTES is a file with the news of the version as GitHub shows them; Google Play gets the first 500 characters as text.
Set PLAY_TOKEN to an access token of the service account that the Play Console lets release to testing; how to get one
is in README.md beside this file. Needs only Python.

What Google refuses for a reason that a person has to look at (a review that is still running, an app that was never
published, a missing permission) is reported and does not count as a failure. A version that is not newer than the one
in the test is left out.
"""

import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ADDRESS = os.environ.get("PLAY_ADDRESS", "https://androidpublisher.googleapis.com")
PACKAGE = os.environ.get("PACKAGE") or "io.github.perfect_sdr"
# Google Play calls the first closed test "alpha".
TRACK = os.environ.get("PLAY_TRACK") or "alpha"
LOCALE = "en-US"
LIMIT = 500
PAUSE = float(os.environ.get("PLAY_PAUSE", 20))
APP = f"/androidpublisher/v3/applications/{PACKAGE}"


class Refused(Exception):
    def __init__(self, code, text):
        super().__init__(f"{code}: {text}")
        self.code = code
        try:
            error = json.loads(text)["error"]
            self.message = error.get("message", text)
            self.reasons = {d.get("reason") for d in error.get("details", []) if d.get("reason")}
        except (ValueError, KeyError, TypeError, AttributeError):
            self.message, self.reasons = text, set()


def call(method, path, body=None, binary=None):
    data = binary if binary is not None else None if body is None else json.dumps(body).encode()
    kind = "application/octet-stream" if binary is not None else "application/json"
    headers = {"Authorization": f"Bearer {os.environ['PLAY_TOKEN']}", "Content-Type": kind}
    for attempt in range(4):
        try:
            request = urllib.request.Request(ADDRESS + path, data, headers, method=method)
            # The bundle has some 40 MB, and Google checks it before it answers.
            with urllib.request.urlopen(request, timeout=600) as answer:
                text = answer.read()
                return json.loads(text) if text else {}
        except urllib.error.HTTPError as error:
            # Only reading is repeated after a fault at Google, or something could be made twice.
            if attempt < 3 and (error.code == 429 or (error.code >= 500 and method == "GET")):
                time.sleep(PAUSE)
                continue
            raise Refused(error.code, error.read().decode(errors="replace")) from None


def say(text, kind="notice"):
    """GitHub shows these lines on the page of the run."""
    print((f"::{kind}::" if os.environ.get("GITHUB_ACTIONS") else "") + text, flush=True)


def notes(path):
    """The news as plain text: Google Play shows no Markdown and takes at most 500 characters."""
    lines = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        line = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", line)  # links
        line = re.sub(r"\s*\(\s*[0-9a-f]{7,40}\s*\)", "", line)  # the commit behind an entry
        line = re.sub(r"\s*\(#\d+\)", "", line).replace("**", "").replace("`", "")
        if line.startswith("## "):  # the version and its date, which Google Play shows itself
            continue
        line = re.sub(r"^#+\s*", "", line).rstrip()
        line = re.sub(r"^(\s*)[*-]\s+", r"\1• ", line)
        if line and line in lines:  # the same entry twice
            continue
        if line or (lines and lines[-1]):
            lines.append(line)
    text = "\n".join(lines).strip()
    if len(text) > LIMIT:
        text = text[: LIMIT - 1].rsplit("\n", 1)[0].rstrip() + "\n…"
    return text


def send(bundle, code, text):
    edit = call("POST", f"{APP}/edits")["id"]
    try:
        track = call("GET", f"{APP}/edits/{edit}/tracks/{TRACK}")
        there = [int(c) for release in track.get("releases", []) for c in release.get("versionCodes", [])]
        if there and max(there) >= code:
            say(f"Google Play already has version code {max(there)} in the closed test, so {code} is left out.")
            return
        uploaded = call("POST", f"/upload{APP}/edits/{edit}/bundles?uploadType=media", binary=Path(bundle).read_bytes())
        if int(uploaded["versionCode"]) != code:
            sys.exit(f"Google Play read version code {uploaded['versionCode']} from the bundle, expected was {code}.")
        release = {"versionCodes": [str(code)], "status": "completed"}
        if text:
            release["releaseNotes"] = [{"language": LOCALE, "text": text}]
        call("PUT", f"{APP}/edits/{edit}/tracks/{TRACK}", {"track": TRACK, "releases": [release]})
        # Without this Google would drop a review that is still running and start it again from the beginning.
        call("POST", f"{APP}/edits/{edit}:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW")
        edit = None
        say(f"Version code {code} is in the closed test of Google Play.")
    finally:
        if edit:
            try:
                call("DELETE", f"{APP}/edits/{edit}")
            except Refused:
                pass


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    text = notes(sys.argv[3]) if len(sys.argv) == 4 else ""
    try:
        send(sys.argv[1], int(sys.argv[2]), text)
    except Refused as refused:
        if "CHANGES_ALREADY_IN_REVIEW" in refused.reasons or "in review" in refused.message.lower():
            say("Google is still reviewing earlier changes, so this version was not sent. The next one tries again.", "warning")
        elif refused.code in (401, 403, 404) or "draft app" in refused.message.lower():
            say(f"Google Play did not take the version, look at the access in the Play Console: {refused.message}", "warning")
        else:
            sys.exit(f"Google Play refused the version: {refused}")


if __name__ == "__main__":
    main()
