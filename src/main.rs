//! CLI entrypoint for `sigmaos-piuparts`.

#![forbid(unsafe_code)]

use sigmaos_piuparts_lib::{diff_snapshots, snapshot_tree};
use std::path::PathBuf;
use std::process::ExitCode;

fn print_help() {
    println!(
        "sigmaos-piuparts 0.1.0 — Install/upgrade/purge rootfs verifier\n\
         Usage: sigmaos-piuparts --baseline DIR --after DIR [--ignore PREFIX]... [--json|--text]"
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
            "--json" => json = true,
            "--text" => text = true,
            other => {
                eprintln!("error: unknown flag '{other}'");
                return ExitCode::from(2);
            }
        }
        i += 1;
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
            "clean={} leftovers={} modified={} broken_symlinks={}",
            report.is_clean(),
            report.leftover_paths.len(),
            report.modified_paths.len(),
            report.broken_symlinks.len()
        );
    }

    if report.is_clean() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
