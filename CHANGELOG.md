# Changelog

## Unreleased

### Added

- DEP-8 autopkgtest metadata (`debian/tests/control` + offline `debian/tests/smoke`) exercising help/usage contracts, tree-diff leftover detection with `--ignore`, residual-config status auditing, and dry-run lifecycle planning against a throwaway `.deb`
- CI gates running the shipped smoke (`tests/dep8_smoke.sh`) and a byte-identical double-build check (`tests/reproducible-deb.sh`)
- `.buildinfo`-style reproducibility record emitted next to every built `.deb`

### Changed

- build-deb.sh derives a deterministic `SOURCE_DATE_EPOCH` from the top `debian/changelog` entry, stamps staged mtimes, and pins the packed changelog trailer date

- build-deb.sh: SIGMAOS_DEB_ARCH cross-arch support (arm64/armhf/riscv64) (2027-01-01, `b9a1fe5`)
- sync skills/ mirror with .agents canonical (2027-01-01, `9156cfe`)
- normalize payload permissions for lintian (dirs 755, files 644, bin dirs 755) (2026-12-30, `b9d84ed`)
- lintian-clean copyright (License-Reference) + description stanza (2026-12-30, `51496c2`)
- add .deb builder for trixie-sigmaos overlay (2026-12-30, `ad3f8c9`)
