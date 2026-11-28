#![forbid(unsafe_code)]

use serde::Deserialize;
use std::{fs, path::PathBuf, time::Instant};
use subsync_rs::{SubtitleDocument, SyncConfig, audio, sync_subtitles_with_vad, vad};

#[derive(Deserialize)]
struct Case {
    video: PathBuf,
    subtitle: PathBuf,
    expected_onsets_ms: Vec<u64>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = PathBuf::from(std::env::args_os().nth(1).ok_or("missing manifest path")?);
    let base = manifest.parent().ok_or("missing manifest directory")?;
    let cases: Vec<Case> = serde_json::from_slice(&fs::read(&manifest)?)?;
    for (index, case) in cases.into_iter().enumerate() {
        let subtitle = base.join(case.subtitle);
        let mut doc = SubtitleDocument::parse(&fs::read_to_string(&subtitle)?, Some(&subtitle))?;
        if doc.cues.len() != case.expected_onsets_ms.len() || doc.cues.is_empty() {
            return Err("provide one expected onset per cue".into());
        }
        let start = Instant::now();
        let pcm = audio::extract_pcm_via_ffmpeg(&base.join(case.video), "ffmpeg")?;
        let extract = start.elapsed().as_millis();
        let start = Instant::now();
        let vad = vad::extract_speech_activity(&pcm, audio::VIDEO_SAMPLE_RATE, 10);
        let vad_ms = start.elapsed().as_millis();
        let start = Instant::now();
        sync_subtitles_with_vad(&mut doc, &vad, &SyncConfig::default())?;
        let align = start.elapsed().as_millis();
        let mut errors: Vec<_> = doc
            .cues
            .iter()
            .zip(case.expected_onsets_ms)
            .map(|(cue, expected)| cue.start_ms.abs_diff(expected))
            .collect();
        errors.sort_unstable();
        let mae = errors.iter().map(|&error| error as f64).sum::<f64>() / errors.len() as f64;
        let p95 = errors[(errors.len() * 95).div_ceil(100) - 1];
        println!(
            "case={index} extract_ms={extract} vad_ms={vad_ms} align_ms={align} onset_mae_ms={mae:.2} onset_p95_ms={p95}"
        );
    }
    Ok(())
}
