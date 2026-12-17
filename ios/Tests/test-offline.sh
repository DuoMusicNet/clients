#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
swiftc -swift-version 5 DuoMusic/Core/{Models,ServerProfile,OfflineCopies}.swift Tests/OfflineCopiesTests.swift -o "$tmp/offline-tests"
"$tmp/offline-tests"
