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

    /// Render report as human-readable text.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("clean: {}\n", self.is_clean()));
        for (label, items) in [
            ("leftover", &self.leftover_paths),
            ("modified", &self.modified_paths),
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

/// FNV-1a content hash for change detection (fast, no crypto needed —
/// this is a diff marker, not an integrity proof).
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
