#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
swiftc -swift-version 5 DuoMusic/Core/{Models,ServerProfile,Community}.swift Tests/CommunityTests.swift -o "$tmp/community"
"$tmp/community"
