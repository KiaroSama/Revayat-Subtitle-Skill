#![forbid(unsafe_code)]

use serde::Deserialize;
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::Instant,
};
use subsync_rs::{
    MAX_SUBTITLE_BYTES, SubtitleDocument, SyncConfig, audio, open_bounded_regular_file,
    sync_subtitles_with_vad, vad,
};

const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
struct Case {
    video: PathBuf,
    subtitle: PathBuf,
    expected_onsets_ms: Vec<u64>,
}

fn corpus_file(base: &Path, relative: &Path) -> io::Result<PathBuf> {
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Benchmark case paths must be relative without parent components",
        ));
    }
    let path = base.join(relative).canonicalize()?;
    if !path.starts_with(base) || !fs::metadata(&path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Benchmark cases require regular files inside the manifest directory",
        ));
    }
    Ok(path)
}

fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_bounded_regular_file(path, limit)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Benchmark input exceeds its size limit",
        ));
    }
    Ok(bytes)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest =
        PathBuf::from(std::env::args_os().nth(1).ok_or("missing manifest path")?).canonicalize()?;
    let base = manifest.parent().ok_or("missing manifest directory")?;
    let cases: Vec<Case> = serde_json::from_slice(&read_limited(&manifest, MAX_MANIFEST_BYTES)?)?;
    for (index, case) in cases.into_iter().enumerate() {
        let subtitle = corpus_file(base, &case.subtitle)?;
        let video = corpus_file(base, &case.video)?;
        let text = String::from_utf8(read_limited(&subtitle, MAX_SUBTITLE_BYTES)?)?;
        let mut doc = SubtitleDocument::parse(&text, Some(&subtitle))?;
        if doc.cues.len() != case.expected_onsets_ms.len() || doc.cues.is_empty() {
            return Err("provide one expected onset per cue".into());
        }
        let start = Instant::now();
        let pcm = audio::extract_pcm_via_ffmpeg(&video, "ffmpeg")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_only_accepts_regular_files_inside_the_corpus() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let base = root.path().join("corpus");
        fs::create_dir_all(base.join("nested"))?;
        let base = base.canonicalize()?;
        let outside = root.path().join("outside.srt");
        fs::write(&outside, "unrelated")?;
        let subtitle = base.join("nested").join("inside.srt");
        fs::write(&subtitle, "local")?;
        assert_eq!(
            corpus_file(&base, Path::new("nested/inside.srt"))?,
            subtitle.canonicalize()?
        );
        assert!(corpus_file(&base, Path::new("../outside.srt")).is_err());
        assert!(corpus_file(&base, &outside).is_err());
        assert!(corpus_file(&base, Path::new("nested")).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside, base.join("outside-alias.srt"))?;
            assert!(corpus_file(&base, Path::new("outside-alias.srt")).is_err());
        }
        Ok(())
    }

    #[test]
    fn benchmark_reads_bounded_bytes() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let input = root.path().join("manifest.json");
        fs::write(&input, b"[]")?;
        assert_eq!(read_limited(&input, 2)?, b"[]");
        assert!(read_limited(&input, 1).is_err());
        assert!(read_limited(root.path(), 2).is_err());
        Ok(())
    }
}
