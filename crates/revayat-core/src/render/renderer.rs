use super::ProcessingMode;
use super::delivery::{
    FRAME_FIELDS, MAX_FONT_BYTES, MAX_RENDERER_BYTES, RECEIPT_FIELDS, SAMPLE_FIELDS, fields,
    load_build, subtitle_snapshot,
};
use super::sampling::{SAMPLER_VERSION, changed_indices, requested_fonts, samples};
use crate::markup::font::check_persian_glyphs;
use crate::process_control::{RunError, RunOptions, run_owned};
use crate::publication::{publish_bytes, rename_noreplace};
use crate::runtime::files::{
    file_fingerprint, fingerprint_with_handle, local_path, open_artifact, output_directory,
    read_limited, unchanged, write_json, write_json_with_commit,
};
use crate::subtitle_formats::document::Document;
use crate::workflow::contract::{io_error, item, items, linked, string, value_error};
use crate::workflow::workspace::{digest, display_path, stage, utf8_path};
use same_file::Handle;
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};

const MAX_VIDEO_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MISSING: &str = "FFmpeg not found; install a libass-enabled build or set REVAYAT_FFMPEG";

pub use crate::runtime::assets::bundled_fonts_dir;

fn extension(path: &Path) -> Option<String> {
    path.extension()?.to_str().map(str::to_ascii_lowercase)
}

fn search_path() -> Option<PathBuf> {
    let search = env::var_os("PATH")?;
    #[cfg(windows)]
    let extensions = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    #[cfg(windows)]
    let names: Vec<_> = extensions
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|ext| format!("ffmpeg{ext}"))
        .collect();
    #[cfg(not(windows))]
    let names = ["ffmpeg"];
    for dir in env::split_paths(&search) {
        for name in &names {
            let path = dir.join(name);
            if let Ok(info) = path.metadata()
                && info.is_file()
            {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if info.permissions().mode() & 0o111 == 0 {
                        continue;
                    }
                }
                return Some(path);
            }
        }
    }
    None
}

pub fn ffmpeg_path(explicit: Option<&str>) -> Result<PathBuf, String> {
    let executable = explicit
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("REVAYAT_FFMPEG")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        })
        .or_else(search_path)
        .filter(|path| path.is_file())
        .ok_or_else(|| value_error(MISSING))?;
    absolute(&executable)
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    let path = path.canonicalize().map_err(io_error)?;
    #[cfg(windows)]
    if let Some(text) = path.to_str() {
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{unc}")));
        }
        if let Some(local) = text.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(local));
        }
    }
    Ok(path)
}

pub(super) fn run(
    args: &[String],
    cwd: Option<&Path>,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    run_process(args, cwd, timeout)
        .map(|output| output.stdout)
        .map_err(format_run_error)
}

pub(super) fn run_process(
    args: &[String],
    cwd: Option<&Path>,
    timeout: Duration,
) -> Result<Output, RunError> {
    run_owned(
        args,
        &RunOptions {
            cwd,
            timeout,
            ..RunOptions::default()
        },
    )
}

pub(super) fn format_run_error(error: RunError) -> String {
    match error {
        RunError::Timeout { .. } => format!("subprocess.TimeoutExpired: {}", error),
        RunError::Spawn(error) | RunError::Io(error) => io_error(error),
        _ => value_error(error),
    }
}

pub fn doctor(override_path: Option<&str>) -> Result<Value, String> {
    let bundled = bundled_fonts_dir().map(|dir| dir.join("BKOODB.TTF"));
    let attempt: Result<Value, String> = (|| {
        let executable = ffmpeg_path(override_path)?;
        let name = utf8_path(&executable)?;
        let bytes = run(
            &[name.into(), "-hide_banner".into(), "-filters".into()],
            None,
            Duration::from_secs(15),
        )?;
        let filters =
            std::str::from_utf8(&bytes).map_err(|e| format!("UnicodeDecodeError: {e}"))?;
        let (libass, color) = filter_capabilities(filters);
        Ok(
            json!({"ready": libass && color, "ffmpeg": name, "libass": libass, "font_check": "A successful render plus visual inspection is required to verify Persian glyphs"}),
        )
    })();
    let mut report = match attempt {
        Ok(report) => report,
        Err(error) if error.starts_with("subprocess.TimeoutExpired: ") => return Err(error),
        Err(error) => {
            json!({"ready": false, "error": error.split_once(": ").map_or(error.as_str(), |(_, msg)| msg)})
        }
    };
    let available = add_bundled_font_status(&mut report, bundled.as_deref());
    report["bundled_font_available"] = json!(available);
    Ok(report)
}

fn filter_capabilities(filters: &str) -> (bool, bool) {
    let (mut ass, mut subtitles, mut color) = (false, false, false);
    for line in filters.lines() {
        let mut columns = line.split_ascii_whitespace();
        let Some(flags) = columns.next() else {
            continue;
        };
        if !matches!(
            flags.as_bytes(),
            [b'T' | b'.', b'S' | b'.'] | [b'T' | b'.', b'S' | b'.', b'C' | b'.']
        ) {
            continue;
        }
        match columns.next() {
            Some("ass") => ass = true,
            Some("subtitles") => subtitles = true,
            Some("color") => color = true,
            _ => (),
        }
    }
    (ass && subtitles, color)
}

fn add_bundled_font_status(report: &mut Value, path: Option<&Path>) -> bool {
    if let Some(path) = path {
        report["bundled_font_ok"] = json!(read_limited(path, MAX_FONT_BYTES).is_ok_and(|data| {
            check_persian_glyphs(&data, 0).is_ok_and(|report| report.missing_codepoints.is_empty())
        }));
    }
    path.is_some()
}

pub struct RenderEvidence<'a> {
    pub manifest: &'a Value,
    pub episode: &'a Value,
    pub document: &'a Document,
    pub frames: &'a [Value],
    pub all_cues: bool,
    pub recipe: &'a Value,
}

pub fn write_evidence(build: &Path, evidence: &RenderEvidence<'_>) -> Result<Value, String> {
    record_evidence(build, evidence, None)
}

fn record_evidence(
    build: &Path,
    evidence: &RenderEvidence<'_>,
    staged_frames: Option<&Path>,
) -> Result<Value, String> {
    let RenderEvidence {
        manifest,
        episode,
        document,
        frames,
        all_cues,
        recipe,
    } = *evidence;
    let path = local_path(
        build,
        &format!("renders/{}.json", string(item(episode, "id")?)),
    )?;
    if frames.is_empty() {
        return Err(value_error("A render must produce at least one frame"));
    }
    let immutable = frames
        .iter()
        .map(|frame| fields(frame, FRAME_FIELDS))
        .collect::<Result<Vec<_>, _>>()?;
    let samples = samples(document, all_cues, &changed_indices(episode)?)?;
    if frames
        .iter()
        .map(|frame| fields(frame, SAMPLE_FIELDS))
        .collect::<Result<Vec<_>, _>>()?
        != samples
    {
        return Err(value_error(
            "Rendered frames do not match their required cue samples",
        ));
    }
    let background = if recipe["video"].is_null() {
        "neutral"
    } else {
        "video"
    };
    let receipt = json!({"version":2,"identity":item(manifest, "identity")?,"episode":episode["id"],"subtitle_sha256":item(episode, "sha256")?,"all_cues":all_cues,"background":background,"recipe":recipe,"samples":samples,"frames":immutable});
    let first = string(&immutable[0]["file"]);
    let rel = Path::new(first)
        .parent()
        .ok_or_else(|| value_error("Frame has no render directory"))?
        .join("receipt.json");
    let relative = utf8_path(&rel)?.replace(std::path::MAIN_SEPARATOR, "/");
    let final_receipt = local_path(build, &relative)?;
    let receipt_path = staged_frames.map_or_else(
        || final_receipt.clone(),
        |directory| directory.join("receipt.json"),
    );
    if staged_frames.is_none() {
        crate::process_control::check_cancellation()?;
    }
    write_json(&receipt_path, &receipt)?;
    let raw = read_limited(&receipt_path, 16 * 1024 * 1024)?;
    let mut evidence = fields(&receipt, RECEIPT_FIELDS)?;
    evidence["receipt_file"] = json!(relative);
    evidence["receipt_sha256"] = json!(digest(&raw));
    evidence["frames"] = json!(
        immutable
            .into_iter()
            .map(|mut row| {
                row["reviewed"] = json!(false);
                row["note"] = json!("");
                row
            })
            .collect::<Vec<_>>()
    );
    let review = display_path(&path)?;
    if let Some(staged) = staged_frames {
        let published = final_receipt
            .parent()
            .ok_or_else(|| value_error("Render receipt has no directory"))?;
        let original = same_file::Handle::from_path(staged).map_err(io_error)?;
        let parent = published
            .parent()
            .ok_or_else(|| value_error("Render directory has no parent"))?;
        fs::create_dir_all(parent).map_err(io_error)?;
        crate::process_control::check_cancellation()?;
        rename_noreplace(staged, published).map_err(io_error)?;
        let mut committed = false;
        let result = write_json_with_commit(&path, &evidence, || committed = true);
        // A post-rename sync failure must leave the new review and its frames together.
        if !committed
            && same_file::Handle::from_path(published).is_ok_and(|current| current == original)
            && fs::remove_dir_all(published).is_err()
        {
            crate::runtime::logging::stderr_line("WARNING: Render cleanup failed.");
        }
        result?;
    } else {
        write_json(&path, &evidence)?;
    }
    Ok(
        json!({"review":review,"frames":evidence["frames"],"next":"Inspect every image; set reviewed=true and write an observation for each frame"}),
    )
}

fn stage_fonts(fonts: &Path, stage: &Path) -> Result<Vec<Value>, String> {
    if !fonts.is_dir() {
        return Err(value_error(
            "fonts-dir must be a directory containing TTF/OTF files",
        ));
    }
    let target = stage.join("fonts");
    fs::create_dir(&target).map_err(io_error)?;
    let mut files = Vec::new();
    for (i, entry) in fs::read_dir(fonts).map_err(io_error)?.enumerate() {
        if i >= 10_000 {
            return Err(value_error("Font directory exceeds the entry budget"));
        }
        files.push(entry.map_err(io_error)?.path());
    }
    #[cfg(windows)]
    files.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
    #[cfg(not(windows))]
    files.sort();
    let mut bytes = 0;
    let mut found = Vec::new();
    for path in files {
        if !extension(&path).is_some_and(|s| matches!(s.as_str(), "ttf" | "otf" | "ttc"))
            || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !linked(&m))
        {
            continue;
        }
        let file = open_artifact(&path).map_err(io_error)?;
        let before = file.metadata().map_err(io_error)?;
        if before.len() > MAX_FONT_BYTES {
            return Err(value_error("Font exceeds the supported file-size limit"));
        }
        bytes += before.len();
        if bytes > 64 * 1024 * 1024 || found.len() >= 128 {
            return Err(value_error(
                "Selected fonts exceed the 64 MiB/128-file budget",
            ));
        }
        let owned = Handle::from_file(file).map_err(io_error)?;
        let mut raw = Vec::new();
        owned
            .as_file()
            .take(MAX_FONT_BYTES + 1)
            .read_to_end(&mut raw)
            .map_err(io_error)?;
        if raw.len() as u64 != before.len()
            || !unchanged(&before, &owned.as_file().metadata().map_err(io_error)?)
        {
            return Err(value_error("Font changed during render staging"));
        }
        let name = path
            .file_name()
            .ok_or_else(|| value_error("Font has no filename"))?;
        let glyphs = check_persian_glyphs(&raw, 0).map_err(|error| {
            value_error(format!("Invalid font {}: {error}", name.to_string_lossy()))
        })?;
        let info = json!({"name":name.to_string_lossy(),"bytes":raw.len(),"sha256":digest(&raw),"persian_glyphs_missing":glyphs.missing_codepoints.len()});
        publish_bytes(&target.join(name), &raw).map_err(io_error)?;
        if !identity_matches(&path, &owned, &before)? {
            return Err(value_error("Font changed during render staging"));
        }
        found.push(info);
    }
    if found.is_empty() {
        return Err(value_error("fonts-dir contains no supported font files"));
    }
    Ok(found)
}

fn identity_matches(path: &Path, initial: &Handle, before: &fs::Metadata) -> Result<bool, String> {
    let file = open_artifact(path).map_err(io_error)?;
    let now = file.metadata().map_err(io_error)?;
    Ok(unchanged(&now, before) && Handle::from_file(file).map_err(io_error)? == *initial)
}

fn verify_render_input(
    path: &Path,
    initial: &(Value, Handle, fs::Metadata),
    maximum: u64,
) -> Result<bool, String> {
    const REHASH_LIMIT: u64 = 16 * 1024 * 1024;
    let (expected, handle, metadata) = initial;
    if !identity_matches(path, handle, metadata)? {
        return Ok(false);
    }
    Ok(metadata.len() > REHASH_LIMIT || file_fingerprint(path, maximum)? == *expected)
}

pub fn render(
    build: &Path,
    episode_id: &str,
    executable: Option<&str>,
    video: Option<&Path>,
    fonts: Option<&Path>,
    all_cues: bool,
) -> Result<Value, String> {
    render_with_processing(
        build,
        episode_id,
        executable,
        video,
        fonts,
        all_cues,
        ProcessingMode::Cpu,
    )
}

pub fn render_with_processing(
    build: &Path,
    episode_id: &str,
    executable: Option<&str>,
    video: Option<&Path>,
    fonts: Option<&Path>,
    all_cues: bool,
    processing: ProcessingMode,
) -> Result<Value, String> {
    let ffmpeg = ffmpeg_path(executable)?;
    let executable = utf8_path(&ffmpeg)?;
    let (manifest, docs) = load_build(build)?;
    let doc = docs
        .get(episode_id)
        .ok_or_else(|| value_error("Episode ID is not in this build"))?;
    local_path(build, &format!("renders/{episode_id}.json"))?;
    let episode = items(&manifest["episodes"])
        .iter()
        .find(|ep| ep["id"] == episode_id)
        .ok_or_else(|| value_error("Episode ID is not in this build"))?;
    let required = samples(doc, all_cues, &changed_indices(episode)?)?;
    let deadline = Instant::now() + Duration::from_secs(900);
    let fingerprint = fingerprint_with_handle(&ffmpeg, MAX_RENDERER_BYTES)?;
    let video_path = video.map(absolute).transpose()?;
    let video = video_path.as_deref();
    let video_fingerprint = video
        .map(|path| fingerprint_with_handle(path, MAX_VIDEO_BYTES))
        .transpose()?;
    let video_arg = video.map(utf8_path).transpose()?;
    let default_fonts = fonts.is_none().then(bundled_fonts_dir).flatten();
    let fonts = fonts.or(default_fonts.as_deref());
    let mut recipe = json!({"sampler":SAMPLER_VERSION,"profile":"rgb24-v1","renderer":null,"fonts":[],"requested_fonts":requested_fonts(doc)?,"font_resolution":"system fallback requires visual inspection; selected system font files are not attested","video":video_fingerprint.as_ref().map(|info| &info.0)});
    let staging = stage(build, ".render-")?;
    let stage = staging.path();
    let staged_frames = output_directory(stage, &format!("{episode_id}-"))?;
    let input = format!("input.{}", doc.kind);
    publish_bytes(&stage.join(&input), &subtitle_snapshot(build, episode)?).map_err(io_error)?;
    let mut filter = if doc.kind == "ass" {
        format!("ass={input}:shaping=complex")
    } else {
        format!("subtitles={input}")
    };
    if let Some(fonts) = fonts {
        recipe["fonts"] = json!(stage_fonts(fonts, stage)?);
        filter.push_str(":fontsdir=fonts");
    }
    let bytes = run(
        &[executable.into(), "-hide_banner".into(), "-version".into()],
        None,
        Duration::from_secs(15),
    )?;
    let version = std::str::from_utf8(&bytes)
        .map_err(value_error)?
        .lines()
        .next()
        .ok_or_else(|| value_error("FFmpeg -version produced empty output"))?
        .chars()
        .take(500)
        .collect::<String>();
    let mut renderer = fingerprint.0.clone();
    renderer["version"] = json!(version);
    recipe["renderer"] = renderer;
    let (frames, decoding) = super::frames::FrameJob {
        stage,
        staged_frames: &staged_frames,
        executable,
        video: video_arg,
        filter: &filter,
        deadline,
    }
    .render(&required, processing)?;
    recipe["video_decoding"] = decoding.clone();
    if let (Some(path), Some(initial)) = (video, video_fingerprint.as_ref())
        && !verify_render_input(path, initial, MAX_VIDEO_BYTES)?
    {
        return Err(value_error("Video changed during rendering"));
    }
    if !verify_render_input(&ffmpeg, &fingerprint, MAX_RENDERER_BYTES)? {
        return Err(value_error("Renderer changed during rendering"));
    }
    if Instant::now() > deadline {
        return Err(value_error("Render exceeded its 900-second episode budget"));
    }
    load_build(build)?;
    let mut report = record_evidence(
        build,
        &RenderEvidence {
            manifest: &manifest,
            episode,
            document: doc,
            frames: &frames,
            all_cues,
            recipe: &recipe,
        },
        Some(&staged_frames),
    )?;
    report["video_decoding"] = decoding;
    Ok(report)
}

#[cfg(test)]
mod doctor_tests {
    use super::*;

    #[test]
    fn p074_doctor_filter_columns() {
        let base = "Filters:\n T.. = Timeline support\n ...   ass V->V Render using ass\n\t... subtitles V->V\n ... unrelated N->V mentions color \n";
        assert_eq!(filter_capabilities(base), (true, false));
        assert_eq!(
            filter_capabilities(&format!("{base} ... color |->V Generate image\n")),
            (true, true)
        );
        assert_eq!(
            filter_capabilities(" .. subtitles V->V\n .. color |->V\n"),
            (false, true)
        );
    }

    #[test]
    fn p130_standalone_font_discovery() -> Result<(), String> {
        let directory = tempfile::tempdir().map_err(io_error)?;
        let absent = directory.path().join("missing.ttf");
        let mut report = json!({"ready": true});
        assert!(!add_bundled_font_status(&mut report, None));
        assert!(report.get("bundled_font_ok").is_none());
        assert!(add_bundled_font_status(&mut report, Some(&absent)));
        assert_eq!(report["bundled_font_ok"], false);
        let font = bundled_fonts_dir()
            .ok_or("Missing font fixture")?
            .join("BKOODB.TTF");
        assert!(add_bundled_font_status(&mut report, Some(&font)));
        assert_eq!(report["bundled_font_ok"], true);
        assert_eq!(report["ready"], true);
        Ok(())
    }
}
