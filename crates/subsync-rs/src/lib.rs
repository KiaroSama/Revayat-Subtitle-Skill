#![forbid(unsafe_code)]

pub mod align;
pub mod audio;
pub mod diagnostics;
mod error;
pub mod formats;
mod input;
mod publication;
#[doc(hidden)]
pub use publication::same_planned_path;
pub mod vad;

pub use align::{validate_reported_document_timing, validate_reported_timing};
pub use audio::validate_audio_stream;
pub use diagnostics::SyncDiagnostics;
pub use error::SyncError;
pub use formats::{SubtitleCue, SubtitleDocument, SubtitleFormat};
pub use input::{MAX_SUBTITLE_BYTES, open_bounded_regular_file};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use vad::{MAX_ONSET_LOOKBACK_MS, VadResult, extract_speech_activity_cancellable};

const FRAME_MS: u32 = 10;
static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Request cooperative cancellation without installing a process-wide signal handler.
pub fn request_cancel() {
    CANCEL_REQUESTED.store(true, Ordering::Relaxed);
}

/// Clear a prior cancellation request before starting a new operation.
pub fn reset_cancel() {
    CANCEL_REQUESTED.store(false, Ordering::Relaxed);
}

/// Stop before additional work or publication after the CLI requests cancellation.
pub fn check_cancelled() -> Result<(), SyncError> {
    if CANCEL_REQUESTED.load(Ordering::Relaxed) {
        Err(SyncError::Cancelled)
    } else {
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct SyncConfig {
    pub audio_stream: String,
    pub max_offset_ms: i64,
    pub max_split_offset_ms: i64,
    pub split_penalty: f64,
    pub snap_ms: u64,
    pub lead_in_ms: u64,
    pub end_adjust_ms: u64,
    pub trail_out_ms: u64,
    pub fps_search: bool,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            audio_stream: "a:0".to_owned(),
            max_offset_ms: 60_000,
            max_split_offset_ms: 15_000,
            split_penalty: 7.0,
            snap_ms: 350,
            lead_in_ms: 50,
            end_adjust_ms: 600,
            trail_out_ms: 450,
            fps_search: true,
        }
    }
}

impl SyncConfig {
    pub fn validate(&self) -> Result<(), SyncError> {
        validate_audio_stream(&self.audio_stream)?;
        if !(0..=600_000).contains(&self.max_offset_ms)
            || !(0..=60_000).contains(&self.max_split_offset_ms)
        {
            return Err(SyncError::Config(
                "offset bounds must be within 0..=600000 ms globally and 0..=60000 ms locally"
                    .into(),
            ));
        }
        if self.end_adjust_ms > 5_000 {
            return Err(SyncError::Config(
                "end adjustment must be at most 5000 ms".into(),
            ));
        }
        if self.trail_out_ms > 1_500 {
            return Err(SyncError::Config(
                "trail-out linger must be at most 1500 ms".into(),
            ));
        }
        if self.lead_in_ms > 500 {
            return Err(SyncError::Config("lead-in must be at most 500 ms".into()));
        }
        if !self.split_penalty.is_finite() || self.split_penalty < 0.0 || self.snap_ms > 5000 {
            return Err(SyncError::Config(
                "split penalty must be finite and nonnegative; snapping must be within 0..=5000 ms"
                    .into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SplitSegment {
    pub start_cue: usize,
    pub end_cue: usize,
    pub shift_ms: i64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SyncReport {
    pub video_path: Option<String>,
    pub wav_path: Option<String>,
    pub subtitle_in: Option<String>,
    pub subtitle_out: Option<String>,
    pub audio_duration_ms: u64,
    pub speech_segments_count: usize,
    pub global_offset_ms: i64,
    pub fps_ratio: f64,
    pub split_segments: Vec<SplitSegment>,
    pub cues_total: usize,
    pub cues_snapped: usize,
    #[serde(default)]
    pub cues_end_adjusted: usize,
    pub overlap_score_before: f64,
    pub overlap_score_after: f64,
    pub max_cue_delta_ms: u64,
    pub median_cue_delta_ms: f64,
}

pub fn sync_subtitles_with_vad(
    doc: &mut SubtitleDocument,
    vad: &VadResult,
    config: &SyncConfig,
) -> Result<SyncReport, SyncError> {
    sync_subtitles_with_vad_diagnostics(doc, vad, config, None)
}

/// Replace diagnostics on success and preserve their previous contents on failure.
pub fn sync_subtitles_with_vad_diagnostics(
    doc: &mut SubtitleDocument,
    vad: &VadResult,
    config: &SyncConfig,
    diagnostics: Option<&mut SyncDiagnostics>,
) -> Result<SyncReport, SyncError> {
    let mut fresh = diagnostics.as_ref().map(|_| SyncDiagnostics::default());
    let report = sync_detected(doc, vad, config, fresh.as_mut(), None)?;
    if let Some((target, trace)) = diagnostics.zip(fresh) {
        *target = trace;
    }
    Ok(report)
}

fn sync_detected(
    doc: &mut SubtitleDocument,
    vad: &VadResult,
    config: &SyncConfig,
    diagnostics: Option<&mut SyncDiagnostics>,
    waveform: Option<&align::Waveform>,
) -> Result<SyncReport, SyncError> {
    check_cancelled()?;
    config.validate()?;
    validate_vad(vad)?;
    let signs = (!doc.sign_flags.is_empty()).then_some(doc.sign_flags.as_slice());
    let alignment = align::align(
        &doc.cues,
        doc.format,
        signs,
        vad,
        config,
        diagnostics,
        waveform,
    )?;
    check_cancelled()?;
    let mut deltas: Vec<_> = doc
        .cues
        .iter()
        .zip(&alignment.cues)
        .map(|(before, after)| before.start_ms.abs_diff(after.start_ms))
        .collect();
    deltas.sort_unstable();
    let mid = deltas.len() / 2;
    let median = if deltas.len().is_multiple_of(2) {
        (deltas[mid - 1] as f64 + deltas[mid] as f64) / 2.0
    } else {
        deltas[mid] as f64
    };
    doc.cues = alignment.cues;
    Ok(SyncReport {
        video_path: None,
        wav_path: None,
        subtitle_in: None,
        subtitle_out: None,
        audio_duration_ms: vad.duration_ms,
        speech_segments_count: vad.segments.len(),
        global_offset_ms: alignment.global_offset_ms,
        fps_ratio: alignment.fps_ratio,
        split_segments: alignment.split_segments,
        cues_total: doc.cues.len(),
        cues_snapped: alignment.cues_snapped,
        cues_end_adjusted: alignment.cues_end_adjusted,
        overlap_score_before: alignment.overlap_score_before,
        overlap_score_after: alignment.overlap_score_after,
        max_cue_delta_ms: deltas.last().copied().unwrap_or(0),
        median_cue_delta_ms: median,
    })
}

fn validate_vad(vad: &VadResult) -> Result<(), SyncError> {
    let ordered_spans = |spans: &[vad::TimeSpan]| {
        spans
            .iter()
            .all(|s| s.start_ms < s.end_ms && s.end_ms <= vad.duration_ms)
            && spans.windows(2).all(|s| s[0].end_ms <= s[1].start_ms)
    };
    if vad.frame_ms != FRAME_MS
        || vad.probability.len() != vad.activity.len()
        || vad.duration_ms.div_ceil(u64::from(FRAME_MS)) != vad.activity.len() as u64
        || vad.probability.iter().any(|p| !(0.0..=1.0).contains(p))
        || vad.activity.iter().any(|&p| p > 1)
        || (!vad.voiced_activity.is_empty()
            && (vad.voiced_activity.len() != vad.activity.len()
                || vad.voiced_activity.iter().any(|&p| p > 1)))
        || !ordered_spans(&vad.segments)
        || !ordered_spans(&vad.raw_segments)
        || (!vad.onset_anchors_ms.is_empty()
            && (vad.onset_anchors_ms.len() != vad.segments.len()
                || vad
                    .onset_anchors_ms
                    .iter()
                    .zip(&vad.segments)
                    .any(|(&onset, span)| {
                        onset > span.start_ms || span.start_ms - onset > MAX_ONSET_LOOKBACK_MS
                    })))
    {
        return Err(SyncError::Audio(
            "expected a valid 10 ms speech activity timeline".into(),
        ));
    }
    if !vad.activity.contains(&1) || vad.segments.is_empty() {
        return Err(SyncError::NoSpeech);
    }
    if !vad.activity.contains(&0) {
        return Err(SyncError::Audio(
            "speech activity is continuous; no silent boundaries can anchor an alignment".into(),
        ));
    }
    let speech_ms: u64 = vad.segments.iter().map(|s| s.end_ms - s.start_ms).sum();
    // Require at least one second or 1% of the timeline, whichever is shorter.
    if speech_ms < vad.duration_ms.div_ceil(100).min(1000) {
        return Err(SyncError::Audio(
            "too little speech activity to anchor an alignment".into(),
        ));
    }
    Ok(())
}

pub fn sync_file_to_video(
    video: &Path,
    input: &Path,
    output: &Path,
    ffmpeg_bin: &str,
    config: &SyncConfig,
) -> Result<SyncReport, SyncError> {
    sync_file_to_video_with_report(video, input, output, ffmpeg_bin, config, None)
}

#[doc(hidden)]
pub fn sync_file_to_video_with_report(
    video: &Path,
    input: &Path,
    output: &Path,
    ffmpeg_bin: &str,
    config: &SyncConfig,
    json_report: Option<&Path>,
) -> Result<SyncReport, SyncError> {
    sync_file_to_video_with_timeout(
        video,
        input,
        output,
        ffmpeg_bin,
        config,
        json_report,
        audio::DEFAULT_FFMPEG_TIMEOUT,
    )
}

/// Synchronize from video while limiting the FFmpeg extraction time.
pub fn sync_file_to_video_with_timeout(
    video: &Path,
    input: &Path,
    output: &Path,
    ffmpeg_bin: &str,
    config: &SyncConfig,
    json_report: Option<&Path>,
    timeout: Duration,
) -> Result<SyncReport, SyncError> {
    sync_file_to_video_with_diagnostics(
        video,
        input,
        output,
        ffmpeg_bin,
        config,
        json_report,
        timeout,
        None,
    )
}

/// Synchronize from video and replace diagnostics only after successful publication.
#[allow(clippy::too_many_arguments)]
pub fn sync_file_to_video_with_diagnostics(
    video: &Path,
    input: &Path,
    output: &Path,
    ffmpeg_bin: &str,
    config: &SyncConfig,
    json_report: Option<&Path>,
    timeout: Duration,
    diagnostics: Option<&mut SyncDiagnostics>,
) -> Result<SyncReport, SyncError> {
    publication::reject_output_alias(output, json_report)?;
    let mut fresh = diagnostics.as_ref().map(|_| SyncDiagnostics::default());
    let mut probe = None;
    let (bytes, mut report) = prepare_file(input, output, config, fresh.as_mut(), |_| {
        Ok((
            audio::VIDEO_SAMPLE_RATE,
            audio::extract_with_trace(
                video,
                ffmpeg_bin,
                timeout,
                &config.audio_stream,
                &mut probe,
            )?,
        ))
    })?;
    report.video_path = Some(video.to_string_lossy().into_owned());
    publish_result(output, &bytes, &report, json_report)?;
    if let Some((target, mut trace)) = diagnostics.zip(fresh) {
        trace.audio_probe = probe;
        *target = trace;
    }
    Ok(report)
}

pub fn sync_file_to_wav(
    wav: &Path,
    input: &Path,
    output: &Path,
    config: &SyncConfig,
) -> Result<SyncReport, SyncError> {
    sync_file_to_wav_with_report(wav, input, output, config, None)
}

#[doc(hidden)]
pub fn sync_file_to_wav_with_report(
    wav: &Path,
    input: &Path,
    output: &Path,
    config: &SyncConfig,
    json_report: Option<&Path>,
) -> Result<SyncReport, SyncError> {
    sync_file_to_wav_with_diagnostics(wav, input, output, config, json_report, None)
}

/// Synchronize from WAV and replace diagnostics only after successful publication.
pub fn sync_file_to_wav_with_diagnostics(
    wav: &Path,
    input: &Path,
    output: &Path,
    config: &SyncConfig,
    json_report: Option<&Path>,
    diagnostics: Option<&mut SyncDiagnostics>,
) -> Result<SyncReport, SyncError> {
    if validate_audio_stream(&config.audio_stream)? != "a:0" {
        return Err(SyncError::Config(
            "--audio-stream requires video input".into(),
        ));
    }
    publication::reject_output_alias(output, json_report)?;
    let mut fresh = diagnostics.as_ref().map(|_| SyncDiagnostics::default());
    let (bytes, mut report) = prepare_file(input, output, config, fresh.as_mut(), |doc| {
        audio::read_wav_with_preflight(wav, |rate, samples| {
            align::preflight_pcm(&doc.cues, config, rate, samples)
        })
    })?;
    report.wav_path = Some(wav.to_string_lossy().into_owned());
    publish_result(output, &bytes, &report, json_report)?;
    if let Some((target, trace)) = diagnostics.zip(fresh) {
        *target = trace;
    }
    Ok(report)
}

fn prepare_file(
    input: &Path,
    output: &Path,
    config: &SyncConfig,
    diagnostics: Option<&mut SyncDiagnostics>,
    load_audio: impl FnOnce(&SubtitleDocument) -> Result<(u32, Vec<i16>), SyncError>,
) -> Result<(Vec<u8>, SyncReport), SyncError> {
    check_cancelled()?;
    config.validate()?;
    if output
        .try_exists()
        .map_err(|e| SyncError::io("Check subtitle output", e))?
    {
        return Err(SyncError::Subtitle(
            "choose a new subtitle output path; existing files are not replaced".into(),
        ));
    }
    let text = String::from_utf8(input::read_bytes(
        input,
        MAX_SUBTITLE_BYTES,
        "Read UTF-8 subtitle input",
    )?)
    .map_err(|error| {
        SyncError::io(
            "Read UTF-8 subtitle input",
            std::io::Error::new(std::io::ErrorKind::InvalidData, error),
        )
    })?;
    let mut doc = SubtitleDocument::parse(&text, Some(input))?;
    if SubtitleFormat::from_path(output).is_some_and(|format| format != doc.format) {
        return Err(SyncError::Subtitle(
            "output extension does not match the input subtitle format".into(),
        ));
    }
    let (rate, pcm) = load_audio(&doc)?;
    let mut report = sync_subtitles_with_pcm(&mut doc, &pcm, rate, config, diagnostics)?;
    drop(pcm);
    let bytes = doc.serialize()?.into_bytes();
    report.subtitle_in = Some(input.to_string_lossy().into_owned());
    report.subtitle_out = Some(output.to_string_lossy().into_owned());
    Ok((bytes, report))
}

/// Align decoded PCM using the same VAD and waveform pipeline as file synchronization.
/// On failure, any previously supplied diagnostics remain intact.
pub fn sync_subtitles_with_pcm(
    doc: &mut SubtitleDocument,
    pcm: &[i16],
    rate: u32,
    config: &SyncConfig,
    diagnostics: Option<&mut SyncDiagnostics>,
) -> Result<SyncReport, SyncError> {
    check_cancelled()?;
    config.validate()?;
    align::preflight_pcm(&doc.cues, config, rate, pcm.len() as u64)?;
    let vad = extract_speech_activity_cancellable(pcm, rate, FRAME_MS)?;
    let mut fresh = diagnostics.as_ref().map(|_| SyncDiagnostics::default());
    let waveform = (config.snap_ms != 0 || config.end_adjust_ms != 0 || fresh.is_some())
        .then(|| align::Waveform::new(pcm, rate))
        .transpose()?;
    let report = sync_detected(doc, &vad, config, fresh.as_mut(), waveform.as_ref())?;
    if let Some((target, trace)) = diagnostics.zip(fresh) {
        *target = trace;
    }
    Ok(report)
}

#[doc(hidden)]
pub fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    publication::stage_bytes(path, bytes)?.publish()
}

fn publish_result(
    output: &Path,
    bytes: &[u8],
    report: &SyncReport,
    json_report: Option<&Path>,
) -> Result<(), SyncError> {
    let subtitle = publication::stage_bytes(output, bytes)?;
    let receipt = json_report
        .map(|path| {
            let mut bytes = serde_json::to_vec_pretty(report).map_err(SyncError::Json)?;
            bytes.push(b'\n');
            publication::stage_bytes(path, &bytes)
        })
        .transpose()?;
    // Both payloads are complete before either final name becomes visible.
    publication::publish_pair(subtitle, receipt)
}

#[cfg(test)]
mod cancel_tests {
    #[test]
    fn reset_cancel_isolated() {
        const CHILD: &str = "SUBSYNC_RESET_CANCEL_CHILD";
        if std::env::var_os(CHILD).is_none() {
            assert!(
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "cancel_tests::reset_cancel_isolated"])
                    .env(CHILD, "1")
                    .status()
                    .unwrap()
                    .success()
            );
            return;
        }
        super::request_cancel();
        assert!(matches!(
            super::check_cancelled(),
            Err(super::SyncError::Cancelled)
        ));
        super::reset_cancel();
        assert!(super::check_cancelled().is_ok());
    }
}

#[cfg(test)]
#[test]
fn p111_skip_inactive_waveform_counts_construction() -> Result<(), SyncError> {
    let text = "1\n00:00:01,000 --> 00:00:02,000\nAuthored\n";
    let pcm = [0; 16000];
    for (snap_ms, end_adjust_ms, read_trace, expected) in [
        (0, 0, false, 0),
        (0, 0, true, 1),
        (350, 0, false, 1),
        (0, 600, false, 1),
        (350, 600, false, 1),
    ] {
        let mut doc = SubtitleDocument::parse(text, None)?;
        let mut trace = SyncDiagnostics::default();
        let config = SyncConfig {
            snap_ms,
            end_adjust_ms,
            ..SyncConfig::default()
        };
        let before = align::BUILD_COUNT.get();
        assert!(matches!(
            sync_subtitles_with_pcm(
                &mut doc,
                &pcm,
                16_000,
                &config,
                read_trace.then_some(&mut trace),
            ),
            Err(SyncError::NoSpeech)
        ));
        assert_eq!(align::BUILD_COUNT.get() - before, expected);
    }
    Ok(())
}
