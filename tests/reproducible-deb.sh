#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# tests/reproducible-deb.sh — prove the .deb build is deterministic.
#
# Builds the overlay .deb twice from the same tree with the changelog-derived
# SOURCE_DATE_EPOCH default, asserts both artifacts are byte-identical, and
# checks the emitted .buildinfo sidecar records the payload checksum that the
# second build reproduces.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

command -v dpkg-deb >/dev/null || { echo "SKIP: dpkg-deb not installed"; exit 0; }
command -v sha256sum >/dev/null || { echo "SKIP: sha256sum not installed"; exit 0; }

FIRST="$("${ROOT}/scripts/build-deb.sh" --output "${WORK}/one" | tail -1)"
SECOND="$("${ROOT}/scripts/build-deb.sh" --output "${WORK}/two" | tail -1)"
[[ -f "$FIRST" && -f "$SECOND" ]] || { echo "FAIL: missing built .deb" >&2; exit 1; }

ONE="$(sha256sum "$FIRST" | awk '{print $1}')"
TWO="$(sha256sum "$SECOND" | awk '{print $1}')"
[[ "$ONE" == "$TWO" ]] || { echo "FAIL: builds differ: $ONE vs $TWO" >&2; exit 1; }

BUILDINFO="${SECOND%.deb}.buildinfo"
[[ -f "$BUILDINFO" ]] || { echo "FAIL: missing .buildinfo sidecar: $BUILDINFO" >&2; exit 1; }
grep -q "^ ${TWO} " "$BUILDINFO" \
    || { echo "FAIL: .buildinfo checksum mismatch for $TWO" >&2; exit 1; }
grep -q '^ SOURCE_DATE_EPOCH=[0-9]\+$' "$BUILDINFO" \
    || { echo "FAIL: .buildinfo missing pinned SOURCE_DATE_EPOCH" >&2; exit 1; }

echo "reproducible-deb: identical sha256 ${TWO} with pinned .buildinfo record"
