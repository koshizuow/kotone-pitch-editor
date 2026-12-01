#!/bin/bash
# The plug-in under Celemony's ARATestHost (ARA SDK 2.3, ARA_Examples; built with the CLAP SDK it takes -clap): every
# test case (property and content updates, content reading, modification cloning, archives whole and split, drag and
# drop, playback rendering, editor view, processing algorithms, audio file chunks). Passes when all twelve run and the
# host asserts nothing (an ARA API violation aborts it).
#   ARA_TEST_HOST=…/ARATestHost tests/hosts/aratesthost.sh PLUGIN.clap [LOG]
set -u
host=${ARA_TEST_HOST:?}; plugin=${1:?}; log=${2:-$(mktemp)}
timeout 300 "$host" -clap "$plugin" > "$log" 2>&1
status=$?
cases=$(grep -c '\*\*\* testing' "$log")
asserts=$(grep -c 'ARA_ASSERT' "$log")
grep -A1 'Render results' "$log" | tail -1
echo "ARATestHost: exit $status, $cases test cases, $asserts assertions ($log)"
[ "$status" = 0 ] && [ "$cases" = 12 ] && [ "$asserts" = 0 ]
