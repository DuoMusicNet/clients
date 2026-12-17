#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
swiftc -swift-version 5 DuoMusic/Core/{Models,ServerProfile,ConnectOutput,JamTiming,JamSession}.swift Tests/JamSessionTests.swift -o "$tmp/duomusic-jam-test"
"$tmp/duomusic-jam-test"
