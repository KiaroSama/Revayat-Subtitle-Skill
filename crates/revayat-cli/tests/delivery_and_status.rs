#![forbid(unsafe_code)]

#[path = "support/delivery.rs"]
mod delivery;

use anyhow::{Result, anyhow};
use delivery::{SOURCE, Work, assert_status, command, read, report, snapshot, write};
use revayat_core::{
    render::{
        renderer::{self, RenderEvidence},
        sampling,
    },
    runtime::digest_bytes,
    subtitle_formats::document,
};
use serde_json::{Value, json};
#[cfg(windows)]
use std::process::{Command, Stdio};
use std::{fs, path::Path, process::Output};

const PNG: &str = "89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de0000000c49444154789c63606060000000040001f61738550000000049454e44ae426082";

impl Work {
    fn build(&self) -> Result<Value> {
        report(self.run(&["build", "--work", "work"])?, 0)
    }
    fn status(&self) -> Result<Output> {
        self.run(&["status", "--work", "work"])
    }

    fn evidence(&self, approve: bool) -> Result<Value> {
        self.complete()?;
        let manifest = self.build()?;
        let build = build_path(&manifest);
        let episode = &manifest["episodes"][0];
        let doc = document::parse(
            &fs::read_to_string(build.join(episode["file"].as_str().expect("subtitle path")))?,
            "ass",
        )
        .map_err(|e| anyhow!(e))?;
        let folder = "renders/S01E01-synthetic";
        fs::create_dir_all(build.join(folder))?;
        let png = hex::decode(PNG)?;
        let mut frames = sampling::samples(
            &doc,
            true,
            &sampling::changed_indices(episode).map_err(|e| anyhow!(e))?,
        )
        .map_err(|e| anyhow!(e))?;
        for (index, frame) in frames.iter_mut().enumerate() {
            let filename = format!("{folder}/frame-{:04}.png", index + 1);
            fs::write(build.join(&filename), &png)?;
            frame["file"] = json!(filename);
            frame["width"] = json!(1);
            frame["height"] = json!(1);
            frame["sha256"] = json!(digest_bytes(&png));
        }
        let recipe = json!({"sampler":sampling::SAMPLER_VERSION,"profile":"rgb24-v1","fonts":[],
            "requested_fonts":sampling::requested_fonts(&doc).map_err(|e| anyhow!(e))?,"video":null,
            "renderer":{"name":"authored-fixture","version":"synthetic; not executed","bytes":0,"sha256":digest_bytes(b"")}});
        renderer::write_evidence(
            build,
            &RenderEvidence {
                manifest: &manifest,
                episode,
                document: &doc,
                frames: &frames,
                all_cues: true,
                recipe: &recipe,
            },
        )
        .map_err(|e| anyhow!(e))?;
        if approve {
            let path = build.join("renders/S01E01.json");
            let mut review = read(&path)?;
            for frame in review["frames"].as_array_mut().expect("render frames") {
                frame["reviewed"] = json!(true);
                frame["note"] = json!("Synthetic mechanical gate fixture");
            }
            write(&path, &review)?;
        }
        Ok(manifest)
    }
}

fn build_path(data: &Value) -> &Path {
    Path::new(data["build"].as_str().expect("build path"))
}

#[test]
fn prepare_records_both_source_cues_and_preserves_input() -> Result<()> {
    let w = Work::prepare()?;
    let sheet = read(&w.work().join("worksheets/s0001.json"))?;
    assert_eq!(sheet.as_array().map(Vec::len), Some(2));
    assert_eq!(sheet[0]["source_text"], "First source line");
    assert_eq!(sheet[1]["reviewed"], false);
    assert_eq!(fs::read_to_string(w.root().join("S01E01.srt"))?, SOURCE);
    Ok(())
}

#[test]
fn build_refuses_unreviewed_worksheet_without_creating_edition() -> Result<()> {
    let w = Work::prepare()?;
    let before = snapshot(&w.work())?;
    assert_status(&w.run(&["build", "--work", "work"])?, 2);
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn build_is_repeatable_and_does_not_rewrite_source_or_review() -> Result<()> {
    let w = Work::prepare()?;
    w.complete()?;
    let before = snapshot(&w.work())?;
    let first = w.build()?;
    let again = w.build()?;
    assert_eq!(first["identity"], again["identity"]);
    assert_eq!(first["reviewed_cues"], 2);
    let after = snapshot(&w.work())?;
    for (path, bytes) in before {
        assert_eq!(after.get(&path), Some(&bytes));
    }
    Ok(())
}

#[test]
fn convert_writes_ass_with_bold_italics_and_default_font() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::write(
        scratch.path().join("source.srt"),
        SOURCE.replace("First source line", "<b>پررنگ</b> <i>مورب</i>"),
    )?;
    let output = command(scratch.path())
        .args(["convert", "source.srt", "--out", "out.ass"])
        .output()?;
    assert_eq!(report(output, 0)?["cues"], 2);
    let ass = fs::read_to_string(scratch.path().join("out.ass"))?;
    for mark in ["B Koodak", r"{\fe-1\b1}", r"{\i1}", "پررنگ", "مورب"] {
        assert!(ass.contains(mark), "missing {mark}");
    }
    Ok(())
}

#[test]
fn translator_ass_keeps_source_for_review_and_accepts_paths_with_spaces() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::write(scratch.path().join("source file.srt"), SOURCE)?;
    let output = command(scratch.path())
        .args([
            "translator-ass",
            "source file.srt",
            "--out",
            "draft file.ass",
        ])
        .output()?;
    assert_eq!(report(output, 0)?["cues"], 2);
    let text = fs::read_to_string(scratch.path().join("draft file.ass"))?;
    assert!(text.contains("First source line"));
    assert!(text.contains("Second source line"));
    Ok(())
}

#[test]
fn status_pending_leaves_import_unchanged() -> Result<()> {
    let w = Work::prepare()?;
    let before = snapshot(&w.work())?;
    let pending = report(w.status()?, 1)?;
    assert_eq!(pending["pending_cues"], 2);
    assert_eq!(pending["state"], "pending");
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn status_current_build_without_render_is_pending() -> Result<()> {
    let w = Work::prepare()?;
    w.complete()?;
    let build = w.build()?;
    let status = report(w.status()?, 1)?;
    assert_eq!(status["editions"][0]["identity"], build["identity"]);
    assert_eq!(status["editions"][0]["visual_pending"], 1);
    assert_eq!(status["pending_cues"], 0);
    Ok(())
}

#[test]
fn status_with_render_but_without_approval_is_pending() -> Result<()> {
    let w = Work::prepare()?;
    w.evidence(false)?;
    let status = report(w.status()?, 1)?;
    assert!(
        status["editions"][0]["visual_pending"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    Ok(())
}

#[test]
fn status_complete_is_read_only_and_does_not_certify_translation() -> Result<()> {
    let w = Work::prepare()?;
    w.evidence(true)?;
    let before = snapshot(&w.work())?;
    let status = report(w.status()?, 0)?;
    assert_eq!(status["state"], "complete");
    assert_eq!(status["linguistic_quality_certified"], false);
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn status_detects_changed_source_hash_without_rewriting_workspace() -> Result<()> {
    let w = Work::prepare()?;
    let project = read(&w.work().join("project.json"))?;
    let relative = project["sources"][0]["file"].as_str().expect("source file");
    fs::write(w.work().join(relative), SOURCE.replace("First", "Changed"))?;
    let before = snapshot(&w.work())?;
    assert_status(&w.status()?, 2);
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn changed_review_mapping_invalidates_status() -> Result<()> {
    let w = Work::prepare()?;
    let path = w.work().join("worksheets/s0001.json");
    let mut sheet = read(&path)?;
    sheet.as_array_mut().expect("rows").swap(0, 1);
    write(&path, &sheet)?;
    let before = snapshot(&w.work())?;
    assert_status(&w.status()?, 2);
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn glossary_change_marks_previously_reviewed_edition_stale() -> Result<()> {
    let w = Work::prepare()?;
    w.evidence(true)?;
    let path = w.work().join("glossary.json");
    let mut glossary = read(&path)?;
    glossary["research"][0]["note"] = json!("Updated source note");
    write(&path, &glossary)?;
    let status = report(w.status()?, 1)?;
    assert_eq!(status["editions"][0]["state"], "stale");
    Ok(())
}

#[test]
fn qa_reports_reviewed_frames_without_writing_changes() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let before = snapshot(&w.work())?;
    let output = command(w.root())
        .args(["qa", "--build"])
        .arg(build_path(&build))
        .output()?;
    let qa = report(output, 0)?;
    assert_eq!(qa["ok"], true);
    assert_eq!(qa["reviewed_cues"], 2);
    assert_eq!(qa["sync_verified"], false);
    assert_eq!(qa["sync_verified_episodes"], json!([]));
    assert!(qa["reviewed_frames"].as_u64().is_some_and(|n| n >= 2));
    assert_eq!(snapshot(&w.work())?, before);
    Ok(())
}

#[test]
fn delivery_verifies_matching_sync_receipts_and_refuses_stale_ones() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let path = build_path(&build);
    fs::create_dir(path.join("sync"))?;
    let receipt = path.join("sync/S01E01.json");
    let mut data = json!({
        "receipt_version": 1,
        "subtitle_out_sha256": build["episodes"][0]["sha256"],
    });
    write(&receipt, &data)?;
    let qa = || command(w.root()).args(["qa", "--build"]).arg(path).output();
    let checked = report(qa()?, 0)?;
    assert_eq!(checked["sync_verified"], true);
    assert_eq!(checked["sync_verified_episodes"], json!(["S01E01"]));
    let packaged = report(package(&w, &build, &w.root().join("verified.zip"))?, 0)?;
    assert_eq!(packaged["sync_verified"], true);

    data["subtitle_out_sha256"] = json!("0".repeat(64));
    write(&receipt, &data)?;
    let output = qa()?;
    assert_status(&output, 2);
    assert!(String::from_utf8(output.stderr)?.contains("Stale sync receipt"));
    Ok(())
}

fn package(w: &Work, build: &Value, out: &Path) -> Result<Output> {
    Ok(command(w.root())
        .args(["package", "--build"])
        .arg(build_path(build))
        .arg("--out")
        .arg(out)
        .output()?)
}

#[test]
fn package_produces_repeatable_zip_inside_sub_and_refuses_clobber() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let first = w.root().join("requested leaf.zip");
    let second = w.root().join("delivery again.zip");
    report(package(&w, &build, &first)?, 0)?;
    let bytes = fs::read(&first)?;
    assert!(bytes.starts_with(b"PK\x03\x04"));
    assert!(
        bytes
            .windows(b"Sub/S01E01.ass".len())
            .any(|w| w == b"Sub/S01E01.ass")
    );
    report(package(&w, &build, &second)?, 0)?;
    assert_eq!(fs::read(second)?, bytes);
    assert_status(&package(&w, &build, &first)?, 2);
    assert_eq!(fs::read(first)?, bytes);
    Ok(())
}

#[test]
fn zip_preserves_already_existing_competing_file() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let out = w.root().join("competing.zip");
    fs::write(&out, b"foreign archive")?;
    let result = package(&w, &build, &out)?;
    assert_status(&result, 2);
    assert!(String::from_utf8(result.stderr)?.contains("already exists"));
    assert_eq!(fs::read(out)?, b"foreign archive");
    Ok(())
}

#[test]
fn package_rejects_non_zip_and_allows_retry_under_a_new_name() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let out = w.root().join("wrong.txt");
    assert_status(&package(&w, &build, &out)?, 2);
    assert!(!out.exists());
    report(package(&w, &build, &w.root().join("right.zip"))?, 0)?;
    Ok(())
}

#[test]
fn unapproved_render_does_not_publish_partial_archive() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(false)?;
    let out = w.root().join("unapproved.zip");
    assert_status(&package(&w, &build, &out)?, 2);
    assert!(!out.exists());
    assert!(
        !fs::read_dir(w.root())?
            .filter_map(std::result::Result::ok)
            .any(|e| e.file_name().to_string_lossy().starts_with(".package-"))
    );
    Ok(())
}

#[test]
fn f13_dangling_output_link_never_redirects_package() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let link = w.root().join("requested.zip");
    let missing = w.root().join("not-created.zip");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&missing, &link)?;
    #[cfg(windows)]
    {
        fs::create_dir(&missing)?;
        let created = Command::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()))
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&missing)
            .stdin(Stdio::null())
            .output()?;
        assert!(
            created.status.success(),
            "{}",
            String::from_utf8_lossy(&created.stderr)
        );
        fs::remove_dir(&missing)?;
    }
    assert!(fs::symlink_metadata(&link).is_ok());
    assert!(!link.exists());
    let output = package(&w, &build, &link)?;
    assert_status(&output, 2);
    assert!(String::from_utf8(output.stderr)?.contains("already exists"));
    assert_eq!(fs::read_link(link)?, missing);
    assert!(!missing.exists());
    Ok(())
}

#[test]
fn changed_render_bytes_make_status_invalid_and_keep_archive_absent() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    fs::write(
        build_path(&build).join("renders/S01E01-synthetic/frame-0001.png"),
        b"not a png",
    )?;
    assert_status(&w.status()?, 2);
    let out = w.root().join("broken.zip");
    assert_status(&package(&w, &build, &out)?, 2);
    assert!(!out.exists());
    Ok(())
}

#[test]
fn integer_review_flag_cannot_approve_frame() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let path = build_path(&build).join("renders/S01E01.json");
    let mut data = read(&path)?;
    data["frames"][0]["reviewed"] = json!(1);
    write(&path, &data)?;
    assert_status(&package(&w, &build, &w.root().join("wrong.zip"))?, 2);
    Ok(())
}

#[test]
fn separate_identical_frames_pass_but_hardlinked_frames_fail() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let out = w.root().join("separate.zip");
    report(package(&w, &build, &out)?, 0)?;
    let dir = build_path(&build).join("renders/S01E01-synthetic");
    let second = dir.join("frame-0002.png");
    fs::remove_file(&second)?;
    fs::hard_link(dir.join("frame-0001.png"), &second)?;
    let refused = package(&w, &build, &w.root().join("aliased.zip"))?;
    assert_status(&refused, 2);
    assert!(String::from_utf8(refused.stderr)?.contains("aliased"));
    Ok(())
}

#[test]
fn p097_status_snapshot() -> Result<()> {
    let w = Work::prepare()?;
    let build = w.evidence(true)?;
    let alternate = report(
        w.run(&["build", "--work", "work", "--output-format", "srt"])?,
        0,
    )?;
    let baseline = report(w.status()?, 0)?;
    assert_eq!(baseline, report(w.status()?, 0)?);
    let editions = baseline["editions"].as_array().expect("edition list");
    assert_eq!(editions.len(), 2);
    assert!(
        editions
            .iter()
            .any(|row| row["identity"] == build["identity"] && row["state"] == "complete")
    );
    assert!(
        editions
            .iter()
            .any(|row| row["identity"] == alternate["identity"] && row["state"] == "pending")
    );
    let evidence = read(&build_path(&build).join("renders/S01E01.json"))?;
    let png = build_path(&build).join(evidence["frames"][0]["file"].as_str().expect("image"));
    let previous = fs::read(&png)?;
    fs::write(&png, b"changed")?;
    assert_status(&w.status()?, 2);
    fs::write(&png, previous)?;
    assert_eq!(baseline, report(w.status()?, 0)?);
    let original = w.work().join("sources/s0001.srt");
    fs::write(original, SOURCE.replace("First", "Changed"))?;
    assert_status(&w.status()?, 2);
    Ok(())
}
