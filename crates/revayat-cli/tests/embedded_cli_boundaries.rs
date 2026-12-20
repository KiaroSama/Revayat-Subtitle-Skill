#![forbid(unsafe_code)]

use anyhow::Result;
use revayat_cli::{cli::Command, commands, run_from};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs,
    path::Path,
    process::{Command as Process, Output},
};

macro_rules! cli {
    ($($arg:expr),+ $(,)?) => {
        run_from([OsStr::new("revayat-subtitle"), OsStr::new("--log-level"), OsStr::new("ERROR"), $(OsStr::new(&$arg)),+].iter().copied())
    };
}

const CUE: &str = "1\n00:00:01,000 --> 00:00:02,000\nDialogue.\n";

#[test]
fn embedded_prepare_build_keeps_pending_review_and_immutable_source() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let input = temp.path().join("primary.srt");
    let workspace = temp.path().join("work");
    fs::write(&input, CUE)?;
    assert_eq!(
        cli!(
            "prepare", &input, "--work", &workspace, "--series", "Test", "--season", "1"
        ),
        0
    );
    let archived = fs::read(workspace.join("sources/s0001.srt"))?;
    assert_eq!(archived, CUE.as_bytes());
    assert_eq!(cli!("status", "--work", &workspace), 1);
    assert_eq!(
        cli!("build", "--work", &workspace, "--output-format", "srt"),
        2
    );
    assert_eq!(fs::read(&input)?, archived);
    assert_eq!(fs::read(workspace.join("sources/s0001.srt"))?, archived);
    Ok(())
}

#[test]
fn translator_mode_reads_bom_and_requires_a_regular_donor() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let input = temp.path().join("primary.SRT");
    let donor = temp.path().join("another release.srt");
    let out = temp.path().join("worksheet.ASS");
    let original = format!("\u{feff}{CUE}");
    fs::write(&input, &original)?;
    fs::create_dir(&donor)?;
    assert_eq!(
        cli!("translator-ass", &input, "--out", &out, "--donor", &donor),
        2
    );
    assert!(!out.exists());
    fs::remove_dir(&donor)?;
    fs::write(&donor, CUE.replace("Dialogue.", "Alternative."))?;
    assert_eq!(cli!("convert", &input, "--out", &out, "--donor", &donor), 2);
    assert!(!out.exists());
    assert_eq!(
        cli!(
            "translator-ass",
            &input,
            "--out",
            &out,
            "--donor",
            &donor,
            "--source-comments"
        ),
        0
    );
    let worksheet = fs::read_to_string(&out)?;
    assert!(worksheet.contains("Dialogue."), "{worksheet}");
    assert!(worksheet.contains("Alternative."), "{worksheet}");
    assert_eq!(fs::read_to_string(&input)?, original);
    Ok(())
}

#[cfg(unix)]
#[test]
fn translator_mode_refuses_non_utf8_filenames_without_publishing() -> Result<()> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let temp = tempfile::tempdir()?;
    let input = temp.path().join("primary.srt");
    let output = temp.path().join("target.ass");
    fs::write(&input, CUE)?;
    let donor = temp
        .path()
        .join(OsString::from_vec(b"donor-\xff.srt".to_vec()));
    fs::write(&donor, CUE)?;
    assert_eq!(
        cli!(
            "translator-ass",
            &input,
            "--out",
            &output,
            "--donor",
            &donor
        ),
        2
    );
    let output = temp
        .path()
        .join(OsString::from_vec(b"target-\xff.ass".to_vec()));
    assert_eq!(cli!("convert", &input, "--out", &output), 2);
    assert!(!output.exists());
    assert!(!temp.path().join("target.ass").exists());
    assert_eq!(fs::read_to_string(input)?, CUE);
    assert_eq!(fs::read_to_string(donor)?, CUE);
    Ok(())
}

#[test]
fn lint_batch_reports_then_repairs_each_file_and_refuses_repeated_stdin() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let first = temp.path().join("first.txt");
    let second = temp.path().join("second.txt");
    fs::write(&first, "مي روم 123")?;
    fs::write(&second, "كار 456")?;
    assert_eq!(cli!("lint", "--check", "--style", &first, &second), 1);
    assert_eq!(fs::read_to_string(&first)?, "مي روم 123");
    assert_eq!(fs::read_to_string(&second)?, "كار 456");
    assert_eq!(cli!("lint", "--fix", "--in-place", &first, &second), 0);
    assert_eq!(fs::read_to_string(&first)?, "می\u{200c}روم ۱۲۳");
    assert_eq!(fs::read_to_string(&second)?, "کار ۴۵۶");
    assert_eq!(cli!("lint", "--check", "--json", &first, &second), 0);
    assert_eq!(cli!("lint", "--fix", "--in-place", "-"), 2);
    assert_eq!(cli!("lint", "-", "-"), 2);
    Ok(())
}

fn lint_check(root: &Path, inputs: &[&Path], json: bool) -> Result<Output> {
    let mut cmd = Process::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
    cmd.env("REVAYAT_LOG_DIR", root.join("logs"))
        .env("TEMP", root)
        .env("TMP", root)
        .env("TMPDIR", root)
        .args(["lint", "--check"]);
    if json {
        cmd.arg("--json");
    }
    Ok(cmd.args(inputs).output()?)
}

#[test]
fn p109_signal_truncated_lint() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("text.txt");
    for (text, changes, suggestions, hidden) in [
        ("كي\n".repeat(40), 40, 0, ""),
        ("كي\n".repeat(41), 41, 0, "1 additional line(s) hidden"),
        ("سلام — خداحافظ\n".repeat(30), 0, 30, ""),
        (
            "سلام — خداحافظ\n".repeat(31),
            0,
            31,
            "1 additional suggestion(s) hidden",
        ),
        ("كي ".repeat(41), 1, 0, ""),
        ("درود".into(), 0, 0, ""),
    ] {
        fs::write(&file, text)?;
        let output = lint_check(dir.path(), &[&file], false)?;
        let expected_status = i32::from(changes + suggestions > 0);
        assert_eq!(output.status.code(), Some(expected_status));
        let display = String::from_utf8(output.stdout)?;
        assert_eq!(
            display.contains("Rerun with --json"),
            !hidden.is_empty(),
            "{display}"
        );
        assert!(display.contains(hidden));
        let output = lint_check(dir.path(), &[&file], true)?;
        assert_eq!(output.status.code(), Some(expected_status));
        let raw = String::from_utf8(output.stdout)?;
        let report: Value = serde_json::from_str(&raw)?;
        assert!(!raw.contains("Rerun with --json"));
        assert_eq!(report["changes"].as_array().map(Vec::len), Some(changes));
        assert_eq!(
            report["suggestions"].as_array().map(Vec::len),
            Some(suggestions)
        );
    }
    Ok(())
}

#[test]
fn p113_lint_batch_memory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    let third = dir.path().join("third.txt");
    fs::write(&first, "مي روم 123")?;
    fs::write(&second, "سلام — خداحافظ")?;
    fs::write(&third, "درود")?;
    let mut expected = Vec::new();
    let inputs = [&*first, &*second, &*third];
    for input in inputs {
        let output = lint_check(dir.path(), &[input], true)?;
        let mut report: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(report.as_object().map(serde_json::Map::len), Some(3));
        report["file"] = json!(input);
        expected.push(report);
    }
    let output = lint_check(dir.path(), &inputs, true)?;
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout)?,
        json!(expected)
    );
    fs::remove_file(&third)?;
    let stopped = lint_check(dir.path(), &inputs, true)?;
    assert_eq!(stopped.status.code(), Some(2));
    assert!(stopped.stdout.is_empty());
    assert_eq!(fs::read_dir(dir.path())?.count(), 3);
    Ok(())
}

#[test]
fn lint_in_place_refuses_to_replace_read_only_input() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let input = temp.path().join("read-only.txt");
    fs::write(&input, "كي")?;
    let permissions = fs::metadata(&input)?.permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&input, read_only)?;
    let code = cli!("lint", "--fix", "--in-place", &input);
    fs::set_permissions(&input, permissions)?;
    assert_eq!(code, 2);
    assert_eq!(fs::read_to_string(&input)?, "كي");
    Ok(())
}

#[test]
fn lookup_formats_terms_and_rejects_a_directory_as_a_bank() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("word banks");
    fs::create_dir(&data)?;
    let idioms = data.join("idioms.tsv");
    let glossary = data.join("glossary.tsv");
    fs::write(&idioms, "star sailor\tدریانورد\tExample note\n")?;
    fs::write(&glossary, "captain\tناخدا\t\n")?;
    let query = temp.path().join("query.txt");
    fs::write(&query, "A captain meets a star sailor.")?;
    assert_eq!(cli!("lookup", "--data-dir", &data, "--file", &query), 0);
    assert_eq!(cli!("lookup", "--data-dir", &data, "--reverse", "ناخدا"), 0);
    assert_eq!(cli!("lookup", "--data-dir", &data, "unmatched phrase"), 0);
    fs::remove_file(&glossary)?;
    fs::create_dir(&glossary)?;
    assert_eq!(cli!("lookup", "--data-dir", &data, "--file", &query), 2);
    assert_eq!(
        fs::read_to_string(&query)?,
        "A captain meets a star sailor."
    );
    assert!(glossary.is_dir());
    Ok(())
}

#[test]
fn rubric_command_distinguishes_known_missing_and_invalid_answers() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let answers = temp.path().join("answers.json");
    let rubric: Vec<Value> = serde_json::from_str(include_str!("../../../evaluation/cases.json"))?;
    let mut all = serde_json::Map::new();
    for case in &rubric {
        let id = case["id"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing rubric ID"))?;
        all.insert(id.into(), case["accepted"][0].clone());
    }
    fs::write(&answers, serde_json::to_vec(&all)?)?;
    assert_eq!(cli!("score", "--answers", &answers), 0);
    all.remove("honorific");
    fs::write(&answers, serde_json::to_vec(&all)?)?;
    assert_eq!(cli!("score", "--answers", &answers), 1);
    fs::write(&answers, serde_json::to_vec(&json!({"honorific":42}))?)?;
    assert_eq!(cli!("score", "--answers", &answers), 2);
    Ok(())
}

#[test]
fn execute_rejects_negative_deadline_before_launch_and_reports_missing_ffmpeg() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let missing = temp.path().join("missing-ffmpeg");
    let error = commands::execute(Command::Supervise {
        timeout: -1.0,
        command: vec![missing.to_string_lossy().into_owned()],
    })
    .expect_err("negative deadline must fail");
    assert!(error.to_string().contains("timeout"), "{error}");
    assert_eq!(
        commands::execute(Command::Doctor {
            ffmpeg: Some(missing.to_string_lossy().into_owned()),
        })?,
        1
    );
    Ok(())
}

#[test]
fn install_dry_run_discovers_checkout_and_respects_explicit_source() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let project = temp.path().join("project");
    let source = temp.path().join("incomplete source");
    fs::create_dir(&project)?;
    fs::create_dir(&source)?;
    assert_eq!(
        cli!(
            "install",
            "--scope",
            "project",
            "--agent",
            "codex",
            "--path",
            &project,
            "--dry-run"
        ),
        0
    );
    assert_eq!(
        cli!(
            "install",
            "--scope",
            "project",
            "--agent",
            "codex",
            "--path",
            &project,
            "--source",
            &source,
            "--dry-run"
        ),
        2
    );
    assert_eq!(fs::read_dir(&project)?.count(), 0);
    assert_eq!(fs::read_dir(&source)?.count(), 0);
    Ok(())
}
