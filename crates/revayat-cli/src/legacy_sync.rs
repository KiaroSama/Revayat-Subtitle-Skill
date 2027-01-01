#![forbid(unsafe_code)]

use revayat_core::runtime::diagnostic::redact;
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
use subsync_rs::{
    SyncConfig, SyncDiagnostics, SyncError, audio::DEFAULT_FFMPEG_TIMEOUT, same_planned_path,
    sync_file_to_video_with_diagnostics, sync_file_to_wav_with_diagnostics, validate_audio_stream,
};

const USAGE: &str = "Usage: revayat-subtitle subsync (--video PATH | --wav PATH) --in PATH --out PATH\n       [--ffmpeg PATH] [--ffmpeg-timeout 300] [--max-offset-sec 60]\n       [--max-split-offset-ms 15000] [--split-penalty 7.0] [--snap-ms 350] [--lead-in-ms 50] [--end-adjust-ms 600] [--trail-out-ms 450]\n       [--no-fps-search] [--json-report PATH] [--audio-stream SELECTOR] [--diagnostics PATH]";

fn invalid(message: impl Into<String>) -> SyncError {
    SyncError::Config(message.into())
}

fn parse<T: std::str::FromStr>(value: OsString, option: &str) -> Result<T, SyncError> {
    value
        .to_str()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| invalid(format!("{option} requires a number")))
}

fn write_version(flag: &std::ffi::OsStr, mut output: impl Write) -> Result<bool, SyncError> {
    if flag != "--version" && flag != "-V" {
        return Ok(false);
    }
    writeln!(output, "subsync {}", env!("CARGO_PKG_VERSION"))
        .map_err(|e| SyncError::io("Write version", e))?;
    Ok(true)
}

fn run() -> Result<(), SyncError> {
    parse_args(env::args_os().skip(2))
}

fn parse_args(mut args: impl Iterator<Item = OsString>) -> Result<(), SyncError> {
    let mut diagnostics_path = None;
    let mut stream_explicit = false;
    let mut config = SyncConfig::default();
    let (mut video, mut wav, mut input, mut output, mut json_report) =
        (None, None, None, None, None);
    let mut ffmpeg = "ffmpeg".to_owned();
    let mut ffmpeg_timeout = DEFAULT_FFMPEG_TIMEOUT;
    while let Some(flag) = args.next() {
        let flag = flag
            .to_str()
            .ok_or_else(|| invalid("option names must be UTF-8"))?;
        let (flag, inline) = flag
            .split_once('=')
            .map_or((flag, None), |(key, val)| (key, Some(val)));
        if inline.is_none() {
            match flag {
                "--version" | "-V" => {
                    return write_version(flag.as_ref(), io::stdout().lock()).map(|_| ());
                }
                "--help" | "-h" => {
                    return writeln!(io::stdout().lock(), "{USAGE}")
                        .map_err(|e| SyncError::io("Write help", e));
                }
                "--no-fps-search" => {
                    config.fps_search = false;
                    continue;
                }
                _ => {}
            }
        }
        let mut value = || {
            inline
                .map(OsString::from)
                .or_else(|| {
                    args.next().filter(|arg| {
                        let next_option = arg.to_str().and_then(|arg| arg.split('=').next());
                        !matches!(
                            next_option,
                            Some(
                                "--video"
                                    | "--wav"
                                    | "--in"
                                    | "--out"
                                    | "--json-report"
                                    | "--ffmpeg"
                                    | "--ffmpeg-timeout"
                                    | "--audio-stream"
                                    | "--diagnostics"
                                    | "--max-offset-sec"
                                    | "--max-split-offset-ms"
                                    | "--split-penalty"
                                    | "--snap-ms"
                                    | "--lead-in-ms"
                                    | "--end-adjust-ms"
                                    | "--trail-out-ms"
                                    | "--no-fps-search"
                                    | "--help"
                                    | "-h"
                                    | "--version"
                                    | "-V"
                            )
                        )
                    })
                })
                .filter(|arg| !arg.is_empty())
                .ok_or_else(|| invalid(format!("{flag} requires a value")))
        };
        match flag {
            "--diagnostics" => diagnostics_path = Some(PathBuf::from(value()?)),
            "--audio-stream" => {
                config.audio_stream = validate_audio_stream(&value()?.to_string_lossy())?;
                stream_explicit = true;
            }
            "--video" => video = Some(PathBuf::from(value()?)),
            "--wav" => wav = Some(PathBuf::from(value()?)),
            "--in" => input = Some(PathBuf::from(value()?)),
            "--out" => output = Some(PathBuf::from(value()?)),
            "--json-report" => json_report = Some(PathBuf::from(value()?)),
            "--ffmpeg" => {
                ffmpeg = value()?
                    .into_string()
                    .map_err(|_| invalid("--ffmpeg path must be UTF-8"))?
            }
            "--ffmpeg-timeout" => {
                let seconds: f64 = parse(value()?, flag)?;
                ffmpeg_timeout = Duration::try_from_secs_f64(seconds)
                    .ok()
                    .filter(|time| !time.is_zero() && time.as_secs_f64() <= 86_400.0)
                    .ok_or_else(|| {
                        invalid("--ffmpeg-timeout must be greater than 0 and at most 86400 seconds")
                    })?;
            }
            "--max-offset-sec" => {
                let seconds: f64 = parse(value()?, flag)?;
                if !(0.0..=600.0).contains(&seconds) {
                    return Err(invalid("--max-offset-sec must be within 0..=600"));
                }
                config.max_offset_ms = (seconds * 1000.0).round() as i64;
            }
            "--max-split-offset-ms" => config.max_split_offset_ms = parse(value()?, flag)?,
            "--split-penalty" => config.split_penalty = parse(value()?, flag)?,
            "--snap-ms" => config.snap_ms = parse(value()?, flag)?,
            "--lead-in-ms" => config.lead_in_ms = parse(value()?, flag)?,
            "--end-adjust-ms" => config.end_adjust_ms = parse(value()?, flag)?,
            "--trail-out-ms" => config.trail_out_ms = parse(value()?, flag)?,
            _ => return Err(invalid(format!("unknown option: {flag}\n{USAGE}"))),
        }
    }
    if stream_explicit && wav.is_some() {
        return Err(invalid("--audio-stream requires video input"));
    }
    let input = input.ok_or_else(|| invalid("--in is required"))?;
    let output = output.ok_or_else(|| invalid("--out is required"))?;
    let output_target = check_new_output(&output, "--out")?;
    let report_target = json_report
        .as_deref()
        .map(|path| check_new_output(path, "--json-report"))
        .transpose()?;
    let diagnostics_target = diagnostics_path
        .as_deref()
        .map(|path| check_new_output(path, "--diagnostics"))
        .transpose()?;
    for (first, second) in [
        (Some(output_target.as_path()), report_target.as_deref()),
        (Some(output_target.as_path()), diagnostics_target.as_deref()),
        (report_target.as_deref(), diagnostics_target.as_deref()),
    ] {
        if first
            .zip(second)
            .is_some_and(|(a, b)| same_planned_path(a, b))
        {
            return Err(invalid(
                "--out, --json-report and --diagnostics must name different files",
            ));
        }
    }
    let scratch =
        tempfile::tempdir().map_err(|e| SyncError::io("Create sync scratch directory", e))?;
    let staged = scratch
        .path()
        .join(output_target.file_name().expect("checked filename"));
    let mut diagnostics = SyncDiagnostics::default();
    let trace = diagnostics_target.as_ref().map(|_| &mut diagnostics);
    let mut report = match (video, wav) {
        (Some(video), None) => sync_file_to_video_with_diagnostics(
            &video,
            &input,
            &staged,
            &ffmpeg,
            &config,
            None,
            ffmpeg_timeout,
            trace,
        )?,
        (None, Some(wav)) => {
            sync_file_to_wav_with_diagnostics(&wav, &input, &staged, &config, None, trace)?
        }
        _ => return Err(invalid("choose exactly one of --video or --wav")),
    };
    report.subtitle_out = Some(output.to_string_lossy().into_owned());
    let bytes = fs::read(staged).map_err(|e| SyncError::io("Read complete subtitle", e))?;
    let trace = diagnostics_target
        .as_ref()
        .map(|_| serde_json::to_value(&diagnostics))
        .transpose()
        .map_err(SyncError::Json)?;
    revayat_cli::sync_bridge::publish_sync_outputs(
        &output_target,
        &bytes,
        report_target.as_deref().map(|path| (path, &report)),
        diagnostics_target.as_deref().zip(trace.as_ref()),
        || Ok(()),
        subsync_rs::check_cancelled,
    )
    .map_err(|error| {
        error
            .downcast::<SyncError>()
            .unwrap_or_else(|error| SyncError::io("Publish sync output", io::Error::other(error)))
    })?;
    let mut json = serde_json::to_vec_pretty(&report).map_err(SyncError::Json)?;
    json.push(b'\n');
    io::stdout()
        .lock()
        .write_all(&json)
        .map_err(|e| SyncError::io("Write JSON report", e))
}

fn check_new_output(path: &Path, flag: &str) -> Result<PathBuf, SyncError> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            return Err(invalid(format!(
                "{flag} must point to a new file; existing files are not replaced"
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(SyncError::io(format!("Check {flag} output"), error)),
    }
    let name = path
        .file_name()
        .ok_or_else(|| invalid(format!("{flag} must name a file")))?
        .to_os_string();
    let parent_dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = fs::canonicalize(parent_dir)
        .map_err(|error| SyncError::io("Open output directory", error))?;
    if !parent.is_dir() {
        return Err(invalid(format!(
            "{flag} parent must be an existing directory"
        )));
    }
    Ok(parent.join(name))
}

fn safe_error(message: &str) -> String {
    redact(message)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(1024)
        .collect()
}

pub(super) fn execute() -> ExitCode {
    let result = run();
    match result {
        Ok(()) if subsync_rs::check_cancelled().is_err() => ExitCode::from(130),
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(
                io::stderr().lock(),
                "subsync: {}",
                safe_error(&error.to_string())
            );
            if subsync_rs::check_cancelled().is_err() {
                ExitCode::from(130)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_version_flags_write_the_release_version() -> Result<(), SyncError> {
        for flag in ["--version", "-V"] {
            let mut output = Vec::new();
            assert!(write_version(flag.as_ref(), &mut output)?);
            assert_eq!(
                output,
                concat!("subsync ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
            );
        }
        let mut output = Vec::new();
        assert!(!write_version("-v".as_ref(), &mut output)?);
        assert!(output.is_empty());
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn p052_legacy_error_privacy_redacts_before_flattening_and_truncation() {
    let message = format!(
        "Authored failure https://fixture-user:fixture-pass@example.invalid password=fixture-field\nAuthorization: Bearer fixture-auth\n{}",
        "é".repeat(1024)
    );
    let safe = safe_error(&message);
    assert!(safe.starts_with("Authored failure https://[REDACTED]@example.invalid"));
    assert!(safe.contains("Authorization: [REDACTED]"));
    assert_eq!(safe.chars().count(), 1024);
    assert_eq!(safe.lines().count(), 1);
    for hidden in [
        "fixture-user",
        "fixture-pass",
        "fixture-field",
        "fixture-auth",
    ] {
        assert!(!safe.contains(hidden));
    }
}
