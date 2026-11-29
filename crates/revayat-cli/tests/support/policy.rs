#![allow(dead_code)]

use anyhow::Result;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root")
        .into()
}
pub(super) fn text(path: &str) -> Result<String> {
    Ok(fs::read_to_string(root().join(path))?)
}
