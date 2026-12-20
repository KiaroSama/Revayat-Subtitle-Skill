#![forbid(unsafe_code)]

use proptest::prelude::*;
use subsync_rs::{
    SubtitleDocument,
    audio::{read_wav_pcm16, write_wav_pcm16},
};

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn arbitrary_utf8_subtitles_do_not_panic(text in any::<String>()) {
        let _ = SubtitleDocument::parse(&text, None);
    }

    #[test]
    fn arbitrary_wav_bytes_do_not_panic(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        let _ = read_wav_pcm16(file.path());
    }

    #[test]
    fn wav_round_trip(samples in prop::collection::vec(any::<i16>(), 1..2048)) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audio.wav");
        write_wav_pcm16(&path, 16_000, &samples).unwrap();
        prop_assert_eq!(read_wav_pcm16(&path).unwrap(), (16_000, samples));
    }
    #[test]
    fn untimed_round_trip(text in "[a-zA-Z0-9]{1,40}") {
        let srt = format!("1
00:00:01,000 --> 00:00:02,000
{text}
");
        let ass = format!("[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{text}
");
        for (ext, input) in [("srt", srt), ("ass", ass)] {
            let path = std::path::PathBuf::from(format!("test.{ext}"));
            let doc = SubtitleDocument::parse(&input, Some(&path)).unwrap();
            let restored = SubtitleDocument::parse(&doc.serialize().unwrap(), Some(&path)).unwrap();
            prop_assert!(doc.has_same_untimed_content(&restored));
        }
    }

    #[test]
    fn alignment_replays_and_diagnostics_preserve_results(start in 400..1200u64) {
        use subsync_rs::{SyncConfig, SyncDiagnostics, sync_subtitles_with_vad, sync_subtitles_with_vad_diagnostics, validate_reported_timing, vad::{VadResult, TimeSpan}};
        let mut activity = vec![0; 400];
        let frame = (start / 10) as usize;
        activity[frame..frame + 80].fill(1);
        let span = TimeSpan { start_ms: (frame * 10) as u64, end_ms: (frame * 10 + 800) as u64 };
        let vad = VadResult { frame_ms: 10, duration_ms: 4000, probability: activity.iter().map(|&x| f32::from(x)).collect(), activity, voiced_activity: vec![], segments: vec![span], raw_segments: vec![span], onset_anchors_ms: vec![] };
        let srt = "1
00:00:00,500 --> 00:00:01,300
Dialogue stays private
";
        let path = std::path::Path::new("input.srt");
        let mut plain = SubtitleDocument::parse(srt, Some(path)).unwrap();
        let mut traced = SubtitleDocument::parse(srt, Some(path)).unwrap();
        let before = plain.cues.clone();
        let config = SyncConfig::default();
        let report = sync_subtitles_with_vad(&mut plain, &vad, &config).unwrap();
        let mut diagnostics = SyncDiagnostics::default();
        let traced_report = sync_subtitles_with_vad_diagnostics(&mut traced, &vad, &config, Some(&mut diagnostics)).unwrap();
        validate_reported_timing(&before, &plain.cues, plain.format, &report, &config).unwrap();
        prop_assert_eq!(plain.cues, traced.cues);
        prop_assert_eq!(serde_json::to_value(report).unwrap(), serde_json::to_value(traced_report).unwrap());
        prop_assert!(!serde_json::to_string(&diagnostics).unwrap().contains("Dialogue stays private"));
    }
}

#[test]
fn p093_rasterize_overlap() {
    use subsync_rs::{SubtitleCue, align::build_subtitle_activity};
    let cues: Vec<_> = [(2, 5), (6, 9), (14, 97), (30, 46), (40, 300), (300, 311)]
        .into_iter()
        .map(|(start_ms, end_ms)| SubtitleCue { start_ms, end_ms })
        .collect();
    for (frames, width) in [(32, 10_u32), (4, 10), (0, 10), (4, 0), (32, 7)] {
        let old: Vec<_> = (0..frames)
            .map(|index| {
                let start = index as u64 * u64::from(width);
                let end = start + u64::from(width);
                if width == 0 {
                    return 0.0;
                }
                cues.iter()
                    .map(|cue| {
                        cue.end_ms.min(end).saturating_sub(cue.start_ms.max(start)) as f32
                            / width as f32
                    })
                    .fold(0.0_f32, f32::max)
            })
            .collect();
        assert_eq!(build_subtitle_activity(&cues, frames, width), old);
    }
}
