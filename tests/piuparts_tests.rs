use pretty_assertions::assert_eq;
use sigmaos_piuparts_lib::{diff_snapshots, snapshot_tree, EntryKind, TreeSnapshot};
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sigmaos-piuparts-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn diff_snapshots_detects_leftover_and_modified_files_aaa() {
    // Arrange
    let mut base = TreeSnapshot::new();
    base.insert("etc".to_string(), EntryKind::Dir);
    base.insert("etc/hosts".to_string(), EntryKind::File(120));

    let mut post = base.clone();
    post.insert("etc/hosts".to_string(), EntryKind::File(145));
    post.insert("var/lib/sigmaos-pkg/state".to_string(), EntryKind::File(10));
    post.insert("var/log/dpkg.log".to_string(), EntryKind::File(500));

    // Act
    let report = diff_snapshots(&base, &post, &["var/log/"]);

    // Assert
    assert!(!report.is_clean());
    assert_eq!(report.leftover_paths, vec!["var/lib/sigmaos-pkg/state"]);
    assert_eq!(report.modified_paths, vec!["etc/hosts"]);
    assert!(report.to_json().contains("\"clean\":false"));
}

#[test]
fn snapshot_tree_clean_when_identical_aaa() {
    // Arrange
    let root = temp_dir("clean");
    fs::create_dir_all(root.join("usr/bin")).unwrap();
    fs::write(root.join("usr/bin/demo"), b"ok").unwrap();

    // Act
    let snap1 = snapshot_tree(&root).unwrap();
    let snap2 = snapshot_tree(&root).unwrap();
    let report = diff_snapshots(&snap1, &snap2, &[]);
    fs::remove_dir_all(&root).unwrap();

    // Assert
    assert!(report.is_clean());
    assert_eq!(snap1.get("usr/bin/demo"), Some(&EntryKind::File(2)));
}
