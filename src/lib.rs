//! SigmaOS-piuparts — Package install, upgrade, and purge verification engine.
//!
//! Snapshots filesystem trees before install and after purge, detects leftover
//! files, removed baseline files, broken symlinks, and unexpected `/etc` or
//! `/var` mutations, audits `dpkg/status` & conffile purge cleanliness, and
//! plans deterministic clean-room install/upgrade/purge QA lifecycles.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Kind of filesystem entry recorded in a chroot snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    /// Regular file with byte size and content hash.
    File {
        /// Byte size of the file.
        size: u64,
        /// Content hash for change detection.
        hash: u64,
    },
    /// Directory.
    Dir,
    /// Symbolic link with target string.
    Symlink(String),
}

/// Snapshot of relative paths within a rootfs chroot.
pub type TreeSnapshot = BTreeMap<String, EntryKind>;

/// Verification findings from comparing pre-install and post-purge snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PurgeAuditReport {
    /// Paths created during install and not removed on purge.
    pub leftover_paths: Vec<String>,
    /// Paths modified or replaced between baseline and post-purge.
    pub modified_paths: Vec<String>,
    /// Baseline paths removed during install/purge.
    pub removed_paths: Vec<String>,
    /// Broken symbolic links discovered in the post-purge tree.
    pub broken_symlinks: Vec<String>,
}

impl PurgeAuditReport {
    /// Returns `true` when zero leftovers, modifications, removals, or broken symlinks remain.
    pub fn is_clean(&self) -> bool {
        self.leftover_paths.is_empty()
            && self.modified_paths.is_empty()
            && self.removed_paths.is_empty()
            && self.broken_symlinks.is_empty()
    }

    /// Render report as human-readable text.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("clean: {}\n", self.is_clean()));
        for (label, items) in [
            ("leftover", &self.leftover_paths),
            ("modified", &self.modified_paths),
            ("removed", &self.removed_paths),
            ("broken_symlinks", &self.broken_symlinks),
        ] {
            for p in items {
                out.push_str(&format!("{label}: {p}\n"));
            }
        }
        out
    }

    /// Render report as compact JSON.
    pub fn to_json(&self) -> String {
        format!(
            "{{\"clean\":{},\"leftover_paths\":[{}],\"modified_paths\":[{}],\"removed_paths\":[{}],\"broken_symlinks\":[{}]}}",
            self.is_clean(),
            json_string_list(&self.leftover_paths),
            json_string_list(&self.modified_paths),
            json_string_list(&self.removed_paths),
            json_string_list(&self.broken_symlinks),
        )
    }
}

/// Errors raised during snapshot capture, status auditing, or lifecycle planning.
#[derive(Debug, thiserror::Error)]
pub enum PiupartsError {
    /// Target rootfs path does not exist or is not a directory.
    #[error("invalid chroot rootfs '{0}'")]
    InvalidRoot(PathBuf),
    /// Floating suite name (e.g. `stable`, `testing`) is disallowed.
    #[error("floating suite '{0}' is disallowed; pin a named suite (e.g. trixie)")]
    FloatingSuite(String),
    /// Invalid suite, architecture, or `.deb` path.
    #[error("validation error: {0}")]
    Validation(String),
    /// Underlying filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Conffile record from `/var/lib/dpkg/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConffileEntry {
    /// Absolute path inside the chroot (e.g. `/etc/foo.conf`).
    pub path: String,
    /// Recorded MD5 digest or `newconffile`.
    pub md5: String,
    /// Whether marked `obsolete`.
    pub obsolete: bool,
}

/// Parsed package stanza from `/var/lib/dpkg/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpkgStatusEntry {
    /// Package name.
    pub package: String,
    /// Triplet status (e.g. `install ok installed`, `deinstall ok config-files`).
    pub status: String,
    /// Package version, if present.
    pub version: Option<String>,
    /// Declared conffiles.
    pub conffiles: Vec<ConffileEntry>,
}

impl DpkgStatusEntry {
    /// Returns `true` if the package is in `config-files` (`rc`) residual state.
    pub fn is_residual_config(&self) -> bool {
        self.status
            .split_whitespace()
            .any(|tok| tok == "config-files")
    }
}

/// Findings from auditing `/var/lib/dpkg/status` and residual conffiles in a chroot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatusAuditReport {
    /// Packages left in `deinstall ok config-files` (`rc`) state.
    pub residual_packages: Vec<String>,
    /// Conffiles belonging to purged/residual packages that still exist on disk.
    pub leftover_conffiles: Vec<String>,
    /// Conffiles marked `obsolete` that still remain.
    pub obsolete_conffiles: Vec<String>,
}

impl StatusAuditReport {
    /// Returns `true` when no residual packages or leftover/obsolete conffiles exist.
    pub fn is_clean(&self) -> bool {
        self.residual_packages.is_empty()
            && self.leftover_conffiles.is_empty()
            && self.obsolete_conffiles.is_empty()
    }

    /// Render status audit report as compact JSON.
    pub fn to_json(&self) -> String {
        format!(
            "{{\"clean\":{},\"residual_packages\":[{}],\"leftover_conffiles\":[{}],\"obsolete_conffiles\":[{}]}}",
            self.is_clean(),
            json_string_list(&self.residual_packages),
            json_string_list(&self.leftover_conffiles),
            json_string_list(&self.obsolete_conffiles),
        )
    }
}

/// Ordered stages of a piuparts install/upgrade/purge QA run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleStage {
    /// Capture baseline chroot filesystem snapshot.
    BootstrapBaseline,
    /// Install target `.deb` package(s) and dependencies.
    Install,
    /// Upgrade from previous suite or version (`--upgrade-test`).
    Upgrade,
    /// Remove target package(s) (`dpkg --remove` / `apt-get remove`).
    Remove,
    /// Purge target package(s) (`dpkg --purge` / `apt-get purge`).
    Purge,
    /// Diff post-purge rootfs against baseline snapshot.
    VerifySnapshot,
    /// Verify `/var/lib/dpkg/status` and conffile cleanliness.
    VerifyDpkgStatus,
}

impl LifecycleStage {
    /// Canonical stage identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BootstrapBaseline => "bootstrap-baseline",
            Self::Install => "install",
            Self::Upgrade => "upgrade",
            Self::Remove => "remove",
            Self::Purge => "purge",
            Self::VerifySnapshot => "verify-snapshot",
            Self::VerifyDpkgStatus => "verify-dpkg-status",
        }
    }
}

/// Configuration for planning a piuparts QA lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiupartsConfig {
    /// Pinned target suite (e.g. `trixie`, `trixie-sigmaos`).
    pub suite: String,
    /// Target `.deb` package paths.
    pub deb_paths: Vec<PathBuf>,
    /// Include an upgrade-from-previous-release stage.
    pub upgrade_test: bool,
    /// Skip chroot minimization step.
    pub skip_minimize: bool,
    /// Warn instead of failing on leftovers after purge.
    pub warn_on_leftovers: bool,
    /// Dry-run mode (plan only, no chroot mutation).
    pub dry_run: bool,
}

/// Deterministic piuparts QA lifecycle plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiupartsPlan {
    /// Pinned target suite.
    pub suite: String,
    /// Validated `.deb` paths.
    pub deb_paths: Vec<String>,
    /// Ordered lifecycle stages.
    pub stages: Vec<LifecycleStage>,
    /// Whether upgrade testing is enabled.
    pub upgrade_test: bool,
    /// Whether execution is skipped (`dry_run`).
    pub dry_run: bool,
}

impl PiupartsPlan {
    /// Render plan as compact JSON.
    pub fn to_json(&self) -> String {
        let stage_names: Vec<String> = self.stages.iter().map(|s| s.as_str().to_string()).collect();
        format!(
            "{{\"suite\":\"{}\",\"deb_paths\":[{}],\"stages\":[{}],\"upgrade_test\":{},\"dry_run\":{}}}",
            json_escape(&self.suite),
            json_string_list(&self.deb_paths),
            json_string_list(&stage_names),
            self.upgrade_test,
            self.dry_run,
        )
    }
}

/// Capture a deterministic [`TreeSnapshot`] of `root`.
pub fn snapshot_tree(root: &Path) -> Result<TreeSnapshot, PiupartsError> {
    if !root.is_dir() {
        return Err(PiupartsError::InvalidRoot(root.to_path_buf()));
    }
    let mut out = TreeSnapshot::new();
    walk_dir(root, root, &mut out)?;
    Ok(out)
}

fn hash_file(path: &Path) -> Result<u64, PiupartsError> {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::io::copy(&mut fs::File::open(path)?, &mut HashWriter(&mut h))?;
    Ok(h.finish())
}

struct HashWriter<'a>(&'a mut std::collections::hash_map::DefaultHasher);

impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        std::hash::Hasher::write(self.0, buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn walk_dir(base: &Path, current: &Path, out: &mut TreeSnapshot) -> Result<(), PiupartsError> {
    let mut entries: Vec<_> = fs::read_dir(current)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let rel = path
            .strip_prefix(base)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&path)?.to_string_lossy().to_string();
            out.insert(rel, EntryKind::Symlink(target));
        } else if meta.is_dir() {
            out.insert(rel, EntryKind::Dir);
            walk_dir(base, &path, out)?;
        } else {
            let hash = hash_file(&path)?;
            out.insert(
                rel,
                EntryKind::File {
                    size: meta.len(),
                    hash,
                },
            );
        }
    }
    Ok(())
}

/// Compare `baseline` (pre-install) and `post_purge` snapshots, ignoring `ignored_prefixes`.
pub fn diff_snapshots(
    baseline: &TreeSnapshot,
    post_purge: &TreeSnapshot,
    ignored_prefixes: &[&str],
) -> PurgeAuditReport {
    let is_ignored = |p: &str| ignored_prefixes.iter().any(|pref| p.starts_with(pref));
    let mut report = PurgeAuditReport::default();

    for (path, kind) in post_purge {
        if is_ignored(path) {
            continue;
        }
        match baseline.get(path) {
            None => report.leftover_paths.push(path.clone()),
            Some(prev) if prev != kind => report.modified_paths.push(path.clone()),
            Some(_) => {}
        }
        if let EntryKind::Symlink(target) = kind {
            let resolved = if target.starts_with('/') {
                target.trim_start_matches('/').to_string()
            } else {
                resolve_relative_symlink(path, target)
            };
            if !resolved.is_empty() && !post_purge.contains_key(&resolved) {
                report.broken_symlinks.push(path.clone());
            }
        }
    }

    for path in baseline.keys() {
        if !is_ignored(path) && !post_purge.contains_key(path) {
            report.removed_paths.push(path.clone());
        }
    }
    report
}

/// Parse `/var/lib/dpkg/status` RFC822 stanzas into structured [`DpkgStatusEntry`] records.
pub fn parse_dpkg_status(input: &str) -> Vec<DpkgStatusEntry> {
    let mut entries = Vec::new();
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut last_key: Option<String> = None;

    for raw_line in input.lines().chain(std::iter::once("")) {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() {
            if let Some(pkg) = fields.get("package").filter(|s| !s.is_empty()) {
                entries.push(DpkgStatusEntry {
                    package: pkg.clone(),
                    status: fields.get("status").cloned().unwrap_or_default(),
                    version: fields.get("version").cloned(),
                    conffiles: parse_conffiles_field(
                        fields.get("conffiles").map(String::as_str).unwrap_or(""),
                    ),
                });
            }
            fields.clear();
            last_key = None;
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(ref key) = last_key {
                if let Some(val) = fields.get_mut(key) {
                    if !val.is_empty() {
                        val.push('\n');
                    }
                    val.push_str(line.trim());
                }
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            fields.insert(key.clone(), v.trim().to_string());
            last_key = Some(key);
        }
    }
    entries
}

fn parse_conffiles_field(raw: &str) -> Vec<ConffileEntry> {
    raw.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                Some(ConffileEntry {
                    path: parts[0].to_string(),
                    md5: parts[1].to_string(),
                    obsolete: parts.get(2).is_some_and(|t| *t == "obsolete"),
                })
            } else {
                None
            }
        })
        .collect()
}

/// Audit parsed `dpkg/status` entries against a post-purge chroot `root`.
pub fn audit_dpkg_status(
    entries: &[DpkgStatusEntry],
    root: &Path,
) -> Result<StatusAuditReport, PiupartsError> {
    if !root.is_dir() {
        return Err(PiupartsError::InvalidRoot(root.to_path_buf()));
    }
    let mut report = StatusAuditReport::default();
    for entry in entries {
        if entry.is_residual_config() {
            report.residual_packages.push(entry.package.clone());
        }
        for cf in &entry.conffiles {
            let rel = cf.path.trim_start_matches('/');
            let on_disk = !rel.is_empty() && root.join(rel).exists();
            if entry.is_residual_config() && on_disk {
                report.leftover_conffiles.push(cf.path.clone());
            }
            if cf.obsolete && on_disk {
                report.obsolete_conffiles.push(cf.path.clone());
            }
        }
    }
    Ok(report)
}

/// Validate suite name and build a deterministic [`PiupartsPlan`].
pub fn plan_lifecycle(cfg: &PiupartsConfig) -> Result<PiupartsPlan, PiupartsError> {
    let suite = cfg.suite.trim();
    if suite.is_empty()
        || !suite
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(PiupartsError::Validation(format!(
            "invalid suite name '{}'",
            cfg.suite
        )));
    }
    if matches!(
        suite,
        "stable" | "oldstable" | "oldoldstable" | "testing" | "unstable"
    ) {
        return Err(PiupartsError::FloatingSuite(suite.to_string()));
    }
    if cfg.deb_paths.is_empty() {
        return Err(PiupartsError::Validation(
            "at least one .deb path is required".to_string(),
        ));
    }

    let mut deb_paths = Vec::with_capacity(cfg.deb_paths.len());
    for p in &cfg.deb_paths {
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(PiupartsError::Validation(format!(
                "path traversal '..' rejected in '{}'",
                p.display()
            )));
        }
        if p.extension().and_then(|e| e.to_str()) != Some("deb") {
            return Err(PiupartsError::Validation(format!(
                "expected .deb package path, got '{}'",
                p.display()
            )));
        }
        deb_paths.push(p.display().to_string());
    }

    let mut stages = vec![LifecycleStage::BootstrapBaseline, LifecycleStage::Install];
    if cfg.upgrade_test {
        stages.push(LifecycleStage::Upgrade);
    }
    stages.push(LifecycleStage::Remove);
    stages.push(LifecycleStage::Purge);
    stages.push(LifecycleStage::VerifySnapshot);
    stages.push(LifecycleStage::VerifyDpkgStatus);

    Ok(PiupartsPlan {
        suite: suite.to_string(),
        deb_paths,
        stages,
        upgrade_test: cfg.upgrade_test,
        dry_run: cfg.dry_run,
    })
}

fn resolve_relative_symlink(link_rel: &str, target: &str) -> String {
    let parent = Path::new(link_rel)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let mut stack: Vec<String> = parent
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    for comp in Path::new(target).components() {
        match comp {
            Component::ParentDir => {
                stack.pop();
            }
            Component::Normal(s) => stack.push(s.to_string_lossy().to_string()),
            _ => {}
        }
    }
    stack.join("/")
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn json_string_list(items: &[String]) -> String {
    items
        .iter()
        .map(|x| format!("\"{}\"", json_escape(x)))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dpkg_status_extracts_residual_and_conffiles() {
        // Arrange
        let raw = "\
Package: sigmaos-demo
Status: deinstall ok config-files
Version: 1.0-1
Conffiles:
 /etc/sigmaos-demo.conf 0123456789abcdef0123456789abcdef
 /etc/sigmaos-old.conf deadbeefdeadbeefdeadbeefdeadbeef obsolete
";
        // Act
        let entries = parse_dpkg_status(raw);

        // Assert
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_residual_config());
        assert_eq!(entries[0].conffiles.len(), 2);
        assert!(!entries[0].conffiles[0].obsolete);
        assert!(entries[0].conffiles[1].obsolete);
    }

    #[test]
    fn plan_lifecycle_rejects_floating_suite_and_traversal() {
        // Arrange
        let floating = PiupartsConfig {
            suite: "stable".into(),
            deb_paths: vec![PathBuf::from("foo.deb")],
            upgrade_test: false,
            skip_minimize: false,
            warn_on_leftovers: false,
            dry_run: true,
        };
        let traversal = PiupartsConfig {
            suite: "trixie".into(),
            deb_paths: vec![PathBuf::from("../evil.deb")],
            upgrade_test: false,
            skip_minimize: false,
            warn_on_leftovers: false,
            dry_run: true,
        };

        // Act & Assert
        assert!(matches!(
            plan_lifecycle(&floating),
            Err(PiupartsError::FloatingSuite(_))
        ));
        assert!(matches!(
            plan_lifecycle(&traversal),
            Err(PiupartsError::Validation(_))
        ));
    }
}
