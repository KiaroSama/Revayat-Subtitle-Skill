use std::{fs, io, path::Path, time::Duration};
use subsync_rs::{
    SubtitleDocument, SyncConfig, SyncError, audio, sync_file_to_video,
    sync_file_to_video_with_timeout, sync_file_to_wav, sync_file_to_wav_with_report,
    sync_subtitles_with_vad,
    vad::{TimeSpan, VadResult},
    validate_reported_timing,
};

const SRT: &str = "1\r\n00:00:01,650 --> 00:00:02,270\r\n<i>Cue one</i>\r\n\r\n2\r\n00:00:02,890 --> 00:00:03,930\r\nCue two\r\n\r\n3\r\n00:00:05,010 --> 00:00:05,780\r\nCue three\r\n\r\n4\r\n00:00:06,410 --> 00:00:07,940\r\nCue four\r\n";

fn speech_fixture(path: &Path) -> Result<(), SyncError> {
    let intervals = [(350, 970), (1590, 2630), (3710, 4480), (5110, 6640)];
    let samples: Vec<_> = (0..8 * 16_000u64)
        .map(|i| {
            if intervals
                .iter()
                .any(|&(start, end)| (start * 16..end * 16).contains(&i))
            {
                [400.0, 1200.0, 2400.0]
                    .into_iter()
                    .map(|hz| 3500.0 * (std::f64::consts::TAU * hz * i as f64 / 16000.0).sin())
                    .sum::<f64>() as i16
            } else {
                (i * 4093 % 131) as i16 - 65
            }
        })
        .collect();
    audio::write_wav_pcm16(path, 16_000, &samples)
}

#[test]
fn library_wav_receipt_replays_with_identical_untimed_content()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let wav = root.path().join("sound.wav");
    let source = root.path().join("source.srt");
    let output = root.path().join("aligned.SRT");
    let receipt = root.path().join("receipt.json");
    fs::write(&source, SRT)?;
    speech_fixture(&wav)?;
    let config = SyncConfig {
        fps_search: false,
        ..SyncConfig::default()
    };
    let report = sync_file_to_wav_with_report(&wav, &source, &output, &config, Some(&receipt))?;
    let input = SubtitleDocument::parse(SRT, Some(&source))?;
    let aligned = SubtitleDocument::parse(&fs::read_to_string(&output)?, Some(&output))?;
    assert!(input.has_same_untimed_content(&aligned));
    assert_ne!(input.cues, aligned.cues);
    assert_eq!(fs::read_to_string(source)?, SRT);
    validate_reported_timing(&input.cues, &aligned.cues, aligned.format, &report, &config)?;
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(receipt)?)?;
    assert_eq!(saved, serde_json::to_value(report)?);
    Ok(())
}

#[test]
fn file_sync_rejects_bad_subtitle_before_attempting_media_extraction() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source.srt");
    let video = root.path().join("does-not-exist.mp4");
    let output = root.path().join("aligned.ass");
    fs::write(&source, SRT)?;
    let config = SyncConfig::default();
    let error = sync_file_to_video(&video, &source, &output, "ffmpeg", &config).unwrap_err();
    assert!(error.to_string().contains("output extension"));
    let output = root.path().join("aligned.srt");
    let error = sync_file_to_video_with_timeout(
        &video,
        &source,
        &output,
        "ffmpeg",
        &config,
        None,
        Duration::from_secs(2),
    )
    .unwrap_err();
    assert!(error.to_string().contains("Open video input"));
    assert!(!output.exists());
    fs::write(&source, [0xff, 0xfe])?;
    let error = sync_file_to_wav(&video, &source, &output, &config).unwrap_err();
    assert!(error.to_string().contains("Read UTF-8 subtitle input"));
    assert_eq!(fs::read(source)?, [0xff, 0xfe]);
    assert!(!output.exists());
    Ok(())
}

fn valid_vad() -> VadResult {
    let span = TimeSpan {
        start_ms: 1000,
        end_ms: 1500,
    };
    let activity: Vec<_> = (0..200)
        .map(|i| u8::from((100..150).contains(&i)))
        .collect();
    VadResult {
        frame_ms: 10,
        duration_ms: 2000,
        probability: activity.iter().copied().map(f32::from).collect(),
        voiced_activity: activity.clone(),
        activity,
        segments: vec![span],
        raw_segments: vec![span],
        onset_anchors_ms: vec![980],
    }
}

#[test]
fn malformed_speech_evidence_does_not_change_cues() -> Result<(), SyncError> {
    let changes: [fn(&mut VadResult); 7] = [
        |vad| vad.probability[0] = f32::NAN,
        |vad| vad.activity[0] = 2,
        |vad| vad.voiced_activity[0] = 2,
        |vad| vad.raw_segments[0].end_ms = vad.duration_ms + 1,
        |vad| vad.segments.push(vad.segments[0]),
        |vad| vad.onset_anchors_ms[0] = vad.segments[0].start_ms + 1,
        |vad| vad.onset_anchors_ms[0] = 0,
    ];
    let mut doc = SubtitleDocument::parse(SRT, Some(Path::new("input.srt")))?;
    let original = doc.cues.clone();
    for (index, change) in changes.into_iter().enumerate() {
        let mut vad = valid_vad();
        change(&mut vad);
        let error = sync_subtitles_with_vad(&mut doc, &vad, &SyncConfig::default()).unwrap_err();
        assert!(
            error.to_string().contains("valid 10 ms"),
            "case {index}: {error}"
        );
        assert_eq!(doc.cues, original);
    }
    assert_eq!(doc.serialize()?, SRT);
    Ok(())
}

fn riff(chunks: &[u8]) -> Vec<u8> {
    let mut data = b"RIFF".to_vec();
    data.extend_from_slice(&(4 + chunks.len() as u32).to_le_bytes());
    data.extend_from_slice(b"WAVE");
    data.extend_from_slice(chunks);
    data
}

#[test]
fn riff_declared_boundaries_reject_incomplete_headers_and_chunks()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let wav = root.path().join("audio.wav");
    let valid_fmt = b"fmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0";
    let invalid_length = b"RIFF\x20\0\0\0WAVE";
    for (bytes, diagnostic) in [
        (invalid_length.to_vec(), "invalid RIFF length"),
        (riff(b"fmt "), "truncated WAV chunk header"),
        (riff(b"JUNK\x04\0\0\0ab"), "truncated WAV chunk"),
        (riff(b"JUNK\x01\0\0\0a"), "missing WAV padding byte"),
        (riff(b"data\x02\0\0\0ab"), "missing WAV format chunk"),
        (riff(valid_fmt), "missing WAV data chunk"),
    ] {
        fs::write(&wav, bytes)?;
        let error = audio::read_wav_pcm16(&wav).unwrap_err();
        assert!(error.to_string().contains(diagnostic), "{error}");
    }
    let chunks = [
        b"JUNK\x01\0\0\0a\0".as_slice(),
        valid_fmt,
        b"data\x04\0\0\0\xfe\xff\x03\0",
    ]
    .concat();
    fs::write(&wav, riff(&chunks))?;
    assert_eq!(audio::read_wav_pcm16(&wav)?, (16_000, vec![-2, 3]));
    Ok(())
}

#[test]
fn cue_diagnostics_identify_the_damaged_timing_field() {
    for (ext, text, context) in [
        ("srt", "1\n", "missing cue timing"),
        (
            "srt",
            "1\n00:00:00,000 - 00:00:01,000\nText",
            "missing SRT timing arrow",
        ),
        (
            "srt",
            "1\nbad --> 00:00:01,000\nText",
            "invalid start timestamp",
        ),
        (
            "srt",
            "1\n00:00:00,000 --> bad\nText",
            "invalid end timestamp",
        ),
        (
            "ass",
            "[Events]\nFormat: Layer, Start, End, Text\nDialogue: 0,0:00:01.00",
            "too few ASS dialogue fields",
        ),
        (
            "ass",
            "[Events]\nFormat: Layer, Text, Start, End\nDialogue: 0,missing,timing",
            "too few ASS dialogue fields",
        ),
    ] {
        let path = std::path::PathBuf::from("input").with_extension(ext);
        let error = SubtitleDocument::parse(text, Some(&path)).unwrap_err();
        assert!(error.to_string().contains(context), "{error}");
    }
}

#[test]
fn p054_library_output_alias() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let wav = root.path().join("audio.wav");
    let source = root.path().join("source.srt");
    let output = root.path().join("aligned.srt");
    let mut aliases = vec![output.clone(), root.path().join("./aligned.srt")];
    if cfg!(windows) {
        aliases.push(root.path().join("ALIGNED.SRT"));
    }
    let config = SyncConfig::default();
    for alias in aliases {
        let error = sync_file_to_wav_with_report(&wav, &source, &output, &config, Some(&alias))
            .unwrap_err();
        assert!(error.to_string().contains("different output files"));
        let error = sync_file_to_video_with_timeout(
            &wav,
            &source,
            &output,
            "ffmpeg",
            &config,
            Some(&alias),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(error.to_string().contains("different output files"));
        assert!(!output.exists());
        assert!(!alias.exists());
    }
    speech_fixture(&wav)?;
    fs::write(&source, SRT)?;
    let receipt = root.path().join("receipt.json");
    sync_file_to_wav_with_report(&wav, &source, &output, &config, Some(&receipt))?;
    assert!(output.is_file() && receipt.is_file());
    Ok(())
}

#[test]
fn p071_duplicate_wav_data() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let input = root.path().join("duplicate.wav");
    let format = b"fmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0";
    let data = b"data\x02\0\0\0\x2a\0";
    let odd = b"JUNK\x01\0\0\0a\0";
    let valid = [format.as_slice(), data, odd].concat();
    fs::write(&input, riff(&valid))?;
    assert_eq!(audio::read_wav_pcm16(&input)?, (16000, vec![42]));
    for second in [data.as_slice(), b"data\0\0\0\0"] {
        let bytes = [valid.as_slice(), second].concat();
        fs::write(&input, riff(&bytes))?;
        assert!(
            matches!(audio::read_wav_pcm16(&input), Err(SyncError::Audio(message)) if message.contains("duplicate WAV data"))
        );
    }
    fs::write(&input, riff(&[valid.as_slice(), b"data"].concat()))?;
    assert!(
        matches!(audio::read_wav_pcm16(&input), Err(SyncError::Audio(message)) if message.contains("truncated WAV chunk header"))
    );
    Ok(())
}

#[test]
fn p072_reuse_sync_diagnostics() -> Result<(), Box<dyn std::error::Error>> {
    use subsync_rs::{
        SyncDiagnostics,
        diagnostics::{AudioMix, AudioProbeTrace},
        sync_file_to_wav_with_diagnostics,
    };

    let root = tempfile::tempdir()?;
    let wav = root.path().join("audio.wav");
    let source = root.path().join("source.srt");
    speech_fixture(&wav)?;
    let config = SyncConfig::default();
    let mut reused = SyncDiagnostics {
        audio_probe: Some(AudioProbeTrace {
            has_center: true,
            mode: AudioMix::Center,
        }),
        ..SyncDiagnostics::default()
    };
    for (index, text) in [SRT, SRT.split("\r\n\r\n").next().unwrap()]
        .into_iter()
        .enumerate()
    {
        fs::write(&source, text)?;
        let mut fresh = SyncDiagnostics::default();
        for (name, trace) in [("reused", &mut reused), ("fresh", &mut fresh)] {
            sync_file_to_wav_with_diagnostics(
                &wav,
                &source,
                &root.path().join(format!("{name}-{index}.srt")),
                &config,
                None,
                Some(trace),
            )?;
        }
        assert_eq!(
            serde_json::to_value(&reused)?,
            serde_json::to_value(&fresh)?
        );
        assert_eq!(reused.cue_decisions.len(), if index == 0 { 4 } else { 1 });
        assert!(
            reused
                .cue_decisions
                .iter()
                .enumerate()
                .all(|(i, cue)| i == cue.cue_index)
        );
    }
    let old = serde_json::to_value(&reused)?;
    assert!(
        sync_file_to_wav_with_diagnostics(
            &root.path().join("missing.wav"),
            &source,
            &root.path().join("invalid.srt"),
            &config,
            None,
            Some(&mut reused)
        )
        .is_err()
    );
    assert_eq!(serde_json::to_value(&reused)?, old);
    Ok(())
}

#[test]
fn p091_stream_wav_pcm() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let oracle = root.path().join("oracle.wav");
    let input = root.path().join("chunks.wav");
    let samples = [i16::MIN, -1, 0, 1, i16::MAX];
    audio::write_wav_pcm16(&oracle, 44_100, &samples)?;
    let normal = fs::read(&oracle)?;
    let reordered = [&normal[36..], b"JUNK\x01\0\0\0a\0", &normal[12..36]].concat();
    fs::write(&input, riff(&reordered))?;
    assert_eq!(
        audio::read_wav_pcm16(&input)?,
        audio::read_wav_pcm16(&oracle)?
    );
    let mut invalid = riff(&reordered);
    invalid.truncate(invalid.len() - 1);
    fs::write(&input, invalid)?;
    assert!(audio::read_wav_pcm16(&input).is_err());
    Ok(())
}
