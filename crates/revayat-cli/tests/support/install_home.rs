#![allow(dead_code)]

use anyhow::Result;
use revayat_cli::install::{files, transaction};
use std::{fs, io, path::PathBuf};

pub(super) struct Home {
    _scratch: tempfile::TempDir,
    pub(super) home: PathBuf,
    pub(super) source: PathBuf,
    pub(super) holding: PathBuf,
}

impl Home {
    pub(super) fn new() -> Result<Self> {
        let scratch = tempfile::tempdir()?;
        let root = files::safe_path(scratch.path(), true)?;
        let home = root.join("account home");
        let source = root.join("checkout with spaces");
        let holding = root.join("recovery");
        fs::create_dir(&home)?;
        for name in ["revayat-subtitle", "revayat-subtitle-sync"] {
            let skill = source.join("skills").join(name);
            fs::create_dir_all(&skill)?;
            fs::write(skill.join("SKILL.md"), name)?;
        }
        Ok(Self {
            _scratch: scratch,
            home,
            source,
            holding,
        })
    }

    pub(super) fn plan(&self, targets: &[PathBuf], force: bool) -> io::Result<transaction::Plan> {
        transaction::plan_install(
            &self.source,
            targets,
            false,
            force,
            Some(&self.holding),
            false,
        )
    }
}
