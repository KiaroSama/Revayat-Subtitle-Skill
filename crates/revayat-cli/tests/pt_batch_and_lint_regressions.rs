use anyhow::Result;
use serde_json::Value;
use std::{fs, process::Command};

fn cli(cwd: &std::path::Path, args: &[&str]) -> Result<std::process::Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
        .current_dir(cwd)
        .env("REVAYAT_LOG_DIR", cwd)
        .args(args)
        .output()?)
}

#[test]
fn pt03_sync_batch_accepts_release_filenames_with_titles_and_crc() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let videos = dir.path().join("videos");
    let subs = dir.path().join("subs");
    let out = dir.path().join("out");
    fs::create_dir(&videos)?;
    fs::create_dir(&subs)?;
    fs::write(
        videos.join("S01E01-I Hate This World [7191CC05].mkv"),
        b"dummy",
    )?;
    fs::write(videos.join("S01OVA02-Bonus [DEAD1234].mkv"), b"dummy")?;
    fs::write(subs.join("S01E01.ass"), b"[Script Info]\n")?;
    fs::write(subs.join("S01OVA02.srt"), b"1\n")?;

    let output = cli(
        dir.path(),
        &[
            "sync-batch",
            "--videos-dir",
            videos.to_str().unwrap(),
            "--subtitles-dir",
            subs.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
            "--dry-run",
        ],
    )?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(parsed["dry_run"], true);
    let pairs = parsed["pairs"].as_array().expect("pairs array");
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0]["episode"], "S01E01");
    assert_eq!(pairs[1]["episode"], "S01OVA02");
    Ok(())
}

#[test]
fn pt03_sync_batch_rejects_ambiguous_multi_episode_filenames() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let videos = dir.path().join("videos");
    let subs = dir.path().join("subs");
    let out = dir.path().join("out");
    fs::create_dir(&videos)?;
    fs::create_dir(&subs)?;
    fs::write(videos.join("S01E01-S01E02 Combined.mkv"), b"dummy")?;
    fs::write(subs.join("S01E01.ass"), b"[Script Info]\n")?;

    let output = cli(
        dir.path(),
        &[
            "sync-batch",
            "--videos-dir",
            videos.to_str().unwrap(),
            "--subtitles-dir",
            subs.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
            "--dry-run",
        ],
    )?;
    assert!(!output.status.success());
    Ok(())
}

#[test]
fn pt04_lint_preserves_ass_headers_font_spaces_timestamps_and_tags() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("S01E01.ass");
    let original = concat!(
        "[Script Info]\n",
        "Title: Test, Episode 1\n",
        "PlayResX: 1280\n",
        "PlayResY: 720\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, Encoding\n",
        "Style: NameChat,2  Mehr,36,1\n",
        "[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.20,0:00:03.40,NameChat,,0,0,0,,{\\pos(100,200)}سلام يكي\\Nمي روم.\n",
    );
    fs::write(&file, original)?;

    let check = cli(
        dir.path(),
        &["lint", "--check", "--json", file.to_str().unwrap()],
    )?;
    assert_eq!(check.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&check.stdout)?;
    assert!(
        report["stats"].get("comma_to_persian").is_none(),
        "must not touch CSV commas: {report}"
    );
    assert!(
        report["stats"].get("digits_to_persian").is_none(),
        "must not touch timestamps/coords: {report}"
    );

    let fix = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", file.to_str().unwrap()],
    )?;
    assert!(
        fix.status.success(),
        "{}",
        String::from_utf8_lossy(&fix.stderr)
    );
    let updated = fs::read_to_string(&file)?;
    assert!(updated.contains("Title: Test, Episode 1\n"));
    assert!(updated.contains("Style: NameChat,2  Mehr,36,1\n"));
    assert!(
        updated.contains("Dialogue: 0,0:00:01.20,0:00:03.40,NameChat,,0,0,0,,{\\pos(100,200)}")
    );
    assert!(updated.contains("یکی\\Nمی‌روم."));
    Ok(())
}

#[test]
fn pt04_lint_preserves_srt_indices_timestamps_and_html_tags() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("S01E01.srt");
    let original = "1\n00:00:01,200 --> 00:00:03,400\n<i>مي روم، يكي!</i>\n";
    fs::write(&file, original)?;

    let fix = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", file.to_str().unwrap()],
    )?;
    assert!(
        fix.status.success(),
        "{}",
        String::from_utf8_lossy(&fix.stderr)
    );
    let updated = fs::read_to_string(&file)?;
    assert_eq!(
        updated,
        "1\n00:00:01,200 --> 00:00:03,400\n<i>می‌روم، یکی!</i>\n"
    );
    Ok(())
}

#[test]
fn pt09_lint_preserves_word_space_before_inline_ass_tags() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("S02E01.ass");
    let clean = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{\\c&H9F4601&}گیر افتاده {\\c&H000000&}در\n",
    );
    fs::write(&file, clean)?;
    let check = cli(
        dir.path(),
        &["lint", "--check", "--json", file.to_str().unwrap()],
    )?;
    assert!(
        check.status.success(),
        "must not flag inline word space: {}",
        String::from_utf8_lossy(&check.stdout)
    );
    let report: Value = serde_json::from_slice(&check.stdout)?;
    assert_eq!(report["stats"], serde_json::json!({}));
    assert_eq!(report["changes"], serde_json::json!([]));
    assert_eq!(report["suggestions"], serde_json::json!([]));

    // Real trailing space before \N and at end-of-line must still be trimmed.
    let dirty = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{\\c&H9F4601&}گیر افتاده {\\c&H000000&}در   \\Nسلام   \n",
    );
    fs::write(&file, dirty)?;
    let fix = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", file.to_str().unwrap()],
    )?;
    assert!(fix.status.success());
    let updated = fs::read_to_string(&file)?;
    assert!(
        updated.contains("{\\c&H9F4601&}گیر افتاده {\\c&H000000&}در\\Nسلام\n"),
        "{updated}"
    );
    Ok(())
}

#[test]
fn pt10_sync_batch_pairs_single_digit_season_dash_and_lowercase_e() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let videos = dir.path().join("videos");
    let subs = dir.path().join("subs");
    let out = dir.path().join("out");
    fs::create_dir(&videos)?;
    fs::create_dir(&subs)?;
    fs::write(
        videos.join("[ASW] Otome Game S2 - 01 [1080p HEVC][4E1C40CE].mkv"),
        b"dummy",
    )?;
    fs::write(
        videos.join("[ASW] Otome Game S2 - 12 [1080p HEVC][45CC4FA7].mkv"),
        b"dummy",
    )?;
    fs::write(
        subs.join("[AnimWorld] Dating Sim S2e01.ass"),
        b"[Script Info]\n",
    )?;
    fs::write(
        subs.join("[AnimWorld] Dating Sim  S2E12 [END].ass"),
        b"[Script Info]\n",
    )?;

    let output = cli(
        dir.path(),
        &[
            "sync-batch",
            "--videos-dir",
            videos.to_str().unwrap(),
            "--subtitles-dir",
            subs.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
            "--dry-run",
        ],
    )?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout)?;
    let pairs = parsed["pairs"].as_array().expect("pairs");
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0]["episode"], "S02E01");
    assert_eq!(pairs[1]["episode"], "S02E12");
    Ok(())
}
