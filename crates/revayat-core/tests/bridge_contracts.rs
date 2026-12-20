#![forbid(unsafe_code)]

#[path = "support/render_fixture.rs"]
mod fixture;

use revayat_core::{
    render, runtime, validation,
    workflow::{
        self,
        contract::path_marker,
        contract_json::{dump, dump_json},
    },
};
use serde_json::{Value, json};
use std::fs;

#[test]
fn edition_bridge_preserves_source_identity_and_rejects_tampered_bytes() -> Result<(), String> {
    let (_root, work, output) = fixture::one_edition()?;
    let work = path_marker(&work)?;
    let build = path_marker(&output)?;
    let state = revayat_core::status::workspace_state(work.clone())?;
    let report = revayat_core::status::status(work.clone())?;
    assert_eq!(report["cues"], 1);
    assert_eq!(report["linguistic_quality_certified"], false);
    let source = workflow::load(work.clone())?;
    assert_eq!(source["$tuple"][1], state["$tuple"][1]);
    let data = &source["$tuple"];
    validation::project(data[0].clone())?;
    let doc = &data[1]["s0001"];
    let rows = data[2]["s0001"].as_array().ok_or("missing worksheet")?;
    let reviewed = workflow::reviewed_cues(doc.clone(), rows.clone(), "en".into())?;
    let cues = reviewed["$tuple"][0].as_array().ok_or("missing cues")?;
    assert_eq!(cues.len(), rows.len());
    let mut base = doc.clone();
    let saved = base.clone();
    assert!(
        workflow::merge_donor(
            &mut base,
            doc.clone(),
            vec![Value::Null],
            "other".into(),
            false
        )
        .is_err()
    );
    assert_eq!(base, saved);
    let merged =
        workflow::merge_donor(&mut base, doc.clone(), cues.clone(), "other".into(), false)?;
    assert_eq!(merged[0]["attrs"]["text"], cues[0]["attrs"]["text"]);
    let assembled = workflow::assemble(work.clone(), None)?;
    let rebuilt = workflow::build(work, None)?;
    let loaded = render::load_build(build.clone())?;
    let manifest = &loaded["$tuple"][0];
    assert_eq!(*manifest, assembled["$tuple"][0]);
    assert_eq!(rebuilt["build"], build["$path"]);
    let episode = &manifest["episodes"][0];
    let bytes = render::subtitle_snapshot(build.clone(), episode.clone())?;
    assert_eq!(runtime::digest(bytes)?, episode["sha256"]);
    let file = output.join(episode["file"].as_str().ok_or("missing file")?);
    fs::write(file, b"replaced").map_err(fixture::io)?;
    assert!(
        render::subtitle_snapshot(build.clone(), episode.clone())
            .unwrap_err()
            .contains("differs")
    );
    assert!(render::load_build(build).is_err());
    Ok(())
}

#[test]
fn import_excludes_previous_work_and_checks_glossary_before_review() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(fixture::io)?;
    let root = dir.path();
    let work = root.join("new");
    let excluded = root.join("prior");
    fs::create_dir(&excluded).map_err(fixture::io)?;
    let src = root.join("S01E01.ass");
    fs::write(&src, fixture::source("pilot")).map_err(fixture::io)?;
    fs::copy(&src, excluded.join("copy.ass")).map_err(fixture::io)?;
    let selected = workflow::input_candidates(path_marker(root)?, Some(path_marker(&excluded)?))?;
    assert_eq!(selected, json!([path_marker(&src)?]));
    let glossary = json!({"series":"Pilot","terms_reviewed":true,"terms":[],"research":[{"url":"https://example.org/pilot","note":"Test source"}]});
    workflow::verify_glossary(glossary.clone(), "Pilot".into())?;
    assert!(workflow::verify_glossary(glossary.clone(), "Other".into()).is_err());
    let terms = path_marker(&root.join("terms.json"))?;
    runtime::write_json(terms.clone(), glossary)?;
    workflow::prepare(
        vec![path_marker(&src)?],
        path_marker(&work)?,
        "Pilot".into(),
        1,
        "utf-8".into(),
        Some(terms),
        "en".into(),
        "ass".into(),
    )?;
    let stored = workflow::load(path_marker(&work)?)?;
    assert_eq!(
        stored["$tuple"][1]["s0001"]["attrs"]["cues"][0]["attrs"]["text"],
        "pilot"
    );
    assert!(workflow::assemble(path_marker(&work)?, None).is_err());
    Ok(())
}

#[test]
fn render_plan_and_package_require_the_same_reviewed_frames() -> Result<(), String> {
    let (root, _work, output) = fixture::one_edition()?;
    let build = path_marker(&output)?;
    let loaded = render::load_build(build.clone())?;
    let manifest = &loaded["$tuple"][0];
    let episode = &manifest["episodes"][0];
    let doc = &loaded["$tuple"][1][fixture::EPISODE];
    let cue = &doc["attrs"]["cues"][0];
    assert!(render::animated_event(
        cue.clone(),
        json!([["fade", "100,200"]])
    )?);
    assert!(!render::animated_event(cue.clone(), json!([["i", "1"]]))?);
    assert!(render::animated_event(cue.clone(), json!([["move"]])).is_err());
    assert!(!render::requested_fonts(doc.clone())?.is_empty());
    let changed = render::changed_indices(episode.clone())?;
    let plan = render::sample_plan(doc.clone(), true, Some(json!(changed)))?;
    assert_eq!(render::sample_times(doc.clone(), true)?, vec![2.0]);
    assert_eq!(plan[0]["cue_indices"], json!([1]));
    assert!(render::sample_plan(doc.clone(), true, Some(json!(["1"]))).is_err());
    let package = path_marker(&root.path().join("delivery.zip"))?;
    assert!(render::package(build.clone(), package.clone()).is_err());
    assert!(
        render::write_render_evidence(
            build.clone(),
            manifest.clone(),
            episode.clone(),
            doc.clone(),
            vec![],
            true,
            json!({})
        )
        .is_err()
    );
    let ffmpeg = render::ffmpeg_path(None)?;
    assert_eq!(render::doctor(Some(ffmpeg.clone()))?["ready"], true);
    let fonts = render::bundled_fonts_dir()?;
    assert!(
        render::render(
            build.clone(),
            fixture::EPISODE.into(),
            None,
            Some(json!(false)),
            None,
            true
        )
        .is_err()
    );
    let frames = render::render(
        build.clone(),
        fixture::EPISODE.into(),
        Some(ffmpeg),
        None,
        fonts,
        true,
    )?;
    assert_eq!(frames["frames"][0]["time_seconds"], plan[0]["time_seconds"]);
    let filter = Some(json!([fixture::EPISODE]));
    assert_eq!(
        render::check_delivery(build.clone(), false, filter.clone())?["$tuple"][3],
        1
    );
    assert!(render::check_delivery(build.clone(), true, filter).is_err());
    let evidence = fixture::inspect(&output)?;
    validation::render_record(evidence.clone(), "review".into())?;
    let frame = evidence["frames"][0].clone();
    validation::frame(frame.clone(), "sample".into(), true)?;
    let bytes =
        fs::read(output.join(frame["file"].as_str().ok_or("frame")?)).map_err(fixture::io)?;
    let size = revayat_core::png_validation::decode_png(bytes)?;
    assert_eq!(size["$tuple"], json!([frame["width"], frame["height"]]));
    assert_eq!(render::qa(build.clone())?["reviewed_frames"], 1);
    render::package(build.clone(), package.clone())?;
    assert!(root.path().join("delivery.zip").is_file());
    assert!(render::package(build, package).is_err());
    Ok(())
}

#[test]
fn runtime_paths_enforce_limits_and_strict_json_types() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(fixture::io)?;
    let root = path_marker(dir.path())?;
    let stage = runtime::output_directory(root.clone(), "review-".into())?;
    let path = runtime::local_path(stage, "record.json".into())?;
    let value = json!({"name":"آب","ids":[1,2]});
    runtime::write_json(path.clone(), value.clone())?;
    assert!(runtime::same_json(
        runtime::read_json(path.clone(), None)?,
        value
    )?);
    assert!(!runtime::same_json(json!([1]), json!([1.0]))?);
    assert!(!runtime::same_json(
        json!({"$num":"NaN"}),
        json!({"$num":"NaN"})
    )?);
    let fp = runtime::file_fingerprint(path.clone(), None)?;
    validation::fingerprint(fp.clone(), "record".into(), None)?;
    assert_eq!(
        runtime::digest(runtime::read_limited(path.clone(), 1024)?)?,
        fp["sha256"]
    );
    for cap in [-1, 0] {
        assert!(runtime::read_json(path.clone(), Some(cap)).is_err());
        assert!(runtime::read_limited(path.clone(), cap).is_err());
        assert!(runtime::file_fingerprint(path.clone(), Some(cap)).is_err());
    }
    assert!(runtime::local_path(root, "../out".into()).is_err());
    assert!(runtime::local_path(json!("path"), "safe".into()).is_err());
    assert!(
        runtime::read_json(json!("path"), None)
            .unwrap_err()
            .contains("stat")
    );
    Ok(())
}

#[test]
fn bridge_markers_are_not_interpreted_in_persisted_documents() -> Result<(), String> {
    let mixed =
        json!({"$dict":[[2,"two"],[-0.5,"neg"],[true,"one"],[2.5,{"$tuple":[{"$num":"-0"}]}]]});
    let encoded = dump(&mixed, true, false)?;
    assert_eq!(
        encoded,
        r#"{"-0.5": "neg", "true": "one", "2": "two", "2.5": [-0.0]}"#
    );
    let persisted = dump_json(&mixed, true, true)?;
    assert_eq!(
        serde_json::from_str::<Value>(&persisted).map_err(|e| e.to_string())?,
        mixed
    );
    for bad in [
        json!({"$dict":[[1]]}),
        json!({"$dict":[[1,null],["x",0]]}),
        json!({"$set":[]}),
        json!({"$num":"NaN"}),
    ] {
        assert!(dump(&bad, true, false).is_err());
        assert!(dump_json(&bad, true, false).is_ok());
    }
    Ok(())
}

#[test]
fn validation_preserves_exact_match_and_numeric_boundaries() -> Result<(), String> {
    let re = json!({"$regex":"s[0-9]{2}e[0-9]{2}","flags":2});
    assert_eq!(
        validation::matched(json!("S01E09"), re.clone(), "id".into())?,
        "S01E09"
    );
    assert!(validation::matched(json!("S01E09.tmp"), re, "id".into()).is_err());
    assert!(validation::matched(json!("a"), json!({"$regex":"("}), "id".into()).is_err());
    assert!(validation::matched(json!("a"), json!(true), "id".into()).is_err());
    assert!(validation::boolean(json!(1), "approved".into()).is_err());
    assert!(validation::array(json!([1, 2]), "ids".into(), 1).is_err());
    assert!(validation::obj(json!([]), "project".into()).is_err());
    for number in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(validation::number(number, "time".into()).is_err());
    }
    assert_eq!(validation::number(0.0, "time".into())?, 0.0);
    Ok(())
}

#[test]
fn handoff_envelopes_bind_unique_ids_and_required_fields() -> Result<(), String> {
    use revayat_core::handoff;
    let (root, work, _) = fixture::one_edition()?;
    let file = path_marker(&root.path().join("assignment.json"))?;
    let proposal = json!({"version":1,"id":"pilot"});
    runtime::write_json(file.clone(), proposal.clone())?;
    let fields = json!(["version", "id"]);
    assert_eq!(
        handoff::envelope(file.clone(), fields.clone(), fields.clone())?,
        proposal
    );
    assert!(handoff::envelope(file.clone(), json!(["version"]), json!(["version"])).is_err());
    assert!(handoff::envelope(file.clone(), fields, json!(["owner"])).is_err());
    assert_eq!(
        handoff::cue_ids(json!(["c000002", "c000001"]), json!("ids"))?,
        json!({"$set":["c000001","c000002"]})
    );
    assert!(handoff::cue_ids(json!(["c000001", "c000001"]), Value::Null).is_err());
    assert!(handoff::handoff(path_marker(&work)?, vec![file.clone()], vec![file]).is_err());
    Ok(())
}

#[test]
fn supervised_process_preserves_diagnostics_and_rejects_invalid_bounds() -> Result<(), String> {
    use revayat_core::process_control::{checked_environment, run};
    let root = tempfile::tempdir().map_err(fixture::io)?;
    let cwd = Some(path_marker(root.path())?);
    let cmd = vec![render::ffmpeg_path(None)?, "-version".into()];
    let report = run(
        cmd.clone(),
        cwd.clone(),
        30.,
        Some(20.),
        None,
        Some(Value::Null),
        false,
    )?;
    assert_eq!(report["$object"], "CompletedProcess");
    assert_eq!(report["attrs"]["returncode"], 0);
    let bytes: Vec<u8> = serde_json::from_value(report["attrs"]["stdout"]["$bytes"].clone())
        .map_err(|e| e.to_string())?;
    assert!(bytes.starts_with(b"ffmpeg version"));
    let invalid = vec![cmd[0].clone(), "-invalid-option-for-revayat-test".into()];
    let failure = run(invalid.clone(), cwd.clone(), 30., None, None, None, false)?;
    assert_ne!(failure["attrs"]["returncode"], 0);
    assert!(run(invalid, cwd, 30., None, None, None, true).is_err());
    assert!(run(cmd.clone(), Some(json!(1)), 1., None, None, None, true).is_err());
    assert!(run(cmd.clone(), None, 0., None, None, None, true).is_err());
    assert!(run(cmd, None, 1., Some(f64::NAN), None, None, true).is_err());
    assert!(checked_environment(json!({"LANG":false})).is_err());
    let env = json!({"LANG":"C"});
    assert_eq!(checked_environment(env.clone())?, env);
    Ok(())
}

#[test]
fn p062_strict_delivery_selection() -> Result<(), String> {
    let (_root, _work, output) = fixture::one_edition()?;
    let build = path_marker(&output)?;
    for ids in [
        json!(["S01E99"]),
        json!([fixture::EPISODE, "S01E99"]),
        json!([12]),
    ] {
        let error = render::check_delivery(build.clone(), false, Some(ids)).unwrap_err();
        assert!(
            error.contains("unknown episode ID") || error.contains("must be strings"),
            "{error}"
        );
    }
    let empty = render::check_delivery(build.clone(), false, Some(json!([])))?;
    assert_eq!(empty["$tuple"][1], json!([]));
    assert!(render::check_delivery(build.clone(), true, None).is_err());
    revayat_core::render::renderer::render(&output, fixture::EPISODE, None, None, None, true)?;
    for ids in [
        None,
        Some(json!([fixture::EPISODE])),
        Some(json!([fixture::EPISODE, fixture::EPISODE])),
    ] {
        assert_eq!(
            render::check_delivery(build.clone(), false, ids)?["$tuple"][3],
            1
        );
    }
    Ok(())
}
