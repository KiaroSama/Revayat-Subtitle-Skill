#![allow(dead_code)]

use revayat_core::{
    runtime::files,
    workflow::{
        import::{self, ImportOptions},
        workspace,
    },
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) type Check = Result<(), String>;
pub(super) const SRT: &str = "1\n00:00:01,001 --> 00:00:02,009\n<i>می روم.</i>\n\n2\n00:00:04,000 --> 00:00:05,000\nSubtitles by A\n";

pub(super) fn err<T: std::fmt::Debug>(result: Result<T, String>, expected: &str) {
    let error = result.expect_err(expected);
    assert!(
        error.contains(expected),
        "{error:?} must contain {expected:?}"
    );
}
pub(super) fn write(path: &Path, data: impl AsRef<[u8]>) -> Check {
    fs::write(path, data).map_err(|e| e.to_string())
}
pub(super) fn prepare(input: &Path, work: &Path) -> Result<Value, String> {
    import::prepare(
        &[input.to_owned()],
        work,
        &ImportOptions {
            series: "Episode",
            season: 1,
            encoding: "utf-8",
            glossary: None,
            language: "fa",
            output_format: "ass",
        },
    )
}
pub(super) fn reviewed(root: &Path) -> Result<PathBuf, String> {
    let input = root.join("input.srt");
    let work = root.join("review work");
    write(&input, SRT)?;
    prepare(&input, &work)?;
    let mut project = workspace::read_record(&work, "project.json")?;
    project["episodes"] = json!([{"id":"S01E01","base":"s0001","comparison":"Only release"}]);
    files::write_json(&work.join("project.json"), &project)?;
    let sheet = "worksheets/s0001.json";
    let mut rows = workspace::read_record(&work, sheet)?;
    for row in rows.as_array_mut().ok_or("worksheet array")? {
        row["reviewed"] = json!(true);
        row["action"] = json!("preserve");
    }
    files::write_json(&work.join(sheet), &rows)?;
    files::write_json(
        &work.join("glossary.json"),
        &json!({"series":"Episode","terms_reviewed":true,"terms":[],"research":[{"url":"https://example.invalid/episode","note":"Fixture series names"}]}),
    )?;
    Ok(work)
}
pub(super) fn built_dir(result: &Value) -> Result<PathBuf, String> {
    Ok(PathBuf::from(result["build"].as_str().ok_or("build path")?))
}
