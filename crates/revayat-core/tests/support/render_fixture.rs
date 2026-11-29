#![allow(dead_code)]

use revayat_core::{
    png_validation::decode_dimensions,
    process_control::{RunOptions, run_owned},
    render::renderer,
    runtime::files::write_json,
    subtitle_formats::document::{ASS_FIELDS, STYLE_FIELDS},
    workflow::{
        import::{ImportOptions, prepare},
        workspace::{build, digest, read_record},
    },
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) const EPISODE: &str = "S01E01";
// This authored style fits the fixture's 320×180 canvas, not the generated 1920×1080 canvas.
pub(super) const FIXTURE_STYLE: &str = "Default,B Koodak,52,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,1.5,0.8,2,20,20,24,1";
pub(super) fn ass(style: &str, headers: &str, events: &str) -> String {
    format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 320\nPlayResY: 180\n{headers}\n[V4+ Styles]\nFormat: {STYLE_FIELDS}\nStyle: {style}\n[Events]\nFormat: {ASS_FIELDS}\n{events}\n"
    )
}

pub(super) fn event(start: u32, end: u32, text: &str) -> String {
    format!("Dialogue: 0,0:00:{start:02}.00,0:00:{end:02}.00,Default,,0,0,0,,{text}")
}

pub(super) fn source(text: &str) -> String {
    ass(FIXTURE_STYLE, "", &event(1, 3, text))
}

pub(super) fn workspace(
    inputs: &[(&str, &str)],
    language: &str,
) -> Result<(tempfile::TempDir, PathBuf), String> {
    let root = tempfile::tempdir().map_err(io)?;
    let work = root.path().join("فضای کار subtitle tests");
    let mut paths = Vec::new();
    for (name, text) in inputs {
        let path = root.path().join(name);
        fs::write(&path, text).map_err(io)?;
        paths.push(path);
    }
    prepare(
        &paths,
        &work,
        &ImportOptions {
            series: "Render fixture",
            season: 1,
            encoding: "utf-8",
            glossary: None,
            language,
            output_format: if inputs[0].0.ends_with(".srt") {
                "srt"
            } else {
                "ass"
            },
        },
    )?;
    let mut project = read_record(&work, "project.json")?;
    project["episodes"] = json!([{"id":EPISODE,"base":"s0001","alternates":[],"comparison":"Authored render fixture"}]);
    write_json(&work.join("project.json"), &project)?;
    write_json(
        &work.join("glossary.json"),
        &json!({"series":"Render fixture","terms_reviewed":true,"terms":[],"research":[{"url":"https://example.org/fixture","note":"Authored fixture, no media or terminology claims"}]}),
    )?;
    for index in 1..=paths.len() {
        let sheet = format!("worksheets/s{index:04}.json");
        let mut rows = read_record(&work, &sheet)?;
        for row in rows.as_array_mut().ok_or("expected worksheet rows")? {
            row["action"] = json!("preserve");
            row["reviewed"] = json!(true);
        }
        write_json(&work.join(sheet), &rows)?;
    }
    Ok((root, work))
}

pub(super) fn io(error: std::io::Error) -> String {
    error.to_string()
}

pub(super) fn path(value: &Value) -> Result<&Path, String> {
    value
        .as_str()
        .map(Path::new)
        .ok_or_else(|| format!("Expected a path, got {value}"))
}

pub(super) fn edition(work: &Path) -> Result<PathBuf, String> {
    Ok(path(&build(work, None)?["build"])?.to_owned())
}

pub(super) fn one_edition() -> Result<(tempfile::TempDir, PathBuf, PathBuf), String> {
    let (root, work) = workspace(&[("S01E01.ass", &source("VISIBLE AVAVAV"))], "en")?;
    let output = edition(&work)?;
    Ok((root, work, output))
}

pub(super) fn episode(output: &Path) -> Result<Value, String> {
    Ok(read_record(output, "manifest.json")?["episodes"][0].clone())
}

pub(super) fn paint(output: &Path, all: bool) -> Result<Value, String> {
    renderer::render(output, EPISODE, None, None, None, all)
}

pub(super) fn inspect(output: &Path) -> Result<Value, String> {
    let mut review = read_record(output, "renders/S01E01.json")?;
    for frame in review["frames"].as_array_mut().ok_or("expected frames")? {
        frame["reviewed"] = json!(true);
        frame["note"] = json!("Mechanical pixel check; no human visual or language approval.");
    }
    write_json(&output.join("renders/S01E01.json"), &review)?;
    Ok(review)
}

pub(super) fn receipt(output: &Path, evidence: &Value) -> Result<Value, String> {
    let review = read_record(output, "renders/S01E01.json")?;
    assert_eq!(evidence["frames"], review["frames"]);
    let relative = path(&review["receipt_file"])?;
    let raw = fs::read(output.join(relative)).map_err(io)?;
    assert_eq!(review["receipt_sha256"], digest(&raw));
    serde_json::from_slice(&raw).map_err(|error| error.to_string())
}

pub(super) fn refuses<T>(result: Result<T, String>, reason: &str) -> String {
    let error = result.err().expect("expected refusal");
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    error
}

pub(super) fn ffmpeg(root: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    let executable = renderer::ffmpeg_path(None)?;
    let command = std::iter::once(executable.to_str().ok_or("expected UTF-8 FFmpeg path")?)
        .chain(["-hide_banner", "-nostdin", "-loglevel", "verbose"])
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    run_owned(
        &command,
        &RunOptions {
            cwd: Some(root),
            timeout: Duration::from_secs(20),
            idle_timeout: Some(Duration::from_secs(15)),
            max_output: 4 * 1024 * 1024,
            ..RunOptions::default()
        },
    )
    .map_err(|error| error.to_string())
}

pub(super) fn ink(pixels: &[u8], width: usize, height: usize) -> (usize, usize, usize, usize) {
    assert_eq!(pixels.len(), width * height * 3);
    assert!(
        pixels.iter().copied().collect::<BTreeSet<_>>().len() > 10,
        "the frame has no visible antialiased text"
    );
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (index, color) in pixels.as_chunks::<3>().0.iter().enumerate() {
        if color.iter().any(|&value| value > 48) {
            let (x, y) = (index % width, index / width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
    }
    assert!(
        0 < left && left < right && right + 1 < width,
        "ink clipped horizontally: {left}..={right}"
    );
    assert!(
        0 < top && top < bottom && bottom + 1 < height,
        "ink clipped vertically: {top}..={bottom}"
    );
    (left, top, right, bottom)
}

pub(super) fn frame_pixels(output: &Path, frame: &Value) -> Result<Vec<u8>, String> {
    let relative = path(&frame["file"])?;
    let raw = fs::read(output.join(relative)).map_err(io)?;
    let (w, h) = decode_dimensions(&raw)?;
    assert_eq!((w, h), (1280, 720));
    assert_eq!(
        (frame["width"].as_u64(), frame["height"].as_u64()),
        (Some(u64::from(w)), Some(u64::from(h)))
    );
    assert_eq!(frame["sha256"], digest(&raw));
    let decoded = ffmpeg(
        output,
        &[
            "-i",
            relative.to_str().ok_or("expected UTF-8 frame path")?,
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ],
    )?;
    ink(&decoded.stdout, w as usize, h as usize);
    Ok(decoded.stdout)
}
