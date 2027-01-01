use super::SUBTITLE_LIMIT;
use serde_json::Value;
use std::path::Path;
use subsync_rs::{SubtitleCue, SubtitleDocument, SubtitleFormat, SyncConfig, SyncReport};

pub(super) fn parse_report(stdout: &str) -> anyhow::Result<(Value, SyncReport)> {
    let data: Value = serde_json::from_str(stdout.trim_start_matches('\u{feff}'))?;
    let report: SyncReport = serde_json::from_value(data.clone())?;
    anyhow::ensure!(
        report.audio_duration_ms > 0
            && report.audio_duration_ms <= subsync_rs::align::MAX_TIMELINE_FRAMES as u64 * 10
            && report.speech_segments_count > 0
            && report.speech_segments_count as u64 <= report.audio_duration_ms.div_ceil(10)
            && report.cues_total > 0
            && report.cues_snapped <= report.cues_total
            && report.fps_ratio.is_finite()
            && report.fps_ratio > 0.0
            && (0.0..=1.0).contains(&report.overlap_score_before)
            && (0.0..=1.0).contains(&report.overlap_score_after)
            && report.median_cue_delta_ms.is_finite()
            && (0.0..=report.max_cue_delta_ms as f64).contains(&report.median_cue_delta_ms),
        "Sync worker returned invalid report values"
    );
    let mut end = 0_usize;
    for segment in &report.split_segments {
        anyhow::ensure!(
            end.checked_add(1) == Some(segment.start_cue)
                && segment.end_cue >= segment.start_cue
                && segment.end_cue <= report.cues_total,
            "Sync worker returned invalid split segment coverage"
        );
        end = segment.end_cue;
    }
    anyhow::ensure!(
        end == report.cues_total,
        "Sync worker split segments do not cover every cue"
    );
    Ok((data, report))
}

pub(super) fn validate_worker_output(
    bytes: &[u8],
    original: &SubtitleDocument,
    report: &SyncReport,
    config: &SyncConfig,
) -> anyhow::Result<SubtitleDocument> {
    anyhow::ensure!(
        (1..=SUBTITLE_LIMIT).contains(&(bytes.len() as u64)),
        "Sync worker returned invalid subtitle size"
    );
    let path = Path::new(match original.format {
        SubtitleFormat::Srt => "worker.srt",
        SubtitleFormat::Ass => "worker.ass",
    });
    let output = SubtitleDocument::parse(std::str::from_utf8(bytes)?, Some(path))?;
    anyhow::ensure!(
        original.cues.len() == report.cues_total && output.cues.len() == report.cues_total,
        "Sync worker cue counts do not match its input, output and report"
    );
    anyhow::ensure!(
        original.has_same_untimed_content(&output),
        "Sync worker changed subtitle content outside timestamp fields"
    );
    subsync_rs::align::validate_reported_timing(
        &original.cues,
        &output.cues,
        original.format,
        report,
        config,
    )?;
    if original.format == SubtitleFormat::Srt {
        anyhow::ensure!(
            output
                .cues
                .windows(2)
                .all(|pair| pair[0].end_ms <= pair[1].start_ms),
            "Sync worker returned unordered or overlapping SRT cues"
        );
    }
    let mut deltas: Vec<_> = original
        .cues
        .iter()
        .zip(&output.cues)
        .map(|(before, after)| before.start_ms.abs_diff(after.start_ms))
        .collect();
    deltas.sort_unstable();
    let mid = deltas.len() / 2;
    let median = if deltas.len().is_multiple_of(2) {
        (deltas[mid - 1] as f64 + deltas[mid] as f64) / 2.0
    } else {
        deltas[mid] as f64
    };
    anyhow::ensure!(
        report.max_cue_delta_ms == *deltas.last().expect("parsed subtitle has cues")
            && (report.median_cue_delta_ms - median).abs() <= 1e-9,
        "Sync worker timing changes do not match its reported delta statistics"
    );
    Ok(output)
}

pub(super) fn valid_waveform(w: &Value) -> bool {
    w.as_object().is_some_and(|obj| obj.len() == 3)
        && w["advanced_ms"].as_u64().is_some_and(|n| n <= 210)
        && w["extended_ms"].as_u64().is_some_and(|n| n <= 1_500)
        && w["bars"]
            .as_str()
            .is_some_and(|s| s.chars().count() == 32 && s.chars().all(|c| ('▁'..='█').contains(&c)))
}

pub(super) fn validate_diagnostics(
    value: &Value,
    original: &[SubtitleCue],
    emitted: &[SubtitleCue],
    report: &SyncReport,
) -> anyhow::Result<()> {
    // Worker traces may contain only verified timing and bounded waveform evidence.
    anyhow::ensure!(
        value.as_object().is_some_and(|fields| fields.len() == 4)
            && value.get("audio_probe") == Some(&Value::Null),
        "Invalid sync diagnostics header"
    );
    anyhow::ensure!(
        value["global_candidates"]
            .as_array()
            .is_some_and(|entries| {
                entries.iter().all(|item| {
                    item.as_object().is_some_and(|fields| fields.len() == 3)
                        && item["fps_ratio"].as_f64().is_some_and(f64::is_finite)
                        && item["offset_ms"].as_i64().is_some()
                        && item["score"].as_f64().is_some_and(f64::is_finite)
                })
            }),
        "Invalid sync diagnostics global candidates"
    );
    anyhow::ensure!(
        value["split_segments"] == serde_json::to_value(&report.split_segments)?,
        "Sync diagnostics split segments do not match the report"
    );
    let entries = value["cue_decisions"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Invalid sync diagnostics cue decisions"))?;
    anyhow::ensure!(
        entries.len() == original.len() && entries.len() == emitted.len(),
        "Sync diagnostics must cover every emitted cue"
    );
    for (index, (entry, (before, after))) in
        entries.iter().zip(original.iter().zip(emitted)).enumerate()
    {
        let wave = entry.get("waveform");
        anyhow::ensure!(
            entry
                .as_object()
                .is_some_and(|fields| fields.len() == 5 + usize::from(wave.is_some()))
                && entry["cue_index"].as_u64() == Some(index as u64)
                && entry["start_before_ms"].as_u64() == Some(before.start_ms)
                && entry["end_before_ms"].as_u64() == Some(before.end_ms)
                && entry["start_after_ms"].as_u64() == Some(after.start_ms)
                && entry["end_after_ms"].as_u64() == Some(after.end_ms)
                && wave.is_none_or(valid_waveform),
            "Sync diagnostics timing does not match emitted cue {index}"
        );
    }
    Ok(())
}
