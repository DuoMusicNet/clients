#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
swiftc -swift-version 5 DuoMusic/Core/ConnectOutput.swift DuoMusic/Core/JamTiming.swift Tests/ConnectOutputTests.swift -o "$tmp/connect"
"$tmp/connect"
