use crate::{
    cli::SyncBatchArgs,
    commands::write_json,
    sync_bridge::{Source, SyncOptions, path_text, sync_subtitle_to_video},
};
use anyhow::{Result, anyhow, bail, ensure};
use revayat_core::{
    publication::{publish_bytes, sync_directory_path},
    runtime::{diagnostic::redact, files::is_link_reparse},
    workflow::workspace::episode_identity,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};
use subsync_rs::same_planned_path;

// An explicit second episode endpoint after a dash is ambiguous even when
// the release omits its repeated season prefix (S01E01-E02).
fn has_compact_range_endpoint(mut suffix: &[u8]) -> bool {
    while matches!(suffix.first(), Some(b' ' | b'\t')) {
        suffix = &suffix[1..];
    }
    let Some(mut rest) = suffix.strip_prefix(b"-") else {
        return false;
    };
    while matches!(rest.first(), Some(b' ' | b'\t')) {
        rest = &rest[1..];
    }
    let digits = if matches!(rest.first(), Some(b'E' | b'e')) {
        &rest[1..]
    } else if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case(b"OVA") {
        &rest[3..]
    } else {
        return false;
    };
    let len = digits.iter().take_while(|b| b.is_ascii_digit()).count();
    (len == 2 || (len == 3 && digits[0] != b'0'))
        && (len == digits.len() || !digits[len].is_ascii_alphanumeric())
}

fn batch_episode_key(stem: &str) -> Option<String> {
    if episode_identity(stem).is_some() {
        return Some(stem.to_owned());
    }
    // PT-10: Extract a single unambiguous SxxEyy / Sx - yy / SxxOVAyy token from release filenames.
    let bytes = stem.as_bytes();
    let is_alnum = |b: u8| b.is_ascii_alphanumeric();
    let mut matches = BTreeSet::new();
    let mut i = 0;
    while i < bytes.len() {
        let boundary_before = i == 0 || !is_alnum(bytes[i - 1]);
        if boundary_before && matches!(bytes[i], b'S' | b's') {
            let s_digits = bytes[i + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if (1..=2).contains(&s_digits) {
                let season_num = stem[i + 1..i + 1 + s_digits].parse::<u32>().ok()?;
                if (1..=99).contains(&season_num) {
                    let mut pos = i + 1 + s_digits;
                    let mut rest = &bytes[pos..];
                    let kind = if matches!(rest.first(), Some(b'E' | b'e')) {
                        pos += 1;
                        rest = &bytes[pos..];
                        Some("E")
                    } else if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case(b"OVA") {
                        pos += 3;
                        rest = &bytes[pos..];
                        Some("OVA")
                    } else {
                        // Fansub dash pattern such as "S2 - 01" or "S02-01".
                        let mut p = 0;
                        while p < rest.len() && matches!(rest[p], b' ' | b'\t' | b'.' | b'_') {
                            p += 1;
                        }
                        if p < rest.len() && rest[p] == b'-' {
                            p += 1;
                            while p < rest.len() && matches!(rest[p], b' ' | b'\t' | b'.' | b'_') {
                                p += 1;
                            }
                            pos += p;
                            rest = &bytes[pos..];
                            Some("E")
                        } else {
                            None
                        }
                    };
                    if let Some(kind) = kind {
                        let digits_len = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                        let boundary_after =
                            digits_len == rest.len() || !is_alnum(rest[digits_len]);
                        if boundary_after
                            && (digits_len == 2 || (digits_len == 3 && rest[0] != b'0'))
                        {
                            if has_compact_range_endpoint(&rest[digits_len..]) {
                                return None;
                            }
                            let number = std::str::from_utf8(&rest[..digits_len]).ok()?;
                            matches.insert(format!("S{season_num:02}{kind}{number}"));
                            i = pos + digits_len;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    (matches.len() == 1).then(|| matches.into_iter().next().expect("single match"))
}

const MEDIA_EXTENSIONS: &[&str] = &["mkv", "mp4", "webm", "mov", "avi", "m4v", "ts", "wav"];
const SUBTITLE_EXTENSIONS: &[&str] = &["ass", "ssa", "srt"];
const MAX_DIRECTORY_ENTRIES: usize = 4096;

fn episode_files(directory: &Path, extensions: &[&str]) -> Result<BTreeMap<String, PathBuf>> {
    let metadata = fs::symlink_metadata(directory)?;
    ensure!(
        metadata.is_dir() && !is_link_reparse(&metadata, directory)?,
        "Batch input must be a directory, not a link: {}",
        directory.display()
    );
    let directory = fs::canonicalize(directory)?;
    let mut episodes = BTreeMap::new();
    for (index, entry) in fs::read_dir(directory)?.enumerate() {
        ensure!(
            index < MAX_DIRECTORY_ENTRIES,
            "Batch input directory has too many entries"
        );
        let path = entry?.path();
        if !extensions.iter().any(|extension| {
            path.extension()
                .and_then(|actual| actual.to_str())
                .is_some_and(|actual| actual.eq_ignore_ascii_case(extension))
        }) {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)?;
        ensure!(
            metadata.is_file() && !is_link_reparse(&metadata, &path)?,
            "Batch input must be a regular file, not a link: {}",
            path.display()
        );
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(batch_episode_key)
            .ok_or_else(|| {
                anyhow!(
                    "Batch input needs an episode filename such as S01E01 or S01OVA01: {}",
                    path.display()
                )
            })?;
        ensure!(
            !episodes.contains_key(&stem),
            "Duplicate batch input for episode {stem}"
        );
        episodes.insert(stem, path);
    }
    Ok(episodes)
}

fn ensure_new_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => bail!("Batch output directory already exists: {}", path.display()),
    }
}

fn planned_dir(path: &Path, planned_parent: Option<&Path>) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    ensure_new_dir(&path)?;
    let leaf = path
        .file_name()
        .ok_or_else(|| anyhow!("Missing batch output directory name"))?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow!("Missing batch output directory parent"))?;
    let metadata = match fs::symlink_metadata(parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // Canonicalize the existing ancestor so both paths use the same Windows prefix.
            if let (Some(planned), Some(ancestor), Some(name)) =
                (planned_parent, parent.parent(), parent.file_name())
                && let Ok(ancestor_meta) = fs::symlink_metadata(ancestor)
                && ancestor_meta.is_dir()
                && !is_link_reparse(&ancestor_meta, ancestor)?
                && same_planned_path(&fs::canonicalize(ancestor)?.join(name), planned)
            {
                return Ok(planned.join(leaf));
            }
            return Err(error.into());
        }
        Err(error) => return Err(error.into()),
    };
    ensure!(
        metadata.is_dir() && !is_link_reparse(&metadata, parent)?,
        "Batch output parent must be a directory, not a link: {}",
        parent.display()
    );
    Ok(fs::canonicalize(parent)?.join(leaf))
}

fn make_dir(path: &Path) -> Result<()> {
    fs::create_dir(path)?;
    if let Some(parent) = path.parent() {
        sync_directory_path(parent)?;
    }
    Ok(())
}

pub(crate) fn run(args: SyncBatchArgs) -> Result<i32> {
    let stream = subsync_rs::validate_audio_stream(&args.audio_stream)?;
    let videos = episode_files(&args.videos_dir, MEDIA_EXTENSIONS)?;
    let subtitles = episode_files(&args.subtitles_dir, SUBTITLE_EXTENSIONS)?;
    ensure!(
        !videos.is_empty() || !subtitles.is_empty(),
        "No batch input files found"
    );
    let mut pairs = Vec::new();
    for (episode, video) in &videos {
        let subtitle = subtitles
            .get(episode)
            .ok_or_else(|| anyhow!("No subtitle for episode {episode}"))?;
        let wav = video
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"));
        ensure!(
            !wav || stream == "a:0",
            "--audio-stream requires video input for episode {episode}"
        );
        pairs.push((episode, video, subtitle, wav));
    }
    for episode in subtitles.keys() {
        ensure!(
            videos.contains_key(episode),
            "No video or WAV for episode {episode}"
        );
    }
    let output = planned_dir(&args.out_dir, None)?;
    let diagnostics = args
        .diagnostics_dir
        .as_deref()
        .map(|path| planned_dir(path, Some(&output)))
        .transpose()?;
    ensure!(
        diagnostics
            .as_ref()
            .is_none_or(|path| !same_planned_path(path, &output)),
        "--diagnostics-dir must differ from --out-dir"
    );
    let summary_path = output.join("sync-summary.json");
    path_text(&output)?;
    path_text(&summary_path)?;
    if let Some(path) = &diagnostics {
        path_text(path)?;
        ensure!(
            !same_planned_path(path, &summary_path),
            "--diagnostics-dir conflicts with a batch output file"
        );
    }
    let planned = pairs
        .into_iter()
        .map(|(episode, video, subtitle, wav)| {
            let destination = output.join(subtitle.file_name().expect("episode filename"));
            let receipt = output.join(format!("{episode}.json"));
            if let Some(path) = &diagnostics {
                ensure!(
                    !same_planned_path(path, &destination) && !same_planned_path(path, &receipt),
                    "--diagnostics-dir conflicts with a batch output file"
                );
            }
            let trace = diagnostics
                .as_ref()
                .map(|path| path.join(format!("{episode}.json")));
            for path in [video.as_path(), subtitle.as_path(), &destination, &receipt]
                .into_iter()
                .chain(trace.as_deref())
            {
                path_text(path)?;
            }
            Ok((episode, video, subtitle, wav, destination, receipt, trace))
        })
        .collect::<Result<Vec<_>>>()?;
    if args.dry_run {
        let rows = planned.iter().map(|(episode, video, subtitle, _, output, receipt, trace)| {
            let mut row = json!({
                "episode": episode, "video": path_text(video)?, "subtitle": path_text(subtitle)?,
                "output": path_text(output)?, "receipt": path_text(receipt)?,
            });
            if let Some(path) = trace {
                row["diagnostics"] = json!(path_text(path)?);
            }
            Ok(row)
        }).collect::<Result<Vec<_>>>()?;
        write_json(&json!({"dry_run": true, "pairs": rows}))?;
        return Ok(0);
    }
    subsync_rs::check_cancelled()?;
    make_dir(&output)?;
    if let Some(path) = &diagnostics {
        make_dir(path)?;
    }
    let mut rows = Vec::with_capacity(planned.len());
    let mut failed = false;
    let mut cancelled = false;
    for (episode, video, subtitle, wav, destination, receipt, trace) in planned {
        cancelled |= subsync_rs::check_cancelled().is_err();
        if cancelled || (failed && !args.continue_on_error) {
            rows.push(json!({"episode": episode, "status": "skipped"}));
            continue;
        }
        let source = if wav {
            Source::Wav(video)
        } else {
            Source::Video(video)
        };
        let result = sync_subtitle_to_video(
            source,
            subtitle,
            &destination,
            &SyncOptions {
                audio_stream: &stream,
                json_report: Some(&receipt),
                diagnostics: trace.as_deref(),
                ..SyncOptions::default()
            },
        );
        match result {
            Ok(_) => {
                let mut row = json!({
                    "episode": episode, "status": "synced", "subtitle": path_text(&destination)?,
                    "receipt": path_text(&receipt)?,
                });
                if let Some(path) = &trace {
                    row["diagnostics"] = json!(path_text(path)?);
                }
                rows.push(row);
            }
            Err(error) => {
                failed = true;
                cancelled |= subsync_rs::check_cancelled().is_err();
                let message = redact(&error.to_string());
                rows.push(json!({"episode": episode, "status": "failed", "error": message}));
            }
        }
    }
    let summary: Value = json!({"version": 1, "episodes": rows, "cancelled": cancelled});
    let mut bytes = serde_json::to_vec_pretty(&summary)?;
    bytes.push(b'\n');
    publish_bytes(&summary_path, &bytes)?;
    write_json(&summary)?;
    Ok(if cancelled {
        130
    } else if failed {
        2
    } else {
        0
    })
}
