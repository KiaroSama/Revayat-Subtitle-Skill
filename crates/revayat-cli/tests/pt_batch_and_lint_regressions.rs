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

#[test]
fn pt17_convert_strips_embedded_fonts_by_default_and_honors_keep_flag() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("with_fonts.ass");
    let stripped = dir.path().join("stripped.ass");
    let kept = dir.path().join("kept.ass");
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Default,B Koodak,78,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,2,2,10,10,10,1\n",
        "[Fonts]\nfontname: TestFont_0.ttf\nAAAA\n",
        "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,سلام دنیا.\n",
    );
    fs::write(&input, ass)?;

    let out_strip = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            stripped.to_str().unwrap(),
        ],
    )?;
    assert!(
        out_strip.status.success(),
        "{}",
        String::from_utf8_lossy(&out_strip.stderr)
    );
    let report_strip: Value = serde_json::from_slice(&out_strip.stdout)?;
    assert_eq!(report_strip["embedded_fonts_removed"], true);
    let stripped_text = fs::read_to_string(&stripped)?;
    assert!(!stripped_text.contains("[Fonts]"));
    assert!(!stripped_text.contains("TestFont_0.ttf"));

    let out_keep = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            kept.to_str().unwrap(),
            "--keep-embedded-fonts",
        ],
    )?;
    assert!(
        out_keep.status.success(),
        "{}",
        String::from_utf8_lossy(&out_keep.stderr)
    );
    let report_keep: Value = serde_json::from_slice(&out_keep.stdout)?;
    assert_eq!(report_keep["embedded_fonts_removed"], false);
    assert!(fs::read_to_string(&kept)?.contains("[Fonts]"));
    Ok(())
}

#[test]
fn pt20_convert_scales_default_font_size_to_play_res_y() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (res_x, res_y, expected_fs) in [(1920, 1080, 78), (1280, 720, 52), (852, 480, 35)] {
        let input = dir.path().join(format!("in_{res_y}.ass"));
        let out = dir.path().join(format!("out_{res_y}.ass"));
        let ass = format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: {res_x}\nPlayResY: {res_y}\n\
            [V4+ Styles]\n\
            Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
            Style: Default,Arial,35,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,2,2,10,10,10,1\n\
            [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
            Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,سلام.\n"
        );
        fs::write(&input, ass)?;
        let res = cli(
            dir.path(),
            &[
                "convert",
                input.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
            ],
        )?;
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        let report: Value = serde_json::from_slice(&res.stdout)?;
        assert_eq!(report["font_size"], expected_fs, "PlayResY={res_y}");
        let body = fs::read_to_string(&out)?;
        assert!(
            body.contains(&format!("Style: Default RTL,B Koodak,{expected_fs},")),
            "expected scaled Default RTL font size {expected_fs} in:\n{body}"
        );
    }
    // Explicit --font-size overrides scaling.
    let explicit_out = dir.path().join("explicit.ass");
    let res = cli(
        dir.path(),
        &[
            "convert",
            dir.path().join("in_480.ass").to_str().unwrap(),
            "--out",
            explicit_out.to_str().unwrap(),
            "--font-size",
            "60",
        ],
    )?;
    assert!(res.status.success());
    let report: Value = serde_json::from_slice(&res.stdout)?;
    assert_eq!(report["font_size"], 60);
    Ok(())
}

#[test]
fn pt15_pt16_convert_repair_styles_and_main_variants_get_rtl_guard() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("fansub.ass");
    let out = dir.path().join("repaired.ass");
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Default,Arial,78,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,2,2,10,10,10,1\n",
        "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,main,,0,0,0,,سلام خوبی؟\n",
        "Dialogue: 0,0:00:04.00,0:00:06.00,Main - Top,,0,0,0,,بالای صفحه.\n",
        "Dialogue: 0,0:00:07.00,0:00:09.00,Flashback - Italics,,0,0,0,,خاطره قدیمی.\n",
    );
    fs::write(&input, ass)?;
    let res = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--repair-styles",
        ],
    )?;
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let report: Value = serde_json::from_slice(&res.stdout)?;
    let repaired = report["repaired_styles"]
        .as_array()
        .expect("repaired_styles");
    assert_eq!(repaired.len(), 3, "{report}");
    let body = fs::read_to_string(&out)?;
    assert!(body.contains("Style: main RTL,"), "{body}");
    assert!(body.contains("Style: Main - Top RTL,"), "{body}");
    assert!(body.contains("Style: Flashback - Italics RTL,"), "{body}");
    assert_eq!(body.matches("{\\fe-1}").count(), 3, "{body}");
    Ok(())
}
