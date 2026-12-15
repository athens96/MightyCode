#!/bin/bash
# After Expo prebuild in mobile/, run bash modules/live-progress/tests/check-home-widget.sh.
# Android unit tests use a headless JVM. No simulator, installation or signing is needed.
set -eu
cd "$(dirname "$0")"
if command -v swiftc >/dev/null; then
  temp="$(mktemp -d)"
  trap 'rm -f "$temp/check"; rmdir "$temp"' EXIT
  swiftc ../ios/MightyHomeSnapshot.swift HomeSnapshotTests.swift -o "$temp/check"
  "$temp/check" fixtures/home-snapshot-v1.json
else
  echo 'Swift tests skipped (swiftc unavailable).'
fi
cd ../../../android
./gradlew :live-progress:testDebugUnitTest "$@"
