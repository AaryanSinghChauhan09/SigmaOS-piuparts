//! CLI entrypoint for `sigmaos-piuparts`.

#![forbid(unsafe_code)]

use sigmaos_piuparts_lib::{
    audit_dpkg_status, diff_snapshots, parse_dpkg_status, plan_lifecycle, snapshot_tree,
    PiupartsConfig,
};
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn print_help() {
    println!(
        "sigmaos-piuparts 0.1.0 — Install/upgrade/purge rootfs verifier\n\
         Usage:\n\
           sigmaos-piuparts --baseline DIR --after DIR [--ignore PREFIX]... [--json|--text]\n\
           sigmaos-piuparts --plan --suite SUITE --deb FILE... [--upgrade-test] [--dry-run] [--json]\n\
           sigmaos-piuparts --check-status STATUS_FILE --root DIR [--json]"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return ExitCode::SUCCESS;
    }

    let mut baseline_dir: Option<PathBuf> = None;
    let mut after_dir: Option<PathBuf> = None;
    let mut ignores: Vec<String> = Vec::new();
    let mut plan_mode = false;
    let mut suite: Option<String> = None;
    let mut deb_paths: Vec<PathBuf> = Vec::new();
    let mut upgrade_test = false;
    let mut dry_run = false;
    let mut status_file: Option<PathBuf> = None;
    let mut root_dir: Option<PathBuf> = None;
    let mut json = false;
    let mut text = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--baseline" => {
                i += 1;
                baseline_dir = args.get(i).map(PathBuf::from);
                if baseline_dir.is_none() {
                    eprintln!("error: --baseline requires a directory");
                    return ExitCode::from(2);
                }
            }
            "--after" => {
                i += 1;
                after_dir = args.get(i).map(PathBuf::from);
                if after_dir.is_none() {
                    eprintln!("error: --after requires a directory");
                    return ExitCode::from(2);
                }
            }
            "--ignore" => {
                i += 1;
                match args.get(i) {
                    Some(v) => ignores.push(v.clone()),
                    None => {
                        eprintln!("error: --ignore requires a prefix");
                        return ExitCode::from(2);
                    }
                }
            }
            "--plan" => plan_mode = true,
            "--suite" => {
                i += 1;
                suite = args.get(i).cloned();
                if suite.is_none() {
                    eprintln!("error: --suite requires a suite name");
                    return ExitCode::from(2);
                }
            }
            "--deb" => {
                i += 1;
                match args.get(i) {
                    Some(v) => deb_paths.push(PathBuf::from(v)),
                    None => {
                        eprintln!("error: --deb requires a .deb path");
                        return ExitCode::from(2);
                    }
                }
            }
            "--upgrade-test" => upgrade_test = true,
            "--dry-run" => dry_run = true,
            "--check-status" => {
                i += 1;
                status_file = args.get(i).map(PathBuf::from);
                if status_file.is_none() {
                    eprintln!("error: --check-status requires a status file path");
                    return ExitCode::from(2);
                }
            }
            "--root" => {
                i += 1;
                root_dir = args.get(i).map(PathBuf::from);
                if root_dir.is_none() {
                    eprintln!("error: --root requires a directory");
                    return ExitCode::from(2);
                }
            }
            "--json" => json = true,
            "--text" => text = true,
            other => {
                eprintln!("error: unknown flag '{other}'");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    if plan_mode {
        let Some(s) = suite else {
            eprintln!("error: --plan requires --suite");
            return ExitCode::from(2);
        };
        let cfg = PiupartsConfig {
            suite: s,
            deb_paths,
            upgrade_test,
            skip_minimize: false,
            warn_on_leftovers: false,
            dry_run: dry_run || true,
        };
        return match plan_lifecycle(&cfg) {
            Ok(plan) => {
                if json {
                    println!("{}", plan.to_json());
                } else {
                    println!(
                        "suite={} upgrade_test={} stages={}",
                        plan.suite,
                        plan.upgrade_test,
                        plan.stages.len()
                    );
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(2)
            }
        };
    }

    if let Some(sf) = status_file {
        let Some(root) = root_dir else {
            eprintln!("error: --check-status requires --root");
            return ExitCode::from(2);
        };
        let raw = match fs::read_to_string(&sf) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("error reading status file: {e}");
                return ExitCode::from(1);
            }
        };
        let entries = parse_dpkg_status(&raw);
        return match audit_dpkg_status(&entries, &root) {
            Ok(report) => {
                if json {
                    println!("{}", report.to_json());
                } else {
                    println!(
                        "clean={} residual={} leftover_conffiles={} obsolete_conffiles={}",
                        report.is_clean(),
                        report.residual_packages.len(),
                        report.leftover_conffiles.len(),
                        report.obsolete_conffiles.len()
                    );
                }
                if report.is_clean() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(1)
            }
        };
    }

    let (Some(b), Some(a)) = (baseline_dir, after_dir) else {
        eprintln!("error: --baseline and --after directories are required");
        return ExitCode::from(2);
    };

    let base_snap = match snapshot_tree(&b) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let after_snap = match snapshot_tree(&a) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };

    let ignore_refs: Vec<&str> = ignores.iter().map(String::as_str).collect();
    let report = diff_snapshots(&base_snap, &after_snap, &ignore_refs);
    if json {
        println!("{}", report.to_json());
    } else if text {
        print!("{}", report.to_text());
    } else {
        println!(
            "clean={} leftovers={} modified={} removed={} broken_symlinks={}",
            report.is_clean(),
            report.leftover_paths.len(),
            report.modified_paths.len(),
            report.removed_paths.len(),
            report.broken_symlinks.len()
        );
    }

    if report.is_clean() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
