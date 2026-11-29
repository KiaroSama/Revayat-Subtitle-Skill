#![allow(dead_code)]

use anyhow::{Result, anyhow};
use revayat_core::runtime::files;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub(super) const SOURCE: &str = "1\n00:00:01,000 --> 00:00:02,000\nFirst source line\n\n2\n00:00:04,000 --> 00:00:05,000\nSecond source line\n";

pub(super) fn command(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
    command
        .current_dir(root)
        .env("REVAYAT_LOG_DIR", root.join("logs"))
        .env_remove("REVAYAT_LOG_LEVEL")
        .stdin(Stdio::null());
    command
}

pub(super) fn assert_status(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn report(output: Output, status: i32) -> Result<Value> {
    assert_status(&output, status);
    Ok(serde_json::from_slice(&output.stdout)?)
}

pub(super) fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub(super) fn write(path: &Path, data: &Value) -> Result<()> {
    files::write_json(path, data).map_err(|e| anyhow!(e))
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SnapshotEntry {
    Directory,
    File(Vec<u8>),
    Link(PathBuf),
}

pub(super) fn snapshot(root: &Path) -> Result<BTreeMap<PathBuf, SnapshotEntry>> {
    let mut result = BTreeMap::new();
    for entry in walkdir::WalkDir::new(root) {
        let entry = entry?;
        let value = if entry.file_type().is_symlink() {
            SnapshotEntry::Link(fs::read_link(entry.path())?)
        } else if entry.file_type().is_dir() {
            SnapshotEntry::Directory
        } else {
            SnapshotEntry::File(fs::read(entry.path())?)
        };
        result.insert(entry.path().strip_prefix(root)?.into(), value);
    }
    Ok(result)
}

pub(super) struct Work(tempfile::TempDir);

impl Work {
    pub(super) fn prepare() -> Result<Self> {
        let w = Self(tempfile::tempdir()?);
        fs::write(w.root().join("S01E01.srt"), SOURCE)?;
        let output = w.run(&[
            "prepare",
            "S01E01.srt",
            "--work",
            "work",
            "--series",
            "Test Series",
            "--season",
            "1",
        ])?;
        assert_status(&output, 0);
        Ok(w)
    }

    pub(super) fn root(&self) -> &Path {
        self.0.path()
    }
    pub(super) fn work(&self) -> PathBuf {
        self.root().join("work")
    }
    pub(super) fn run(&self, argv: &[&str]) -> Result<Output> {
        Ok(command(self.root()).args(argv).output()?)
    }

    pub(super) fn complete(&self) -> Result<()> {
        let project = self.work().join("project.json");
        let mut data = read(&project)?;
        data["episodes"] = json!([{"id":"S01E01","base":"s0001","alternates":[],"comparison":"Only available source."}]);
        write(&project, &data)?;
        write(
            &self.work().join("glossary.json"),
            &json!({"series":"Test Series","terms_reviewed":true,
            "research":[{"url":"https://example.org/fixture","note":"Synthetic test reference"}],"terms":[]}),
        )?;
        let worksheet = self.work().join("worksheets/s0001.json");
        let mut sheet = read(&worksheet)?;
        for (row, translation) in sheet
            .as_array_mut()
            .expect("worksheet rows")
            .iter_mut()
            .zip(["خط اول", "خط دوم"])
        {
            row["reviewed"] = json!(true);
            row["text"] = json!(translation);
        }
        write(&worksheet, &sheet)
    }
}
