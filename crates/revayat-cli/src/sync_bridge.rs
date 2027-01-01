//! In-process subtitle synchronization and supervised executable fallback.

mod worker_report;
use worker_report::{parse_report, validate_diagnostics, validate_worker_output};

use clap::Args;
use revayat_core::{
    process_control::{RunOptions, duration, run_owned},
    publication::{rename_noreplace, sync_directory_path},
    runtime::{digest_bytes, files::open_artifact},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use subsync_rs::{SubtitleDocument, SubtitleFormat, SyncConfig, SyncDiagnostics, SyncError, audio};

pub const SYNC_TIMEOUT: f64 = 300.0;
const AUDIO_LIMIT: u64 = audio::MAX_WAV_BYTES;
const SUBTITLE_LIMIT: u64 = subsync_rs::MAX_SUBTITLE_BYTES;
const REPORT_LIMIT: usize = 8 * 1024 * 1024;
// Serialized UTF-8 bytes including the trailing newline, in every CLI mode.
const DIAGNOSTICS_LIMIT: usize = 64 * 1024 * 1024;
const WORKER_FLAG: &str = "--revayat-sync-worker";

#[derive(Args, Debug)]
#[command(group(clap::ArgGroup::new("media").args(["video", "wav"]).required(true)))]
pub struct SyncArgs {
    #[arg(long)]
    pub video: Option<PathBuf>,
    #[arg(long)]
    pub wav: Option<PathBuf>,
    #[arg(long = "in")]
    pub input: PathBuf,
    #[arg(long = "out")]
    pub output: PathBuf,
    #[arg(long, default_value = "ffmpeg")]
    pub ffmpeg: PathBuf,
    #[arg(long, default_value_t = 60.0, allow_negative_numbers = true)]
    pub max_offset_sec: f64,
    #[arg(long, default_value_t = 15000, allow_negative_numbers = true)]
    pub max_split_offset_ms: i64,
    #[arg(long, default_value_t = 7.0, allow_negative_numbers = true)]
    pub split_penalty: f64,
    #[arg(long, default_value_t = 350)]
    pub snap_ms: u64,
    #[arg(long, default_value_t = 50)]
    pub lead_in_ms: u64,
    #[arg(long, default_value_t = 600)]
    pub end_adjust_ms: u64,
    #[arg(long, default_value_t = 450)]
    pub trail_out_ms: u64,
    #[arg(long)]
    pub no_fps_search: bool,
    #[arg(long)]
    pub json_report: Option<PathBuf>,
    #[arg(
        long,
        default_value = "a:0",
        value_name = "SPEC",
        conflicts_with = "wav"
    )]
    pub audio_stream: String,
    #[arg(long, value_name = "PATH")]
    pub diagnostics: Option<PathBuf>,
    #[arg(
        long,
        allow_negative_numbers = true,
        help = "Whole-operation deadline in seconds (default FFmpeg timeout: 300)"
    )]
    pub timeout: Option<f64>,
    #[arg(long, value_name = "PATH", conflicts_with = "sibling_subsync")]
    pub subsync: Option<PathBuf>,
    #[arg(long, help = "Run sync in an isolated process using this executable")]
    pub sibling_subsync: bool,
    #[arg(long = "revayat-sync-worker", hide = true, requires = "wav", conflicts_with_all = ["subsync", "sibling_subsync", "timeout", "json_report"])]
    worker: bool,
}

#[derive(Clone, Copy)]
pub enum Source<'a> {
    Video(&'a Path),
    Wav(&'a Path),
}

#[derive(Clone, Copy, Default)]
pub enum Backend<'a> {
    #[default]
    InProcess,
    Supervised,
    Executable(&'a Path),
    Sibling,
}

pub struct SyncOptions<'a> {
    pub ffmpeg: &'a Path,
    pub max_offset_sec: f64,
    pub max_split_offset_ms: i64,
    pub split_penalty: f64,
    pub snap_ms: u64,
    pub lead_in_ms: u64,
    pub end_adjust_ms: u64,
    pub trail_out_ms: u64,
    pub fps_search: bool,
    pub json_report: Option<&'a Path>,
    pub audio_stream: &'a str,
    pub diagnostics: Option<&'a Path>,
    pub timeout: f64,
    pub backend: Backend<'a>,
}

impl Default for SyncOptions<'_> {
    fn default() -> Self {
        Self {
            ffmpeg: Path::new("ffmpeg"),
            max_offset_sec: 60.0,
            max_split_offset_ms: 15000,
            split_penalty: 7.0,
            snap_ms: 350,
            lead_in_ms: 50,
            end_adjust_ms: 600,
            trail_out_ms: 450,
            fps_search: true,
            json_report: None,
            audio_stream: "a:0",
            diagnostics: None,
            timeout: SYNC_TIMEOUT,
            backend: Backend::InProcess,
        }
    }
}

pub fn run_sync(args: SyncArgs) -> anyhow::Result<()> {
    let source = match (args.video.as_deref(), args.wav.as_deref()) {
        (Some(video), None) => Source::Video(video),
        (None, Some(wav)) => Source::Wav(wav),
        _ => anyhow::bail!("Choose exactly one of --video and --wav"),
    };
    let backend = match (args.subsync.as_deref(), args.sibling_subsync, args.timeout) {
        (Some(binary), false, _) => Backend::Executable(binary),
        (None, true, _) | (None, false, Some(_)) => Backend::Supervised,
        (None, false, None) => Backend::InProcess,
        _ => anyhow::bail!("Choose at most one executable override"),
    };
    let data = sync_subtitle_to_video(
        source,
        &args.input,
        &args.output,
        &SyncOptions {
            ffmpeg: &args.ffmpeg,
            max_offset_sec: args.max_offset_sec,
            max_split_offset_ms: args.max_split_offset_ms,
            split_penalty: args.split_penalty,
            snap_ms: args.snap_ms,
            lead_in_ms: args.lead_in_ms,
            end_adjust_ms: args.end_adjust_ms,
            trail_out_ms: args.trail_out_ms,
            fps_search: !args.no_fps_search,
            json_report: args.json_report.as_deref(),
            audio_stream: &args.audio_stream,
            diagnostics: args.diagnostics.as_deref(),
            timeout: args.timeout.unwrap_or(SYNC_TIMEOUT),
            backend: if args.worker {
                Backend::InProcess
            } else {
                backend
            },
        },
    )?;
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &data)?;
    writeln!(stdout)?;
    Ok(())
}

pub fn locate_subsync(directory: &Path) -> io::Result<PathBuf> {
    executable(&directory.join(format!("subsync{}", std::env::consts::EXE_SUFFIX)))
}

fn executable(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if !fs::metadata(&path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "subsync executable must be a regular file",
        ));
    }
    #[cfg(windows)]
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "subsync must be an executable file",
        ));
    }
    Ok(path)
}

pub(crate) fn path_text(path: &Path) -> anyhow::Result<&str> {
    path.to_str()
        .ok_or_else(|| anyhow::anyhow!("Synchronization requires UTF-8 paths"))
}

fn new_destination(path: &Path) -> anyhow::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
        Ok(_) => anyhow::bail!("Sync output must not already exist: {}", path.display()),
    }
    let leaf = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Missing sync output filename"))?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing sync output directory"))?;
    Ok(fs::canonicalize(parent)?.join(leaf))
}

fn bounded_file(path: &Path, limit: u64) -> anyhow::Result<fs::File> {
    Ok(subsync_rs::open_bounded_regular_file(path, limit)?)
}

pub fn sync_subtitle_to_video(
    source: Source<'_>,
    input: &Path,
    output: &Path,
    options: &SyncOptions<'_>,
) -> anyhow::Result<Value> {
    subsync_rs::check_cancelled()?;
    let began = Instant::now();
    let timeout = duration(
        options.timeout,
        "Sync timeout must be positive and at most 86400 seconds",
    )?;
    anyhow::ensure!(
        (0.0..=600.0).contains(&options.max_offset_sec),
        "--max-offset-sec must be within 0..=600"
    );
    let config = SyncConfig {
        max_offset_ms: (options.max_offset_sec * 1000.0).round() as i64,
        max_split_offset_ms: options.max_split_offset_ms,
        split_penalty: options.split_penalty,
        snap_ms: options.snap_ms,
        lead_in_ms: options.lead_in_ms,
        end_adjust_ms: options.end_adjust_ms,
        trail_out_ms: options.trail_out_ms,
        fps_search: options.fps_search,
        audio_stream: subsync_rs::validate_audio_stream(options.audio_stream)?,
    };
    config.validate()?;
    let input = std::path::absolute(input)?;
    let output = std::path::absolute(output)?;
    let checked_output = new_destination(&output)?;
    let report = checked_destination(options.json_report)?;
    let diagnostics = checked_destination(options.diagnostics)?;
    for (first, second) in [
        (Some(checked_output.as_path()), report.as_deref()),
        (Some(checked_output.as_path()), diagnostics.as_deref()),
        (report.as_deref(), diagnostics.as_deref()),
    ] {
        anyhow::ensure!(
            first
                .zip(second)
                .is_none_or(|(a, b)| !subsync_rs::same_planned_path(a, b)),
            "Sync subtitle, JSON report and diagnostics must use different output files"
        );
    }
    let input_text = path_text(&input)?;
    let output_text = path_text(&output)?;
    path_text(&checked_output)?;
    for destination in report.iter().chain(&diagnostics) {
        path_text(destination)?;
    }
    let text = String::from_utf8(read_subtitle(&input, false)?)?;
    let original = SubtitleDocument::parse(&text, Some(&input))?;
    let format = original.format;
    anyhow::ensure!(
        output
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(|ext| match ext.to_ascii_lowercase().as_str() {
                "srt" => Some(SubtitleFormat::Srt),
                "ass" | "ssa" => Some(SubtitleFormat::Ass),
                _ => None,
            })
            .is_none_or(|output| output == format),
        "Sync output extension does not match the input subtitle format"
    );
    let input_digest = digest_bytes(text.as_bytes());
    let (is_video, media) = match source {
        Source::Video(path) => (true, std::path::absolute(path)?),
        Source::Wav(path) => {
            let path = std::path::absolute(path)?;
            bounded_file(&path, AUDIO_LIMIT)?;
            anyhow::ensure!(
                config.audio_stream == "a:0",
                "--audio-stream requires video input"
            );
            (false, path)
        }
    };
    let media_text = path_text(&media)?;
    let ffmpeg = path_text(options.ffmpeg)?;
    let scratch = tempfile::tempdir()?;
    let extension = match format {
        SubtitleFormat::Ass => "ass",
        SubtitleFormat::Srt => "srt",
    };
    let snapshot = scratch.path().join(format!("input.{extension}"));
    fs::write(&snapshot, text.as_bytes())?;
    drop(text);
    let staged_output = scratch.path().join(format!("output.{extension}"));
    let read_trace = diagnostics.is_some();
    let (mut data, bytes, trace) = if matches!(options.backend, Backend::InProcess) {
        let mut trace = SyncDiagnostics::default();
        let trace_slot = read_trace.then_some(&mut trace);
        let data = if is_video {
            subsync_rs::sync_file_to_video_with_diagnostics(
                &media,
                &snapshot,
                &staged_output,
                ffmpeg,
                &config,
                None,
                timeout,
                trace_slot,
            )?
        } else {
            subsync_rs::sync_file_to_wav_with_diagnostics(
                &media,
                &snapshot,
                &staged_output,
                &config,
                None,
                trace_slot,
            )?
        };
        (
            serde_json::to_value(data)?,
            read_subtitle(&staged_output, true)?,
            read_trace
                .then(|| serde_json::to_value(trace))
                .transpose()?,
        )
    } else {
        run_worker(
            source_for(is_video, &media),
            &original,
            &snapshot,
            &staged_output,
            options,
            &config,
            began,
            timeout,
        )?
    };
    data["video_path"] = json!(is_video.then_some(media_text));
    data["wav_path"] = json!((!is_video).then_some(media_text));
    data["subtitle_in"] = json!(input_text);
    data["subtitle_out"] = json!(output_text);
    data["receipt_version"] = json!(1);
    data["subtitle_in_sha256"] = json!(input_digest);
    data["subtitle_out_sha256"] = json!(digest_bytes(&bytes));
    publish_sync_outputs(
        &checked_output,
        &bytes,
        report.as_deref().map(|path| (path, &data)),
        diagnostics.as_deref().zip(trace.as_ref()),
        || {
            if !matches!(options.backend, Backend::InProcess) {
                deadline_remaining(began, timeout, options.timeout)?;
            }
            Ok(())
        },
        subsync_rs::check_cancelled,
    )?;
    Ok(data)
}

#[doc(hidden)]
pub fn publish_sync_outputs(
    output: &Path,
    bytes: &[u8],
    receipt: Option<(&Path, &impl serde::Serialize)>,
    diagnostics: Option<(&Path, &Value)>,
    before_publish: impl FnOnce() -> anyhow::Result<()>,
    check_cancelled: impl Fn() -> Result<(), SyncError>,
) -> anyhow::Result<()> {
    let subtitle = stage_file(output, |file| Ok(file.write_all(bytes)?))?;
    let receipt = receipt
        .map(|(path, data)| Ok::<_, anyhow::Error>((stage_json(path, data)?, path)))
        .transpose()?;
    let diagnostics = diagnostics
        .map(|(path, data)| {
            Ok::<_, anyhow::Error>((
                stage_file(path, |file| {
                    write_diagnostics(file, data, DIAGNOSTICS_LIMIT)
                })?,
                path,
            ))
        })
        .transpose()?;
    before_publish()?;
    check_cancelled()?;
    publish_stage(subtitle, output)?;
    let mut receipt_published = false;
    for (role, artifact) in [("receipt", receipt), ("diagnostics", diagnostics)] {
        let Some((stage, destination)) = artifact else {
            continue;
        };
        let publish = || {
            check_cancelled().map_err(io::Error::other)?;
            publish_stage(stage, destination)
        };
        publish().map_err(|e| SyncError::ReportPublication {
            subtitle_path: output.to_owned(),
            source: Box::new(SyncError::io(
                format!(
                    "Publish sync {role} at {} (receipt published: {receipt_published})",
                    destination.display(),
                ),
                e,
            )),
        })?;
        receipt_published |= role == "receipt";
    }
    Ok(())
}

fn source_for(is_video: bool, path: &Path) -> Source<'_> {
    if is_video {
        Source::Video(path)
    } else {
        Source::Wav(path)
    }
}

fn checked_destination(path: Option<&Path>) -> anyhow::Result<Option<PathBuf>> {
    path.map(|path| new_destination(&std::path::absolute(path)?))
        .transpose()
}

fn read_subtitle(path: &Path, artifact: bool) -> anyhow::Result<Vec<u8>> {
    let file = if artifact {
        open_artifact(path)?
    } else {
        bounded_file(path, SUBTITLE_LIMIT)?
    };
    let mut bytes = Vec::new();
    file.take(SUBTITLE_LIMIT + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() as u64 <= SUBTITLE_LIMIT,
        "Sync subtitle exceeds its size limit"
    );
    Ok(bytes)
}

fn deadline_remaining(
    began: Instant,
    timeout: std::time::Duration,
    seconds: f64,
) -> anyhow::Result<std::time::Duration> {
    timeout
        .checked_sub(began.elapsed())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| {
            anyhow::anyhow!("Could not sync subtitles: timed out after {seconds} seconds")
        })
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    source: Source<'_>,
    original: &SubtitleDocument,
    snapshot: &Path,
    staged_output: &Path,
    options: &SyncOptions<'_>,
    config: &SyncConfig,
    began: Instant,
    timeout: std::time::Duration,
) -> anyhow::Result<(Value, Vec<u8>, Option<Value>)> {
    let remaining = || deadline_remaining(began, timeout, options.timeout);
    let scratch = staged_output
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing sync scratch directory"))?;
    let current = std::env::current_exe()?;
    let binary = match options.backend {
        Backend::Supervised => current.clone(),
        Backend::Executable(path) => executable(path)?,
        Backend::Sibling => locate_subsync(
            current
                .parent()
                .ok_or_else(|| anyhow::anyhow!("Missing executable parent"))?,
        )?,
        Backend::InProcess => unreachable!(),
    };
    let mut probe = None;
    let wav = match source {
        Source::Video(video) => {
            let pcm = audio::extract_with_trace(
                video,
                path_text(options.ffmpeg)?,
                remaining()?,
                &config.audio_stream,
                &mut probe,
            )?;
            let wav = scratch.join("audio.wav");
            audio::write_wav_pcm16(&wav, audio::VIDEO_SAMPLE_RATE, &pcm)?;
            wav
        }
        Source::Wav(wav) => wav.to_owned(),
    };
    let diagnostic = options.diagnostics.map(|_| scratch.join("diagnostic.json"));
    let mut command = vec![path_text(&binary)?.to_owned()];
    if matches!(options.backend, Backend::Supervised) {
        command.extend(["sync".into(), WORKER_FLAG.into()]);
    }
    command.extend([
        "--wav".into(),
        path_text(&wav)?.into(),
        "--in".into(),
        path_text(snapshot)?.into(),
        "--out".into(),
        path_text(staged_output)?.into(),
        "--max-offset-sec".into(),
        options.max_offset_sec.to_string(),
        "--max-split-offset-ms".into(),
        options.max_split_offset_ms.to_string(),
        "--split-penalty".into(),
        options.split_penalty.to_string(),
        "--snap-ms".into(),
        options.snap_ms.to_string(),
        "--lead-in-ms".into(),
        options.lead_in_ms.to_string(),
        "--end-adjust-ms".into(),
        options.end_adjust_ms.to_string(),
        "--trail-out-ms".into(),
        options.trail_out_ms.to_string(),
    ]);
    if let Some(path) = &diagnostic {
        command.extend(["--diagnostics".into(), path_text(path)?.into()]);
    }
    if !options.fps_search {
        command.push("--no-fps-search".into());
    }
    let result = run_owned(
        &command,
        &RunOptions {
            timeout: remaining()?,
            max_output: REPORT_LIMIT,
            ..RunOptions::default()
        },
    )
    .map_err(|e| anyhow::anyhow!("Could not sync subtitles: {e}"))?;
    let stdout = std::str::from_utf8(&result.stdout)?;
    let (data, worker_report) = parse_report(stdout)?;
    let bytes = read_subtitle(staged_output, true)?;
    let emitted = validate_worker_output(&bytes, original, &worker_report, config)?;
    let trace = diagnostic
        .map(|path| {
            let file = open_artifact(&path)?;
            let mut bytes = Vec::new();
            file.take(DIAGNOSTICS_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)?;
            anyhow::ensure!(
                bytes.len() <= DIAGNOSTICS_LIMIT,
                "Sync diagnostics exceed the byte limit"
            );
            let mut value: Value = serde_json::from_slice(&bytes)?;
            validate_diagnostics(&value, &original.cues, &emitted.cues, &worker_report)?;
            value["audio_probe"] = serde_json::to_value(probe)?;
            Ok::<_, anyhow::Error>(value)
        })
        .transpose()?;
    Ok((data, bytes, trace))
}

fn write_diagnostics(file: &mut impl Write, data: &Value, limit: usize) -> anyhow::Result<()> {
    struct BoundedWriter<'a, W> {
        writer: &'a mut W,
        remaining: usize,
    }
    impl<W: Write> Write for BoundedWriter<'_, W> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > self.remaining {
                return Err(io::Error::other("Sync diagnostics exceed the byte limit"));
            }
            let written = self.writer.write(bytes)?;
            self.remaining -= written;
            Ok(written)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.writer.flush()
        }
    }
    let mut writer = BoundedWriter {
        writer: file,
        remaining: limit,
    };
    serde_json::to_writer_pretty(&mut writer, data)?;
    writeln!(writer)?;
    Ok(())
}

fn stage_json(
    destination: &Path,
    data: &impl serde::Serialize,
) -> anyhow::Result<tempfile::NamedTempFile> {
    stage_file(destination, |file| {
        serde_json::to_writer_pretty(&mut *file, data)?;
        writeln!(file)?;
        Ok(())
    })
}

fn publish_stage(stage: tempfile::NamedTempFile, destination: &Path) -> io::Result<()> {
    let mut temporary = stage.into_temp_path();
    rename_noreplace(&temporary, destination)?;
    temporary.disable_cleanup(true);
    if let Some(parent) = destination.parent() {
        sync_directory_path(parent).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "Output committed at {}; directory synchronization failed: {error}",
                    destination.display()
                ),
            )
        })?;
    }
    Ok(())
}

fn stage_file(
    destination: &Path,
    write: impl FnOnce(&mut fs::File) -> anyhow::Result<()>,
) -> anyhow::Result<tempfile::NamedTempFile> {
    subsync_rs::check_cancelled()?;
    let parent = destination
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing sync output directory"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    write(file.as_file_mut())?;
    file.as_file().sync_all()?;
    Ok(file)
}

#[cfg(test)]
#[path = "sync_bridge_tests.rs"]
mod tests;
