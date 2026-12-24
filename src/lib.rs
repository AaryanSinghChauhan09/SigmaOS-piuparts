//! SigmaOS-piuparts — Package install, upgrade, and purge verification engine.
//!
//! Snapshots filesystem trees before install and after purge, detecting leftover
//! files, broken symlinks, and unexpected `/etc` or `/var` mutations.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Kind of filesystem entry recorded in a chroot snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    /// Regular file with byte size.
    File(u64),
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
    /// Broken symbolic links discovered in the post-purge tree.
    pub broken_symlinks: Vec<String>,
}

impl PurgeAuditReport {
    /// Returns `true` when zero leftovers, modifications, or broken symlinks remain.
    pub fn is_clean(&self) -> bool {
        self.leftover_paths.is_empty()
            && self.modified_paths.is_empty()
            && self.broken_symlinks.is_empty()
    }

    /// Render report as compact JSON.
    pub fn to_json(&self) -> String {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let list = |items: &[String]| {
            items
                .iter()
                .map(|x| format!("\"{}\"", esc(x)))
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            "{{\"clean\":{},\"leftover_paths\":[{}],\"modified_paths\":[{}],\"broken_symlinks\":[{}]}}",
            self.is_clean(),
            list(&self.leftover_paths),
            list(&self.modified_paths),
            list(&self.broken_symlinks),
        )
    }
}

/// Errors raised during snapshot capture.
#[derive(Debug, thiserror::Error)]
pub enum PiupartsError {
    /// Target rootfs path does not exist or is not a directory.
    #[error("invalid chroot rootfs '{0}'")]
    InvalidRoot(PathBuf),
    /// Underlying filesystem I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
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
            out.insert(rel, EntryKind::File(meta.len()));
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
            let resolved = resolve_relative_symlink(path, target);
            if !target.starts_with('/') && !post_purge.contains_key(&resolved) {
                report.broken_symlinks.push(path.clone());
            }
        }
    }
    report
}

fn resolve_relative_symlink(link_rel: &str, target: &str) -> String {
    let parent = Path::new(link_rel)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let mut stack: Vec<String> = parent
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    for comp in Path::new(target).components() {
        match comp {
            std::path::Component::ParentDir => {
                stack.pop();
            }
            std::path::Component::Normal(s) => stack.push(s.to_string_lossy().to_string()),
            _ => {}
        }
    }
    stack.join("/")
}
