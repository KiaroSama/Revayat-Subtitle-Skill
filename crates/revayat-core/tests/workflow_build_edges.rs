use revayat_core::{
    publication::{publish_bytes, rename_noreplace},
    render::delivery,
    runtime::{digest_bytes, files},
    workflow::{
        import::{self, ImportOptions},
        workspace,
    },
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use zip::{ZipWriter, write::SimpleFileOptions};

type Check = Result<(), String>;
const SOURCE: &str = "1\n00:00:01,000 --> 00:00:03,000\nPlain dialogue\n";

fn err<T: std::fmt::Debug>(result: Result<T, String>, expected: &str) {
    let error = result.expect_err(expected);
    assert!(
        error.contains(expected),
        "{error:?} must contain {expected:?}"
    );
}
fn write(path: &Path, data: impl AsRef<[u8]>) -> Check {
    fs::write(path, data).map_err(|e| e.to_string())
}

fn prepare(inputs: &[PathBuf], work: &Path) -> Result<Value, String> {
    import::prepare(
        inputs,
        work,
        &ImportOptions {
            series: "Fixture",
            season: 1,
            encoding: "utf-8",
            glossary: None,
            language: "en",
            output_format: "ass",
        },
    )
}
fn reviewed(root: &Path, bodies: &[&str], alternates: bool) -> Result<PathBuf, String> {
    let mut inputs = Vec::new();
    for (i, body) in bodies.iter().enumerate() {
        let path = root.join(format!("input {i}.srt"));
        write(&path, body)?;
        inputs.push(path);
    }
    let work = root.join("work");
    prepare(&inputs, &work)?;
    let mut metadata = workspace::read_record(&work, "project.json")?;
    let mut episodes = Vec::new();
    for (i, source) in metadata["sources"]
        .as_array()
        .ok_or("sources")?
        .iter()
        .enumerate()
    {
        let id = source["id"].as_str().ok_or("source id")?;
        if !alternates || i == 0 {
            episodes.push(
                json!({"id":format!("S01E{:02}",i+1),"base":id,"comparison":"Authored fixture"}),
            );
        }
        let sheet = format!("worksheets/{id}.json");
        let mut rows = workspace::read_record(&work, &sheet)?;
        for row in rows.as_array_mut().ok_or("worksheet array")? {
            row["reviewed"] = json!(true);
            row["action"] = json!("preserve");
        }
        files::write_json(&work.join(sheet), &rows)?;
    }
    if alternates {
        episodes[0]["alternates"] = json!(["s0002"]);
    }
    metadata["episodes"] = json!(episodes);
    files::write_json(&work.join("project.json"), &metadata)?;
    files::write_json(
        &work.join("glossary.json"),
        &json!({"series":"Fixture","terms_reviewed":true,"terms":[],"research":[{"url":"https://example.org/fixture","note":"Authored mechanical test"}]}),
    )?;
    Ok(work)
}
fn build_path(built: &Value) -> Result<PathBuf, String> {
    Ok(PathBuf::from(built["build"].as_str().ok_or("build dir")?))
}

#[test]
fn existing_workspace_and_edition_remain_unchanged() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path(), &[SOURCE], false)?;
    let stored = work.join("sources/s0001.srt");
    let extra = root.path().join("extra.srt");
    write(&extra, SOURCE.replace("Plain", "New"))?;
    err(prepare(&[extra], &work), "already exists");
    let built = workspace::build(&work, None)?;
    let path = build_path(&built)?.join("Sub/S01E01.ass");
    let before = fs::read(&path).map_err(|e| e.to_string())?;
    assert_eq!(workspace::build(&work, None)?, built);
    assert_eq!(fs::read(path).map_err(|e| e.to_string())?, before);
    assert_eq!(
        fs::read(stored).map_err(|e| e.to_string())?,
        SOURCE.as_bytes()
    );
    Ok(())
}

#[test]
fn no_replace_publisher_does_not_take_existing_empty_directory() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let stage = root.path().join("stage");
    let target = root.path().join("edition");
    for path in [&stage, &target] {
        fs::create_dir(path).map_err(|e| e.to_string())?;
    }
    write(&stage.join("marker"), b"authored bytes")?;
    let error = rename_noreplace(&stage, &target).expect_err("occupied target");
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert!(
        fs::read_dir(&target)
            .map_err(|e| e.to_string())?
            .next()
            .is_none()
    );
    assert_eq!(
        fs::read(stage.join("marker")).map_err(|e| e.to_string())?,
        b"authored bytes"
    );
    Ok(())
}

#[test]
fn publish_bytes_does_not_replace_existing_contents() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dst = root.path().join("edition.ass");
    publish_bytes(&dst, b"original").map_err(|e| e.to_string())?;
    assert_eq!(
        publish_bytes(&dst, b"replacement").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(dst).map_err(|e| e.to_string())?, b"original");
    Ok(())
}

#[test]
fn late_episode_failure_leaves_edition_unpublished_and_review_retryable() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(
        root.path(),
        &[
            SOURCE,
            &SOURCE.replace("Plain dialogue", "<small>Requires repair</small>"),
        ],
        false,
    )?;
    err(workspace::build(&work, None), "markup");
    assert!(!work.join("builds").exists());
    let sheet = "worksheets/s0002.json";
    let mut rows = workspace::read_record(&work, sheet)?;
    rows[0]["text"] = json!("Repaired dialogue");
    rows[0]["action"] = json!("edit");
    rows[0]["structure_note"] = json!("Adapt decoder syntax");
    files::write_json(&work.join(sheet), &rows)?;
    let built = workspace::build(&work, None)?;
    assert_eq!(built["episodes"].as_array().ok_or("episodes")?.len(), 2);
    assert_eq!(workspace::build(&work, None)?, built);
    assert_eq!(workspace::read_record(&work, sheet)?, rows);
    Ok(())
}

#[test]
fn changed_edition_readback_is_refused_instead_of_overwritten() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path(), &[SOURCE], false)?;
    let built = workspace::build(&work, None)?;
    let dir = build_path(&built)?;
    let subtitle = dir.join("Sub/S01E01.ass");
    let mut body = fs::read(&subtitle).map_err(|e| e.to_string())?;
    let end = body.len() - 2;
    body[end] ^= 1;
    write(&subtitle, &body)?;
    err(workspace::build(&work, None), "modified");
    err(delivery::load_build(&dir), "changed");
    assert_eq!(fs::read(subtitle).map_err(|e| e.to_string())?, body);
    assert_eq!(
        workspace::read_record(&dir, "manifest.json")?["episodes"][0]["sha256"],
        built["episodes"][0]["sha256"]
    );
    Ok(())
}

#[test]
fn donor_provenance_follows_retained_subtitle_and_flooring() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = "1\n00:00:01,001 --> 00:00:03,009\nDonor dialogue\n";
    let work = reviewed(root.path(), &[SOURCE, source], true)?;
    let built = workspace::build(&work, None)?;
    let dir = build_path(&built)?;
    let (manifest, docs) = delivery::load_build(&dir)?;
    let record = &manifest["episodes"][0];
    let document = &docs["S01E01"];
    assert_eq!(
        document
            .cues
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["Plain dialogue", "Donor dialogue"]
    );
    let donor = &record["provenance"][1];
    assert_eq!(donor["source"], "s0002");
    assert_eq!(donor["emitted_index"], 2);
    assert_eq!(donor["timing"]["reviewed"], json!([1001, 3009]));
    assert_eq!(donor["timing"]["emitted"], json!([1000, 3000]));
    assert_eq!(donor["timing"]["conversion"], "floor-centisecond");
    assert_eq!(
        record["sha256"],
        digest_bytes(&fs::read(dir.join("Sub/S01E01.ass")).map_err(|e| e.to_string())?)
    );
    Ok(())
}

macro_rules! unsafe_members {
    ($($name:ident: $member:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let root=tempfile::tempdir().map_err(|e|e.to_string())?;
            let archive=root.path().join("input.zip");
            let work=root.path().join("work");
            let mut writer=ZipWriter::new(fs::File::create(&archive).map_err(|e|e.to_string())?);
            writer.start_file($member,SimpleFileOptions::default()).map_err(|e|e.to_string())?;
            writer.write_all(SOURCE.as_bytes()).map_err(|e|e.to_string())?;
            writer.finish().map_err(|e|e.to_string())?;
            err(prepare(&[archive],&work),"Unsafe");
            assert!(!work.exists());
            Ok(())
        }
    )+};
}
unsafe_members! {
    parent_traversal_member_is_refused: "../escape.srt",
    nested_parent_member_is_refused: "nested/../escape.srt",
    absolute_member_is_refused: "/escape.srt",
    drive_qualified_member_is_refused: "C:/escape.srt",
}

#[test]
fn generation_upgrade_preserves_history_reviews_and_sources() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path(), &[SOURCE], false)?;
    let edition = workspace::assemble(&work, None)?;
    let input_identity = &edition.manifest["input_identity"];
    let recipe = json!({"version":7,"normalization":7,"timing":"floor-centisecond"});
    let old_id = digest_bytes(
        revayat_core::workflow::contract_json::dump(
            &json!([input_identity, recipe, "ass"]),
            true,
            true,
        )?
        .as_bytes(),
    );
    let old_dir = work.join("builds").join(&old_id);
    fs::create_dir_all(old_dir.join("Sub")).map_err(|e| e.to_string())?;
    fs::create_dir(old_dir.join("renders")).map_err(|e| e.to_string())?;
    let mut old = edition.manifest.clone();
    old["identity"] = json!(old_id);
    old["generation_recipe"] = recipe;
    files::write_json(&old_dir.join("manifest.json"), &old)?;
    files::write_json(&old_dir.join("glossary.json"), &edition.glossary)?;
    for (name, bytes) in &edition.files {
        write(&old_dir.join("Sub").join(name), bytes)?;
    }
    write(
        &old_dir.join("renders/S01E01.json"),
        br#"{"version":2,"note":"Historical marker"}"#,
    )?;
    let paths = [
        work.join("project.json"),
        work.join("sources/s0001.srt"),
        work.join("worksheets/s0001.json"),
        work.join("glossary.json"),
        old_dir.join("manifest.json"),
        old_dir.join("glossary.json"),
        old_dir.join("Sub/S01E01.ass"),
        old_dir.join("renders/S01E01.json"),
    ];
    let snapshot = |paths: &[PathBuf]| {
        paths
            .iter()
            .map(fs::read)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    };
    let before = snapshot(&paths)?;
    let fresh = workspace::build(&work, None)?;
    assert_ne!(fresh["identity"], old["identity"]);
    assert_eq!(fresh["input_identity"], *input_identity);
    assert_eq!(
        fresh["generation_recipe"],
        json!({"version":22,"normalization":19,"timing":"floor-centisecond"})
    );
    assert!(!build_path(&fresh)?.join("renders").exists());
    assert_eq!(snapshot(&paths)?, before);
    Ok(())
}

#[test]
fn reviewed_retiming_keeps_read_order_and_audits_emitted_values() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let base =
        "1\n00:00:00,000 --> 00:00:01,000\nFIRST\n\n2\n00:00:02,000 --> 00:00:03,000\nSECOND\n";
    let work = reviewed(root.path(), &[base], false)?;
    let sheet = "worksheets/s0001.json";
    let mut rows = workspace::read_record(&work, sheet)?;
    rows[0]["start_ms"] = json!(2501);
    rows[0]["end_ms"] = json!(3509);
    rows[0]["timing_note"] = json!("Retime into overlap");
    files::write_json(&work.join(sheet), &rows)?;
    let result = workspace::build(&work, None)?;
    let records = result["episodes"][0]["provenance"]
        .as_array()
        .ok_or("provenance")?;
    assert_eq!(
        [&records[0]["cue"], &records[1]["cue"]],
        ["c000001", "c000002"]
    );
    assert_eq!(
        records[0]["timing"],
        json!({"original":[0,1000],"reviewed":[2501,3509],"emitted":[2500,3500],"conversion":"floor-centisecond"})
    );
    let docs = delivery::load_build(&build_path(&result)?)?.1;
    assert_eq!(
        docs["S01E01"]
            .cues
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["FIRST", "SECOND"]
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn import_refuses_symlinked_explicit_inputs() -> Check {
    let root = tempfile::tempdir().map_err(|error| error.to_string())?;
    let source = root.path().join("source.srt");
    write(&source, SOURCE)?;
    for name in ["S01E01.srt", "source.zip"] {
        let link = root.path().join(name);
        std::os::unix::fs::symlink(&source, &link).map_err(|error| error.to_string())?;
        let work = root.path().join("work");
        err(prepare(&[link], &work), "Symbolic-link subtitle inputs");
        assert!(!work.exists());
    }
    Ok(())
}

#[test]
fn p057_preserve_target_letters() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = "1\n00:00:01,000 --> 00:00:03,000\n\u{064a}\u{0643}\u{0629}\n";
    let work = reviewed(root.path(), &[input], false)?;
    let mut project = workspace::read_record(&work, "project.json")?;
    for (language, expected) in [
        ("ar", "\u{064a}\u{0643}\u{0629}"),
        ("ar-EG", "\u{064a}\u{0643}\u{0629}"),
        ("fa", "\u{06cc}\u{06a9}\u{0647}"),
        ("FA-ir", "\u{06cc}\u{06a9}\u{0647}"),
        ("fa-Latn", "\u{064a}\u{0643}\u{0629}"),
    ] {
        project["target_language"] = json!(language);
        files::write_json(&work.join("project.json"), &project)?;
        let edition = workspace::assemble(&work, Some("ass"))?;
        let text = std::str::from_utf8(&edition.files["S01E01.ass"]).map_err(|e| e.to_string())?;
        let doc = revayat_core::subtitle_formats::document::parse(text, "ass")?;
        let expected_text = if language.eq_ignore_ascii_case("fa-Latn") {
            expected.to_string()
        } else {
            format!(r"{{\fe-1}}{expected}")
        };
        assert_eq!(doc.cues[0].text, expected_text, "{language}");
        assert_eq!((doc.cues[0].start, doc.cues[0].end), (1000, 3000));
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn p060_preflight_edition_paths() -> Check {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path(), &[SOURCE], false)?;
    let hostile = root.path().join(OsStr::from_bytes(b"parent-\xff"));
    fs::rename(&work, &hostile).map_err(|e| e.to_string())?;
    err(workspace::build(&hostile, None), "valid UTF-8");
    assert!(!hostile.join("builds").exists());
    let unicode = root.path().join("Caf\u{e9}");
    fs::rename(hostile, &unicode).map_err(|e| e.to_string())?;
    let build = build_path(&workspace::build(&unicode, None)?)?;
    revayat_core::render::renderer::render(&build, "S01E01", None, None, None, true)?;
    let path = build.join("renders/S01E01.json");
    let mut evidence = workspace::read_record(&build, "renders/S01E01.json")?;
    for frame in evidence["frames"]
        .as_array_mut()
        .ok_or("missing render frames")?
    {
        frame["reviewed"] = json!(true);
        frame["note"] = json!("Mechanical test fixture");
    }
    files::write_json(&path, &evidence)?;
    let invalid = root.path().join(OsStr::from_bytes(b"edition-\xff.zip"));
    err(delivery::package(&build, &invalid), "valid UTF-8");
    assert!(!invalid.exists());
    let output = root.path().join("Caf\u{e9}.zip");
    let packaged = delivery::package(&build, &output)?;
    assert_eq!(packaged["episodes"], 1);
    err(delivery::package(&build, &output), "already exists");
    Ok(())
}

#[test]
fn p079_validate_import_project() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = root.path().join("Caf\u{e9}");
    fs::create_dir(&input).map_err(|e| e.to_string())?;
    write(&input.join("episode.srt"), SOURCE)?;
    let zip = root.path().join("episodes.zip");
    let mut archive = ZipWriter::new(fs::File::create(&zip).map_err(|e| e.to_string())?);
    archive
        .start_file("episode.srt", SimpleFileOptions::default())
        .map_err(|e| e.to_string())?;
    archive
        .write_all(SOURCE.as_bytes())
        .map_err(|e| e.to_string())?;
    archive.finish().map_err(|e| e.to_string())?;
    let work = root.path().join("nested").join("work");
    let imported = prepare(&[input, zip], &work)?;
    let state = revayat_core::status::read_workspace(&work)?;
    assert_eq!(imported["sources"], state.workspace.project["sources"]);
    #[cfg(unix)]
    {
        let whitespace = root.path().join(" ");
        fs::create_dir(&whitespace).map_err(|e| e.to_string())?;
        write(&whitespace.join("episode.srt"), SOURCE)?;
        let refused = root.path().join("refused");
        err(prepare(&[whitespace], &refused), "origin.root_label");
        assert!(!refused.exists());
        assert!(
            !fs::read_dir(root.path())
                .map_err(|e| e.to_string())?
                .any(|entry| entry.is_ok_and(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".subtitle-import-")))
        );
    }
    Ok(())
}
