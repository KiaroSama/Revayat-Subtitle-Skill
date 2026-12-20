#![forbid(unsafe_code)]

#[path = "support/subsync.rs"]
mod support;

use std::{fs, process::Command};
use support::{Fixture, report, run};

fn base_command(fixture: &Fixture) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
    command.arg("subsync");
    command
        .current_dir(fixture.directory.path())
        .arg("--wav")
        .arg(&fixture.wav)
        .arg("--in")
        .arg(&fixture.subtitle)
        .arg("--no-fps-search");
    command
}

#[test]
fn rejects_normalized_diagnostics_aliases_before_writing_output() {
    let fixture = Fixture::new();
    fixture.write_subtitle("\n");

    let mut command = base_command(&fixture);
    command.args(["--out", "./aligned.srt", "--diagnostics", "aligned.srt"]);
    let result = run(command);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("different files"),
        "{result:?}"
    );
    assert!(!fixture.output.exists());

    let mut command = base_command(&fixture);
    command.args([
        "--out",
        "aligned.srt",
        "--json-report",
        "./report.json",
        "--diagnostics",
        "report.json",
    ]);
    let result = run(command);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("different files"),
        "{result:?}"
    );
    assert!(!fixture.output.exists());
    assert!(!fixture.receipt.exists());
}

#[cfg(windows)]
#[test]
fn rejects_windows_case_variant_diagnostics_aliases_before_writing_output() {
    let fixture = Fixture::new();
    fixture.write_subtitle("\n");

    let mut command = base_command(&fixture);
    command.args(["--out", "aligned.srt", "--diagnostics", "ALIGNED.SRT"]);
    let result = run(command);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("different files"),
        "{result:?}"
    );
    assert!(!fixture.output.exists());

    let mut command = base_command(&fixture);
    command.args([
        "--out",
        "aligned.srt",
        "--json-report",
        "report.json",
        "--diagnostics",
        "REPORT.JSON",
    ]);
    let result = run(command);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("different files"),
        "{result:?}"
    );
    assert!(!fixture.output.exists());
    assert!(!fixture.receipt.exists());
}

#[test]
fn rejects_missing_diagnostics_parent_before_writing_output() {
    let fixture = Fixture::new();
    fixture.write_subtitle("\n");

    let mut command = fixture.command();
    command.arg("--diagnostics").arg("missing_dir/diag.json");
    let result = run(command);
    assert!(!result.status.success());
    assert!(!fixture.output.exists());
    assert!(!fixture.receipt.exists());
}

#[cfg(unix)]
#[test]
fn rejects_dangling_symlinks_for_diagnostics_and_json_report_before_writing_output() {
    let fixture = Fixture::new();
    fixture.write_subtitle("\n");
    let missing = fixture.directory.path().join("absent");

    let diag_link = fixture.directory.path().join("diag-link.json");
    std::os::unix::fs::symlink(&missing, &diag_link).unwrap();
    let mut command = fixture.command();
    command.arg("--diagnostics").arg(&diag_link);
    let result = run(command);
    assert!(!result.status.success());
    assert_eq!(fs::read_link(&diag_link).unwrap(), missing);
    assert!(!missing.exists());
    assert!(!fixture.output.exists());
    assert!(!fixture.receipt.exists());

    let report_link = fixture.directory.path().join("report-link.json");
    std::os::unix::fs::symlink(&missing, &report_link).unwrap();
    let mut command = base_command(&fixture);
    command
        .arg("--out")
        .arg(&fixture.output)
        .arg("--json-report")
        .arg(&report_link);
    let result = run(command);
    assert!(!result.status.success());
    assert_eq!(fs::read_link(&report_link).unwrap(), missing);
    assert!(!missing.exists());
    assert!(!fixture.output.exists());
}

#[test]
fn writes_distinct_diagnostics_when_preflight_passes() {
    let fixture = Fixture::new();
    fixture.write_subtitle("\n");
    let diag = fixture.directory.path().join("diagnostics.json");

    let mut command = fixture.command();
    command.arg("--diagnostics").arg(&diag);
    let summary = report(run(command));
    assert_eq!(summary["cues_total"], 4);
    assert!(fixture.output.is_file());
    assert!(fixture.receipt.is_file());
    let parsed: serde_json::Value = serde_json::from_slice(&fs::read(&diag).unwrap()).unwrap();
    assert_eq!(parsed["cue_decisions"].as_array().unwrap().len(), 4);
}

#[test]
fn p115_one_sync_path_policy() {
    let fixture = Fixture::new();
    fixture.write_subtitle("\n");
    let directory = fixture.directory.path();
    std::fs::create_dir(directory.join("nested")).unwrap();
    for (alias, rejected) in [
        ("./chosen.srt", true),
        ("nested/../chosen.srt", true),
        ("CHOSEN.SRT", cfg!(windows)),
        ("absent.json", false),
    ] {
        for mode in ["subsync", "sync"] {
            let result = run({
                let mut command = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
                command
                    .current_dir(directory)
                    .env("REVAYAT_LOG_DIR", directory.join("logs"))
                    .args([mode, "--wav"])
                    .arg(&fixture.wav)
                    .arg("--in")
                    .arg(&fixture.subtitle)
                    .args(["--out", "chosen.srt", "--diagnostics", alias]);
                command
            });
            assert_eq!(
                result.status.success(),
                !rejected,
                "{mode} {alias}: {result:?}"
            );
            if !rejected {
                std::fs::remove_file(directory.join("chosen.srt")).unwrap();
                std::fs::remove_file(directory.join(alias)).unwrap();
            }
        }
    }
}
