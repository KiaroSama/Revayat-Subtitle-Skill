use crate::{
    cli::SyncBatchArgs,
    commands::write_json,
    sync_bridge::{Source, SyncOptions, sync_subtitle_to_video},
};
use anyhow::{Result, anyhow, bail, ensure};
use revayat_core::{
    publication::{publish_bytes, sync_directory_path},
    runtime::{diagnostic::redact, files::is_link_reparse},
    workflow::workspace::episode_identity,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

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
            .filter(|stem| episode_identity(stem).is_some())
            .ok_or_else(|| {
                anyhow!(
                    "Batch input needs an episode filename such as S01E01 or S01OVA01: {}",
                    path.display()
                )
            })?;
        ensure!(
            !episodes.contains_key(stem),
            "Duplicate batch input for episode {stem}"
        );
        episodes.insert(stem.to_owned(), path);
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

fn same_planned_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy().to_lowercase() == right.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        left == right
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
        diagnostics.as_ref().is_none_or(|path| {
            path != &output
                && (!cfg!(windows)
                    || !path
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&output.to_string_lossy()))
        }),
        "--diagnostics-dir must differ from --out-dir"
    );
    if args.dry_run {
        let planned: Vec<_> = pairs.iter().map(|(episode, video, subtitle, _)| {
            json!({"episode": episode, "video": video, "subtitle": subtitle})
        }).collect();
        write_json(&json!({"dry_run": true, "pairs": planned}))?;
        return Ok(0);
    }
    subsync_rs::check_cancelled()?;
    make_dir(&output)?;
    if let Some(path) = &diagnostics {
        make_dir(path)?;
    }
    let mut rows = Vec::with_capacity(pairs.len());
    let mut failed = false;
    let mut cancelled = false;
    for (episode, video, subtitle, wav) in pairs {
        cancelled |= subsync_rs::check_cancelled().is_err();
        if cancelled || (failed && !args.continue_on_error) {
            rows.push(json!({"episode": episode, "status": "skipped"}));
            continue;
        }
        let destination = output.join(subtitle.file_name().expect("episode filename"));
        let receipt = output.join(format!("{episode}.json"));
        let trace = diagnostics
            .as_ref()
            .map(|path| path.join(format!("{episode}.json")));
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
            Ok(_) => rows.push(json!({"episode": episode, "status": "synced", "subtitle": destination, "receipt": receipt})),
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
    publish_bytes(&output.join("sync-summary.json"), &bytes)?;
    write_json(&summary)?;
    Ok(if cancelled {
        130
    } else if failed {
        2
    } else {
        0
    })
}
