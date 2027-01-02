#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# tests/dep8_smoke.sh — run the shipped DEP-8 smoke test against the locally
# built release binary, so `debian/tests/{control,smoke}` are exercised on
# every push instead of only inside an autopkgtest runner.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${SIGMAOS_PIUPARTS_BIN:-${ROOT}/target/release/sigmaos-piuparts}"

if [[ ! -x "$BIN" ]]; then
    echo "dep8_smoke: release binary missing: $BIN" >&2
    exit 1
fi

SIGMAOS_PIUPARTS_BIN="$BIN" "${ROOT}/debian/tests/smoke"
