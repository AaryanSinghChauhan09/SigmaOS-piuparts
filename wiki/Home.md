# SigmaOS-piuparts

Package install, upgrade, and purge verification engine for SigmaOS.

## Architecture
- `src/lib.rs`: deterministic directory walker (`snapshot_tree`), `diff_snapshots`, symlink resolution, JSON report.
- `src/main.rs`: `sigmaos-piuparts` CLI (`--baseline`, `--after`, `--json`).
- `tests/piuparts_tests.rs`: 2 AAA integration tests.
