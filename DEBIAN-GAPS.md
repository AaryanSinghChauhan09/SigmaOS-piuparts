# SigmaOS-piuparts — Gaps to Become a Complete Debian Linux Distribution Component

> **Component:** `SigmaOS-piuparts` · **Language:** `rust` · **Declared Status:** `Beta`
> **Description:** Package install, upgrade, and purge verification engine for SigmaOS

## Current Debian-Track Readiness Snapshot

- **`.deb` Builder (`scripts/build-deb.sh` / `debian/control`):** Present
- **Registered in `SigmaOS-pkgs-deb` (`trixie-sigmaos`):** Yes
- **`debian/` Packaging Metadata:** Present
- **Tests (`tests/` or inline):** Present
- **CI Workflows (`.github/workflows/`):** Present
- **Wiki Staging (`wiki/Home.md`):** Present
- **Rust Memory Safety:** Enforced (`#![forbid(unsafe_code)]`)
- **Contract Provides:** `piuparts`, `deb-qa`
- **Next Declared Milestone:** Hardware and runtime integration

## Gaps to Fill for Full Debian Distribution Parity

- [x] **DEP-8 (`debian/tests/control`) smoke tests:** Added `debian/tests/control` + offline `debian/tests/smoke` covering help/usage exit contracts, tree-diff leftover detection with `--ignore`, residual-config status auditing, and dry-run lifecycle planning against a throwaway `.deb`; wired into CI via `tests/dep8_smoke.sh`.
- [ ] **Clean-room autopkgtest/piuparts run of the shipped suite:** Execute `debian/tests/control` inside a pinned clean-room `trixie` container in CI (install → upgrade → purge lifecycle), complementing the `SigmaOS-pkgs-deb` overlay piuparts gate.
- [x] **Reproducible build:** `scripts/build-deb.sh` now derives a deterministic `SOURCE_DATE_EPOCH` from the top `debian/changelog` entry, clamps staged mtimes, pins the packed changelog trailer, emits a `.buildinfo` record, and `tests/reproducible-deb.sh` proves byte-identical double builds (verified identical sha256).
- [ ] **Multiarch parity:** Cross-build the `.deb` for `arm64` (`SIGMAOS_DEB_ARCH=arm64`) in CI and diff the payload manifests against `amd64`.

## References

- [SigmaOS Debian Edition & Packaging Guide](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki/Debian-Edition-And-Packaging-Guide)
- [SigmaOS Debian & Derivatives Gap Analysis](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki/Debian-And-Derivatives-Gap-Analysis)
- [SigmaOS-pkgs-deb Overlay](https://github.com/AaryanSinghChauhan09/SigmaOS-pkgs-deb)
- [SigmaOS-ISO Live & Installer](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO)
