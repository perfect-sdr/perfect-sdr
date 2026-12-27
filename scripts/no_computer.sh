#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Succeeds if a run on GitHub only failed because there was no free computer for a job, which happens with Macs. Any other
# failure counts as real, also beside a missing computer.
#   scripts/no_computer.sh RUN ATTEMPT
# Needs GH_TOKEN and GH_REPO.
set -euo pipefail

# "CI passed" only sums up the others. A job without a conclusion is still running, such as the one that asks.
jobs=$(gh api "repos/$GH_REPO/actions/runs/$1/attempts/$2/jobs?per_page=100" --jq '.jobs[] |
  select(.conclusion != null and .conclusion != "success" and .conclusion != "skipped" and (.name | endswith("CI passed") | not)) | .id')
if [ -z "$jobs" ]; then
  echo "No job is missing."
  exit 1
fi
for job in $jobs; do
  notes=$(gh api "repos/$GH_REPO/check-runs/$job/annotations" --jq '.[].message')
  if ! grep -q "not acquired by Runner" <<< "$notes"; then
    echo "Job $job has ended for another reason."
    exit 1
  fi
done
echo "GitHub had no free computer."
