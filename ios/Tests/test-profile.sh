#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
swiftc -swift-version 5 DuoMusic/Core/{Models,ServerProfile}.swift Tests/ServerProfileTests.swift -o "$tmp/server-profile"
"$tmp/server-profile"
