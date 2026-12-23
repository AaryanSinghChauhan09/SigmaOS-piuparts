# SigmaOS-piuparts

Package install, upgrade, and purge rootfs verification engine for SigmaOS.

- Captures deterministic filesystem snapshots (`TreeSnapshot`) and detects leftover files, modified configs, and broken relative symlinks after package purge.
- Supports `--baseline`, `--after`, and `--json` CLI reporting.
- `#![forbid(unsafe_code)]`, `GPL-3.0-or-later`.
