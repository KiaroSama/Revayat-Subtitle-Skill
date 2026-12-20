#![forbid(unsafe_code)]

#[path = "support/delivery.rs"]
mod delivery;

use anyhow::Result;
use delivery::{Work, assert_status, command, read, report, snapshot, write};
use revayat_core::runtime::digest_bytes;
use serde_json::{Value, json};
use std::{fs, process::Output};

impl Work {
    fn handoff(&self) -> Result<Output> {
        self.run(&[
            "handoff",
            "--work",
            "work",
            "--assignment",
            "assignment.json",
            "--result",
            "result.json",
        ])
    }

    fn proposals(&self) -> Result<(Value, Value)> {
        self.complete()?;
        let project = read(&self.work().join("project.json"))?;
        let sheet = read(&self.work().join("worksheets/s0001.json"))?;
        let assignment = json!({"version":1,"id":"worker-a","source":"s0001","episode":"S01E01",
            "source_sha256":project["sources"][0]["sha256"],
            "glossary_sha256":digest_bytes(&fs::read(self.work().join("glossary.json"))?),
            "assigned_ids":[sheet[0]["id"]],"context_ids":[sheet[1]["id"]]});
        let result = json!({"version":1,"assignment_id":"worker-a","status":"complete",
            "source_sha256":assignment["source_sha256"],"glossary_sha256":assignment["glossary_sha256"],"rows":[sheet[0]]});
        write(&self.root().join("assignment.json"), &assignment)?;
        write(&self.root().join("result.json"), &result)?;
        Ok((assignment, result))
    }
}

#[test]
fn complete_handoff_is_not_imported_or_certified() -> Result<()> {
    let w = Work::prepare()?;
    w.proposals()?;
    let before = snapshot(&w.work())?;
    let result = report(w.handoff()?, 0)?;
    assert_eq!(result["coordinator_review_required"], true);
    assert_eq!(result["linguistic_quality_certified"], false);
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn pending_handoff_returns_one_and_does_not_import() -> Result<()> {
    let w = Work::prepare()?;
    let (_, mut result) = w.proposals()?;
    result["status"] = json!("pending");
    result["rows"][0]["reviewed"] = json!(false);
    result["rows"][0]["text"] = Value::Null;
    write(&w.root().join("result.json"), &result)?;
    let before = snapshot(&w.work())?;
    assert_eq!(report(w.handoff()?, 1)?["pending_rows"], 1);
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

fn bad_result(mutate: impl FnOnce(&mut Value)) -> Result<()> {
    let w = Work::prepare()?;
    let (_, mut proposal) = w.proposals()?;
    mutate(&mut proposal);
    write(&w.root().join("result.json"), &proposal)?;
    let before = snapshot(&w.work())?;
    let output = w.handoff()?;
    assert_status(&output, 2);
    let error = String::from_utf8(output.stderr)?;
    assert!(!error.contains("First source line"));
    assert!(!error.contains("changed private body"));
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn handoff_rejects_stale_glossary_digest() -> Result<()> {
    bad_result(|v| v["glossary_sha256"] = json!("0".repeat(64)))
}
#[test]
fn handoff_rejects_stale_source_digest() -> Result<()> {
    bad_result(|v| v["source_sha256"] = json!("0".repeat(64)))
}
#[test]
fn handoff_rejects_missing_assigned_row() -> Result<()> {
    bad_result(|v| v["rows"] = json!([]))
}
#[test]
fn handoff_rejects_edit_to_context_only_row() -> Result<()> {
    bad_result(|v| v["rows"][0]["id"] = json!("s0001:c000002"))
}
#[test]
fn handoff_rejects_unknown_fields() -> Result<()> {
    bad_result(|v| v["extra"] = json!(true))
}
#[test]
fn handoff_rejects_boolean_status() -> Result<()> {
    bad_result(|v| v["status"] = json!(true))
}
#[test]
fn handoff_rejects_modified_source_body() -> Result<()> {
    bad_result(|v| v["rows"][0]["source_text"] = json!("changed private body"))
}
#[test]
fn handoff_rejects_duplicate_result_row() -> Result<()> {
    bad_result(|v| v["rows"] = json!([v["rows"][0], v["rows"][0]]))
}

#[test]
fn handoff_rejects_a_self_referential_alternate() -> Result<()> {
    bad_result(|v| {
        let row = &mut v["rows"][0];
        row["action"] = json!("alternate");
        row["note"] = json!("Duplicate source wording");
        row["text"] = Value::Null;
        row["links"] = json!([row["id"]]);
    })
}

#[test]
fn handoff_rejects_exclusion_without_an_editorial_note() -> Result<()> {
    bad_result(|v| {
        v["rows"][0]["action"] = json!("credit");
        v["rows"][0]["text"] = Value::Null;
        v["rows"][0]["note"] = json!("");
    })
}

#[test]
fn handoff_rejects_timing_change_without_a_note() -> Result<()> {
    bad_result(|v| v["rows"][0]["start_ms"] = json!(1100))
}

#[test]
fn handoff_rejects_overlapping_assignments_before_results() -> Result<()> {
    let w = Work::prepare()?;
    let (mut assignment, _) = w.proposals()?;
    assignment["id"] = json!("worker-b");
    write(&w.root().join("second.json"), &assignment)?;
    let output = w.run(&[
        "handoff",
        "--work",
        "work",
        "--assignment",
        "assignment.json",
        "--assignment",
        "second.json",
        "--result",
        "result.json",
    ])?;
    assert_status(&output, 2);
    assert!(String::from_utf8(output.stderr)?.contains("overlap"));
    Ok(())
}

#[test]
fn doctor_returns_not_ready_for_missing_ffmpeg() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let output = command(scratch.path())
        .args(["doctor", "--ffmpeg", "missing-ffmpeg.exe"])
        .output()?;
    assert_eq!(report(output, 1)?["ready"], false);
    Ok(())
}

#[test]
fn lint_fix_normalizes_arabic_letter_forms_in_place() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let input = scratch.path().join("letters.txt");
    fs::write(&input, "ي ك")?;
    assert_status(
        &command(scratch.path())
            .args(["lint", "--fix", "--in-place", "letters.txt"])
            .output()?,
        0,
    );
    assert_eq!(fs::read_to_string(input)?, "ی ک");
    Ok(())
}

#[test]
fn lookup_json_uses_explicit_glossary_for_canon_term() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::write(scratch.path().join("glossary.tsv"), "word\tمعنی\n")?;
    fs::write(scratch.path().join("idioms.tsv"), "term\tمعنا\n")?;
    let output = command(scratch.path())
        .args(["lookup", "--json", "--data-dir", ".", "word"])
        .output()?;
    assert!(report(output, 0)?.to_string().contains("معنی"));
    Ok(())
}

#[test]
fn score_reports_missing_answers_without_certification() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::write(scratch.path().join("answers.json"), "{}")?;
    let output = command(scratch.path())
        .args(["score", "--answers", "answers.json"])
        .output()?;
    let value = report(output, 1)?;
    assert_eq!(value["linguistic_quality_certified"], false);
    assert!(
        value["counts"]["missing"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    Ok(())
}

#[test]
fn install_help_exposes_explicit_recovery_and_uninstall() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let output = command(scratch.path())
        .args(["install", "--help"])
        .output()?;
    assert_status(&output, 0);
    let text = String::from_utf8(output.stdout)?;
    for flag in ["--agent", "--recovery-dir", "--recover", "--uninstall"] {
        assert!(text.contains(flag));
    }
    Ok(())
}

#[test]
fn sync_help_exposes_audio_source_and_report_flags() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let output = command(scratch.path()).args(["sync", "--help"]).output()?;
    assert_status(&output, 0);
    let text = String::from_utf8(output.stdout)?;
    for flag in [
        "--wav",
        "--video",
        "--json-report",
        "--audio-stream",
        "--diagnostics",
    ] {
        assert!(text.contains(flag), "no {flag} in {text}");
    }
    Ok(())
}

#[test]
fn version_prints_the_v3_release_without_a_log() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let output = command(scratch.path()).arg("--version").output()?;
    assert_status(&output, 0);
    assert_eq!(
        String::from_utf8(output.stdout)?.trim(),
        concat!("revayat-subtitle ", env!("CARGO_PKG_VERSION"))
    );
    assert!(!scratch.path().join("logs").exists());
    Ok(())
}

#[test]
fn supervise_can_forward_version_output_from_a_real_cli_child() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let output = command(scratch.path())
        .args([
            "supervise",
            "--timeout",
            "10",
            "--",
            env!("CARGO_BIN_EXE_revayat-subtitle"),
            "--version",
        ])
        .output()?;
    assert_status(&output, 0);
    assert_eq!(
        String::from_utf8(output.stdout)?.trim(),
        concat!("revayat-subtitle ", env!("CARGO_PKG_VERSION"))
    );
    Ok(())
}

#[test]
fn p069_handoff_pending_count() -> Result<()> {
    let w = Work::prepare()?;
    let (_, mut result) = w.proposals()?;
    let worksheet = w.work().join("worksheets/s0001.json");
    let mut original = read(&worksheet)?;
    original[1]["reviewed"] = json!(false);
    original[1]["text"] = Value::Null;
    write(&worksheet, &original)?;
    let context = format!("s0001:{}", original[1]["id"].as_str().unwrap());
    result["status"] = json!("pending");
    result["rows"][0]["text"] = Value::Null;
    result["rows"][0]["links"] = json!([context]);
    write(&w.root().join("result.json"), &result)?;
    assert_eq!(report(w.handoff()?, 1)?["pending_rows"], 1);
    assert_eq!(read(&worksheet)?, original);

    let mut linked = original.clone();
    linked[1]["reviewed"] = json!(true);
    linked[1]["links"] = json!([format!(
        "s0001:{}",
        result["rows"][0]["id"].as_str().unwrap()
    )]);
    write(&worksheet, &linked)?;
    assert_eq!(report(w.handoff()?, 1)?["pending_rows"], 2);
    write(&worksheet, &original)?;

    result["status"] = json!("complete");
    result["rows"][0]["text"] = json!("Authored translation");
    write(&w.root().join("result.json"), &result)?;
    let report_pending = report(w.handoff()?, 1)?;
    assert_eq!(report_pending["assignments"][0]["pending_rows"], 0);
    assert_eq!(report_pending["pending_rows"], 1);

    original[1]["reviewed"] = json!(true);
    original[1]["text"] = json!("Context translation");
    write(&worksheet, &original)?;
    assert_eq!(report(w.handoff()?, 0)?["pending_rows"], 0);
    result["rows"][0]["links"] = json!([format!(
        "s0001:{}",
        result["rows"][0]["id"].as_str().unwrap()
    )]);
    write(&w.root().join("result.json"), &result)?;
    assert_status(&w.handoff()?, 2);
    assert_eq!(read(&worksheet)?, original);
    Ok(())
}

#[test]
fn p096_handoff_index() -> Result<()> {
    let w = Work::prepare()?;
    let (first, result) = w.proposals()?;
    let a_path = w.root().join("assignment.json");
    let a_result = w.root().join("result.json");
    let b_path = w.root().join("assignment-b.json");
    let b_result = w.root().join("result-b.json");
    let mut second = first.clone();
    second["id"] = json!("worker-b");
    second["assigned_ids"] = first["context_ids"].clone();
    second["context_ids"] = first["assigned_ids"].clone();
    let mut proposal = result.clone();
    proposal["assignment_id"] = second["id"].clone();
    let rows = read(&w.work().join("worksheets/s0001.json"))?;
    proposal["rows"] = json!([rows[1]]);
    write(&b_path, &second)?;
    write(&b_result, &proposal)?;
    let review = |results: [&std::path::Path; 2]| {
        revayat_core::handoff::review_handoff(
            &w.work(),
            &[a_path.clone(), b_path.clone()],
            &results.map(std::path::Path::to_owned),
        )
    };
    let order = [a_result.as_path(), b_result.as_path()];
    let forward = review(order).map_err(anyhow::Error::msg)?;
    assert_eq!(
        forward,
        review([order[1], order[0]]).map_err(anyhow::Error::msg)?
    );
    assert_eq!(forward["assignments"].as_array().unwrap().len(), 2);
    assert!(forward["assignments"][0].get("context_ids").is_none());
    second["context_ids"] = second["assigned_ids"].clone();
    write(&b_path, &second)?;
    assert!(review(order).unwrap_err().contains("coverage/context"));
    Ok(())
}
