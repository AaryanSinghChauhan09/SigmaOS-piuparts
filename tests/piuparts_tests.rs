use pretty_assertions::assert_eq;
use sigmaos_piuparts_lib::{
    audit_dpkg_status, diff_snapshots, parse_dpkg_status, plan_lifecycle, snapshot_tree, EntryKind,
    LifecycleStage, PiupartsConfig, TreeSnapshot,
};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sigmaos-piuparts-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn diff_snapshots_detects_leftover_modified_and_removed_files_aaa() {
    // Arrange
    let mut base = TreeSnapshot::new();
    base.insert("etc".to_string(), EntryKind::Dir);
    base.insert(
        "etc/hosts".to_string(),
        EntryKind::File { size: 120, hash: 1 },
    );
    base.insert(
        "usr/share/doc/keep".to_string(),
        EntryKind::File { size: 10, hash: 9 },
    );

    let mut post = TreeSnapshot::new();
    post.insert("etc".to_string(), EntryKind::Dir);
    post.insert(
        "etc/hosts".to_string(),
        EntryKind::File { size: 145, hash: 2 },
    );
    post.insert(
        "var/lib/sigmaos-pkg/state".to_string(),
        EntryKind::File { size: 10, hash: 3 },
    );
    post.insert(
        "var/log/dpkg.log".to_string(),
        EntryKind::File { size: 500, hash: 4 },
    );

    // Act
    let report = diff_snapshots(&base, &post, &["var/log/"]);

    // Assert
    assert!(!report.is_clean());
    assert_eq!(report.leftover_paths, vec!["var/lib/sigmaos-pkg/state"]);
    assert_eq!(report.modified_paths, vec!["etc/hosts"]);
    assert_eq!(report.removed_paths, vec!["usr/share/doc/keep"]);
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
    assert!(matches!(
        snap1.get("usr/bin/demo"),
        Some(EntryKind::File { size: 2, .. })
    ));
}

#[test]
fn same_size_content_change_is_detected_aaa() {
    // Arrange
    let root_a = temp_dir("hash-a");
    let root_b = temp_dir("hash-b");
    fs::write(root_a.join("marker"), b"aaaa").unwrap();
    fs::write(root_b.join("marker"), b"aaab").unwrap();

    // Act
    let snap_a = snapshot_tree(&root_a).unwrap();
    let snap_b = snapshot_tree(&root_b).unwrap();
    let report = diff_snapshots(&snap_a, &snap_b, &[]);
    fs::remove_dir_all(&root_a).unwrap();
    fs::remove_dir_all(&root_b).unwrap();

    // Assert
    assert_eq!(report.modified_paths, vec!["marker"]);
}

#[test]
fn audit_dpkg_status_catches_residual_config_and_leftover_conffile_aaa() {
    // Arrange
    let root = temp_dir("status-audit");
    fs::create_dir_all(root.join("etc")).unwrap();
    fs::write(root.join("etc/sigmaos-demo.conf"), b"leftover").unwrap();
    let status = "\
Package: sigmaos-demo
Status: deinstall ok config-files
Version: 0.1.0-1
Conffiles:
 /etc/sigmaos-demo.conf abcdefabcdefabcdefabcdefabcdefab
";
    let entries = parse_dpkg_status(status);

    // Act
    let report = audit_dpkg_status(&entries, &root).unwrap();
    fs::remove_dir_all(&root).unwrap();

    // Assert
    assert!(!report.is_clean());
    assert_eq!(report.residual_packages, vec!["sigmaos-demo"]);
    assert_eq!(report.leftover_conffiles, vec!["/etc/sigmaos-demo.conf"]);
}

#[test]
fn plan_lifecycle_includes_upgrade_stage_when_requested_aaa() {
    // Arrange
    let cfg = PiupartsConfig {
        suite: "trixie-sigmaos".into(),
        deb_paths: vec![PathBuf::from("pool/main/s/sigmaos-doctor_0.1.0_amd64.deb")],
        upgrade_test: true,
        skip_minimize: false,
        warn_on_leftovers: false,
        dry_run: true,
    };

    // Act
    let plan = plan_lifecycle(&cfg).unwrap();

    // Assert
    assert_eq!(plan.suite, "trixie-sigmaos");
    assert!(plan.stages.contains(&LifecycleStage::Upgrade));
    assert!(plan.to_json().contains("\"upgrade_test\":true"));
}

#[test]
fn cli_plan_and_failure_path_aaa() {
    // Arrange
    let bin = env!("CARGO_BIN_EXE_sigmaos-piuparts");

    // Act
    let ok = Command::new(bin)
        .args([
            "--plan",
            "--suite",
            "trixie",
            "--deb",
            "demo.deb",
            "--upgrade-test",
            "--json",
        ])
        .output()
        .unwrap();
    let bad = Command::new(bin)
        .args(["--plan", "--suite", "stable", "--deb", "demo.deb"])
        .output()
        .unwrap();

    // Assert
    assert!(ok.status.success());
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(stdout.contains("\"suite\":\"trixie\""));
    assert_eq!(bad.status.code(), Some(2));
}
