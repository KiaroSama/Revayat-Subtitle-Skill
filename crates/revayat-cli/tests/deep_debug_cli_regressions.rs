#![forbid(unsafe_code)]

use anyhow::Result;
use serde_json::Value;
use std::{
    fs,
    process::{Command, Output, Stdio},
};

fn command(scratch: &tempfile::TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
    command
        .current_dir(scratch.path())
        .env("REVAYAT_LOG_DIR", scratch.path())
        .env_remove("REVAYAT_LOG_LEVEL")
        .stdin(Stdio::null());
    command
}

fn assert_code(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn positional_lookup_treats_cwd_directory_and_device_names_as_inline_queries() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::create_dir(scratch.path().join("docs"))?;

    let dir_out = command(&scratch)
        .args(["lookup", "--json", "docs"])
        .output()?;
    assert_code(&dir_out, 0);
    let parsed: Value = serde_json::from_slice(&dir_out.stdout)?;
    assert!(parsed.is_object());

    #[cfg(windows)]
    for query in ["con", "nul", "aux", r"\\nonexistent-host\share"] {
        let out = command(&scratch)
            .args(["lookup", "--json", query])
            .output()?;
        assert_code(&out, 0);
        let parsed: Value = serde_json::from_slice(&out.stdout)?;
        assert!(parsed.is_object());
    }
    Ok(())
}

#[test]
fn lint_fix_in_place_refuses_read_only_file_without_orphaning_temp_files() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let target_dir = scratch.path().join("sub");
    fs::create_dir(&target_dir)?;
    let target = target_dir.join("note.txt");
    fs::write(&target, "مي رود")?;

    let mut perms = fs::metadata(&target)?.permissions();
    perms.set_readonly(true);
    fs::set_permissions(&target, perms)?;

    let out = command(&scratch)
        .args(["lint", "--fix", "--in-place"])
        .arg(&target)
        .output()?;

    let mut reset = fs::metadata(&target)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        reset.set_mode(0o644);
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    reset.set_readonly(false);
    fs::set_permissions(&target, reset)?;

    assert_code(&out, 2);
    let entries: Vec<_> = fs::read_dir(&target_dir)?
        .map(|entry| entry.map(|item| item.file_name()))
        .collect::<std::io::Result<_>>()?;
    assert_eq!(entries.len(), 1, "unexpected leftover files: {entries:?}");
    Ok(())
}

#[cfg(windows)]
#[test]
fn sync_batch_dry_run_accepts_mixed_case_nested_diagnostics_on_windows() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    fs::create_dir(scratch.path().join("videos"))?;
    fs::create_dir(scratch.path().join("subs"))?;
    fs::write(scratch.path().join("videos/S01E01.mkv"), b"stub")?;
    fs::write(
        scratch.path().join("subs/S01E01.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nHi\n",
    )?;

    let out = command(&scratch)
        .args([
            "sync-batch",
            "--videos-dir",
            "videos",
            "--subtitles-dir",
            "subs",
            "--out-dir",
            "aligned",
            "--diagnostics-dir",
            "ALIGNED/diagnostics",
            "--dry-run",
        ])
        .output()?;
    assert_code(&out, 0);
    let report: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["pairs"].as_array().map(Vec::len), Some(1));
    Ok(())
}
