#![forbid(unsafe_code)]

use anyhow::{Context, Result};
use revayat_core::runtime::digest_bytes;
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

fn call(root: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
        .current_dir(root)
        .env("REVAYAT_LOG_DIR", root.join("logs"))
        .env_remove("REVAYAT_LOG_LEVEL")
        .stdin(Stdio::null())
        .args(args)
        .output()?)
}

fn authored_pair(wav: &Path, subtitle: &Path) -> Result<()> {
    let intervals = [(350, 970), (1590, 2630), (3710, 4480), (5110, 6640)];
    let pcm: Vec<_> = (0..8 * 16000_u64)
        .map(|i| {
            if intervals
                .iter()
                .any(|&(a, b)| (a * 16..b * 16).contains(&i))
            {
                [400.0, 1200.0, 2400.0]
                    .iter()
                    .map(|f| 3500.0 * (std::f64::consts::TAU * f * i as f64 / 16000.0).sin())
                    .sum::<f64>() as i16
            } else {
                (i * 4093 % 131) as i16 - 65
            }
        })
        .collect();
    subsync_rs::audio::write_wav_pcm16(wav, 16_000, &pcm)?;
    let time = |ms| format!("00:00:{:02},{:03}", ms / 1000, ms % 1000);
    let text = intervals
        .iter()
        .enumerate()
        .map(|(i, &(a, b))| {
            format!(
                "{}\r\n{} --> {}\r\nConfidential authored cue {i}\r\n",
                i + 1,
                time(a + 1300),
                time(b + 1300)
            )
        })
        .collect::<Vec<_>>()
        .join("\r\n");
    fs::write(subtitle, text)?;
    Ok(())
}

#[test]
fn wav_sync_writes_a_receipt_and_diagnostics_without_dialogue() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    let input = dir.join("original.srt");
    authored_pair(&dir.join("dialogue.wav"), &input)?;
    let text = fs::read(input)?;
    for (output, receipt, extra) in [
        ("plain.srt", "plain.json", None),
        ("traced.srt", "receipt.json", Some("trace.json")),
    ] {
        let mut args = vec![
            "sync",
            "--wav",
            "dialogue.wav",
            "--in",
            "original.srt",
            "--out",
            output,
            "--json-report",
            receipt,
        ];
        if let Some(path) = extra {
            args.extend(["--diagnostics", path, "--timeout", "30"]);
        }
        let result = call(dir, &args)?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report: Value = serde_json::from_slice(&result.stdout)?;
        assert_eq!(
            report,
            serde_json::from_slice::<Value>(&fs::read(dir.join(receipt))?)?
        );
        assert_eq!(report["receipt_version"], 1);
        assert_eq!(report["subtitle_in_sha256"], digest_bytes(&text));
        assert_eq!(
            report["subtitle_out_sha256"],
            digest_bytes(&fs::read(dir.join(output))?)
        );
    }
    assert_eq!(
        fs::read(dir.join("plain.srt"))?,
        fs::read(dir.join("traced.srt"))?
    );
    let trace = fs::read_to_string(dir.join("trace.json"))?;
    let data: Value = serde_json::from_str(&trace)?;
    assert!(!trace.contains("Confidential authored cue"));
    assert!(data["global_candidates"].is_array());
    assert!(data["split_segments"].is_array());
    assert_eq!(data["cue_decisions"].as_array().map(Vec::len), Some(4));
    for decision in data["cue_decisions"].as_array().unwrap() {
        let wave = &decision["waveform"];
        assert_eq!(wave["bars"].as_str().unwrap().chars().count(), 32);
        assert!(wave["advanced_ms"].is_u64() && wave["extended_ms"].is_u64());
    }

    let result = call(
        dir,
        &[
            "sync",
            "--wav",
            "dialogue.wav",
            "--in",
            "original.srt",
            "--out",
            "refused.srt",
            "--diagnostics",
            "trace.json",
        ],
    )?;
    assert_eq!(result.status.code(), Some(2));
    assert!(!dir.join("refused.srt").exists());
    assert_eq!(fs::read_to_string(dir.join("trace.json"))?, trace);
    Ok(())
}

#[test]
fn sync_audio_selectors_and_negative_number_validation() -> Result<()> {
    let root = tempfile::tempdir()?;
    for selector in ["0", "a:1", "a:m:language:jpn", "a:0;invalid"] {
        let output = call(
            root.path(),
            &[
                "sync",
                "--video",
                "missing.mkv",
                "--in",
                "missing.srt",
                "--out",
                "new.srt",
                "--audio-stream",
                selector,
            ],
        )?;
        assert_eq!(output.status.code(), Some(2));
        let stderr = String::from_utf8(output.stderr)?;
        assert_eq!(
            stderr.contains("invalid audio stream selector"),
            selector == "a:0;invalid",
            "{stderr}"
        );
        assert!(!root.path().join("new.srt").exists());
    }
    let output = call(
        root.path(),
        &[
            "sync",
            "--wav",
            "missing.wav",
            "--in",
            "missing.srt",
            "--out",
            "new.srt",
            "--max-split-offset-ms",
            "-1",
        ],
    )?;
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr)?;
    assert!(
        stderr.contains("60000") && !stderr.contains("unexpected argument"),
        "{stderr}"
    );
    Ok(())
}

#[test]
fn voice_refuses_directory_and_multi_file_stdout_without_duplicate_errors() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    fs::create_dir(dir.join("folder"))?;
    let output = call(dir, &["lookup", "--file", "folder"])?;
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr)?;
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.starts_with("ERROR:") && stderr.contains("directory"),
        "{stderr}"
    );

    for file in ["one.srt", "two.srt"] {
        fs::write(dir.join(file), "ي ك")?;
    }
    let output = call(dir, &["lint", "--fix", "one.srt", "two.srt"])?;
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8(output.stderr)?.contains("requires --in-place"));
    let output = call(dir, &["lint", "--fix", "--in-place", "one.srt", "two.srt"])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for file in ["one.srt", "two.srt"] {
        assert_eq!(fs::read_to_string(dir.join(file))?, "ی ک");
    }
    Ok(())
}

#[test]
fn batch_keeps_successful_outputs_and_summarizes_a_failed_episode() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    for folder in ["videos", "subs"] {
        fs::create_dir(dir.join(folder))?;
    }
    fs::write(dir.join("videos/S01E01.wav"), b"invalid WAV")?;
    fs::write(dir.join("subs/S01E01.srt"), b"invalid subtitle")?;
    authored_pair(&dir.join("videos/S01E02.wav"), &dir.join("subs/S01E02.srt"))?;
    let output = call(
        dir,
        &[
            "sync-batch",
            "--videos-dir",
            "videos",
            "--subtitles-dir",
            "subs",
            "--out-dir",
            "aligned",
            "--continue-on-error",
            "--diagnostics-dir",
            "aligned/diagnostics",
        ],
    )?;
    assert_eq!(output.status.code(), Some(2));
    let report: Value = serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "Missing or invalid batch summary; stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    assert_eq!(report["episodes"][0]["status"], "failed");
    assert_eq!(report["episodes"][1]["status"], "synced");
    assert_eq!(
        report,
        serde_json::from_slice::<Value>(&fs::read(dir.join("aligned/sync-summary.json"))?)?
    );
    assert!(!dir.join("aligned/S01E01.srt").exists());
    let receipt: Value = serde_json::from_slice(&fs::read(dir.join("aligned/S01E02.json"))?)?;
    assert_eq!(
        receipt["subtitle_out_sha256"],
        digest_bytes(&fs::read(dir.join("aligned/S01E02.srt"))?)
    );
    assert!(dir.join("aligned/diagnostics/S01E02.json").is_file());
    Ok(())
}

#[test]
fn batch_dry_run_pairs_episode_and_ova_and_rejects_collisions() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path();
    for folder in ["videos", "subs"] {
        fs::create_dir(dir.join(folder))?;
    }
    for (folder, extension) in [("videos", "mkv"), ("subs", "srt")] {
        for episode in ["S01E02", "S01OVA01"] {
            fs::write(
                dir.join(folder).join(format!("{episode}.{extension}")),
                b"never decoded in dry run",
            )?;
        }
    }
    let args = [
        "sync-batch",
        "--videos-dir",
        "videos",
        "--subtitles-dir",
        "subs",
        "--out-dir",
        "aligned",
        "--diagnostics-dir",
        "aligned/diagnostics",
        "--dry-run",
    ];
    let output = call(dir, &args)?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(plan["pairs"][0]["episode"], "S01E02");
    assert_eq!(plan["pairs"][1]["episode"], "S01OVA01");
    assert!(!dir.join("aligned").exists());
    fs::write(dir.join("videos/S01E02.mp4"), b"duplicate")?;
    let output = call(dir, &args)?;
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8(output.stderr)?.contains("Duplicate"));
    fs::remove_file(dir.join("videos/S01E02.mp4"))?;
    fs::create_dir(dir.join("aligned"))?;
    fs::write(dir.join("aligned/S01E02.srt"), b"preserve")?;
    let output = call(dir, &args)?;
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(fs::read(dir.join("aligned/S01E02.srt"))?, b"preserve");
    Ok(())
}
