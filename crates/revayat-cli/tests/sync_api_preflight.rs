use anyhow::Result;
use revayat_cli::{
    cli::{Command, SyncBatchArgs},
    commands::execute,
    sync_bridge::{Backend, Source, SyncOptions, locate_subsync, sync_subtitle_to_video},
};
use serde_json::Value;
use std::{fs, path::Path};

const INPUT: &str = "1\n00:00:01,000 --> 00:00:02,000\nA small fixture\n";

fn batch(root: &Path) -> SyncBatchArgs {
    SyncBatchArgs {
        videos_dir: root.join("videos"),
        subtitles_dir: root.join("subtitles"),
        out_dir: root.join("aligned"),
        diagnostics_dir: Some(root.join("aligned/diagnostics")),
        audio_stream: "a:0".into(),
        continue_on_error: false,
        dry_run: true,
    }
}

#[test]
fn batch_preflight_checks_filename_pairing_before_creating_any_output() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    fs::create_dir(dir.join("videos"))?;
    fs::create_dir(dir.join("subtitles"))?;
    let video = dir.join("videos/not-an-episode.WAV");
    let subtitle = dir.join("subtitles/S01E01.srt");
    fs::write(&video, b"not decoded by a dry run")?;
    fs::write(&subtitle, INPUT)?;
    let error = execute(Command::SyncBatch(batch(dir))).unwrap_err();
    assert!(error.to_string().contains("episode filename"), "{error}");
    let matched = dir.join("videos/S01E01.WAV");
    fs::rename(&video, &matched)?;
    let duplicate = dir.join("videos/S01E01.MKV");
    fs::write(&duplicate, b"duplicate input")?;
    let error = execute(Command::SyncBatch(batch(dir))).unwrap_err();
    assert!(
        error.to_string().contains("Duplicate batch input"),
        "{error}"
    );
    fs::remove_file(duplicate)?;
    fs::rename(&subtitle, dir.join("subtitles/S01E02.srt"))?;
    let error = execute(Command::SyncBatch(batch(dir))).unwrap_err();
    assert!(
        error.to_string().contains("No subtitle for episode S01E01"),
        "{error}"
    );
    assert!(!dir.join("aligned").exists());
    assert_eq!(fs::read(matched)?, b"not decoded by a dry run");
    Ok(())
}

#[test]
fn batch_fail_fast_keeps_later_episodes_and_their_receipts_unpublished() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    fs::create_dir(dir.join("videos"))?;
    fs::create_dir(dir.join("subtitles"))?;
    for episode in ["S01E01", "S01E02"] {
        fs::write(dir.join(format!("videos/{episode}.wav")), b"incomplete WAV")?;
        fs::write(dir.join(format!("subtitles/{episode}.srt")), INPUT)?;
    }
    let mut options = batch(dir);
    options.dry_run = false;
    assert_eq!(execute(Command::SyncBatch(options))?, 2);
    let summary: Value = serde_json::from_slice(&fs::read(dir.join("aligned/sync-summary.json"))?)?;
    assert_eq!(summary["episodes"][0]["status"], "failed");
    assert!(
        summary["episodes"][0]["error"]
            .as_str()
            .is_some_and(|text| text.contains("RIFF/WAVE"))
    );
    assert_eq!(summary["episodes"][1]["status"], "skipped");
    for episode in ["S01E01", "S01E02"] {
        assert!(!dir.join(format!("aligned/{episode}.srt")).exists());
        assert!(!dir.join(format!("aligned/{episode}.json")).exists());
        assert!(
            !dir.join(format!("aligned/diagnostics/{episode}.json"))
                .exists()
        );
        assert_eq!(
            fs::read_to_string(dir.join(format!("subtitles/{episode}.srt")))?,
            INPUT
        );
    }
    Ok(())
}

#[test]
fn library_preflight_rejects_aliased_diagnostics_and_incompatible_output_format() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let input = dir.join("source.srt");
    let audio = dir.join("unopened.wav");
    let output = dir.join("output.srt");
    let report = dir.join("result.json");
    fs::write(&input, INPUT)?;
    let error = sync_subtitle_to_video(
        Source::Wav(&audio),
        &input,
        &output,
        &SyncOptions {
            json_report: Some(&report),
            diagnostics: Some(&dir.join("./result.json")),
            ..SyncOptions::default()
        },
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("different output files"),
        "{error}"
    );
    let error = sync_subtitle_to_video(
        Source::Wav(&audio),
        &input,
        &dir.join("output.ASS"),
        &SyncOptions::default(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("output extension"), "{error}");
    assert!(!output.exists());
    assert!(!report.exists());
    assert!(!dir.join("output.ASS").exists());
    assert_eq!(fs::read_to_string(input)?, INPUT);
    Ok(())
}

#[test]
fn worker_discovery_refuses_a_directory_without_publishing_outputs() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let input = dir.join("source.srt");
    let video = dir.join("unopened.mp4");
    let output = dir.join("output.srt");
    let report = dir.join("report.json");
    let trace = dir.join("trace.json");
    let worker = dir.join(format!("subsync{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, INPUT)?;
    fs::create_dir(&worker)?;
    assert_eq!(
        locate_subsync(dir).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    let error = sync_subtitle_to_video(
        Source::Video(&video),
        &input,
        &output,
        &SyncOptions {
            backend: Backend::Executable(&worker),
            json_report: Some(&report),
            diagnostics: Some(&trace),
            ..SyncOptions::default()
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("regular file"), "{error}");
    for artifact in [output, report, trace] {
        assert!(!artifact.exists());
    }
    Ok(())
}
