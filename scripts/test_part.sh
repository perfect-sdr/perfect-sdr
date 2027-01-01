#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Runs one part of the tests, so that several computers can share them. The tests of the app take most of the time and
# are split by the files in apps/desktop/src/test; "rest" is every test of the app that no group below names, so a new
# test needs no entry here. On Linux all parts together must contain "others", "slow", every group and "rest".
#   scripts/test_part.sh others        every crate except the app and the two slow ones
#   scripts/test_part.sh slow          the crates whose tests take minutes
#   scripts/test_part.sh a             one group of the app; also b, c and rest
#   scripts/test_part.sh a+b           several of them on one computer
#   scripts/test_part.sh system        the app on Windows and macOS: everything but the files in "drawn"
set -eo pipefail

# About a quarter of the time each, measured on 2026-12-29. Move files between them when one part gets slow.
a="everywhere ft8 award_screen"
b="remote macros tools welcome"
c="logbook spots_list rig_screen spots_maps turn_to digital_screen online_logs outgoing sat_tables sat_lists rig_tools
  own awards rig_macros spots_easy programs"

# Tests that only press and draw screens, which is the same code on every system: Linux alone runs them. What reads and
# writes files, talks over the network, plays sound or reaches a radio stays on Windows and macOS, and so does a new
# file until it is named here. These were 70 % of the time of the app's tests on 2026-12-29.
drawn="award_screen awards bands broadcast calendar cards clock contact_guide countries digital_screen everywhere
  favorites forecast ft8 garage heard keys macros maps outgoing own pan pictures_between reader rig_macros rig_screen
  sat_alarms sat_lists sat_maps sat_tables sat_tuning spots_alarms spots_easy spots_list spots_maps tools turn_to typing
  waterfall weather welcome"

part=${1:?Which part?}
if [ "$part" = others ]; then
  exec cargo test --workspace --exclude perfect-sdr --exclude perfect-sdr-handheld --exclude perfect-sdr-dsp --locked --no-fail-fast
fi
if [ "$part" = slow ]; then
  exec cargo test -p perfect-sdr-handheld -p perfect-sdr-dsp --locked --no-fail-fast
fi
if [ "$part" = system ]; then
  skip=()
  for file in $drawn; do
    skip+=(--skip "test::$file::")
  done
  exec cargo test -p perfect-sdr --lib --locked -- "${skip[@]}"
fi

only=()
skip=()
rest=false
for group in ${part//+/ }; do
  case $group in
    a | b | c) ;;
    rest) rest=true ;;
    *)
      echo "There is no part $group." >&2
      exit 2
      ;;
  esac
done
for group in a b c; do
  for file in ${!group}; do
    if [[ "+$part+" == *"+$group+"* ]]; then
      only+=("test::$file::")
    else
      skip+=(--skip "test::$file::")
    fi
  done
done
# With the rest, it is everything but the groups that were not asked for.
if $rest; then
  exec cargo test -p perfect-sdr --lib --locked -- ${skip[@]+"${skip[@]}"}
fi
exec cargo test -p perfect-sdr --lib --locked -- "${only[@]}"
