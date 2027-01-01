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
    fs::write(videos.join("Show S2 - 01 [ABCD0123].mkv"), b"dummy")?;
    fs::write(subs.join("S02E01.ass"), b"[Script Info]\n")?;
    // Title fragments containing digits or episode-like prefixes without
    // a token boundary are still release titles, not compact ranges.
    fs::write(videos.join("S03E01-E02nd Chapter.mkv"), b"dummy")?;
    fs::write(subs.join("S03E01-2027 Notes.ass"), b"[Script Info]\n")?;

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
    assert_eq!(pairs.len(), 4);
    assert_eq!(pairs[0]["episode"], "S01E01");
    assert_eq!(pairs[1]["episode"], "S01OVA02");
    assert_eq!(pairs[2]["episode"], "S02E01");
    assert_eq!(pairs[3]["episode"], "S03E01");
    assert!(!out.exists());
    Ok(())
}

#[test]
fn pt03_sync_batch_rejects_ambiguous_multi_episode_filenames() -> Result<()> {
    // Both sides must reject a second explicit range endpoint before the
    // dry-run can silently pair the filename to only its first episode.
    for (stem, canonical) in [
        ("S01E01-S01E02 Combined", "S01E01"),
        ("S01E01-E02 Combined", "S01E01"),
        ("s01e01 - e02 Combined", "S01E01"),
        ("S01E01-E123 Combined", "S01E01"),
        ("S01OVA01-OVA02 Combined", "S01OVA01"),
        ("S01E01-ova02 Combined", "S01E01"),
    ] {
        for ambiguous_video in [true, false] {
            let dir = tempfile::tempdir()?;
            let videos = dir.path().join("videos");
            let subs = dir.path().join("subs");
            let out = dir.path().join("out");
            let diagnostics = dir.path().join("diagnostics");
            fs::create_dir(&videos)?;
            fs::create_dir(&subs)?;
            let (video_stem, sub_stem) = if ambiguous_video {
                (stem, canonical)
            } else {
                (canonical, stem)
            };
            let video = videos.join(format!("{video_stem}.mkv"));
            let subtitle = subs.join(format!("{sub_stem}.ass"));
            fs::write(&video, b"dummy")?;
            fs::write(&subtitle, b"[Script Info]\n")?;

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
                    "--diagnostics-dir",
                    diagnostics.to_str().unwrap(),
                    "--dry-run",
                ],
            )?;
            assert!(
                !output.status.success(),
                "{stem}, ambiguous_video={ambiguous_video}"
            );
            assert!(!out.exists());
            assert!(!diagnostics.exists());
            assert_eq!(fs::read(&video)?, b"dummy");
            assert_eq!(fs::read(&subtitle)?, b"[Script Info]\n");
        }
    }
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
fn pt20_convert_scales_default_style_to_play_res_y_and_sbs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (res_x, res_y, sbs, expected_fs, expected_ol, expected_mv) in [
        (1920, 1080, "yes", 112, 2.25, 10),
        (1280, 720, "yes", 75, 1.5, 8),
        (852, 480, "yes", 50, 1.0, 5),
        (640, 360, "yes", 37, 0.75, 5),
        (852, 480, "no", 50, 2.25, 5),
    ] {
        let input = dir.path().join(format!("in_{res_y}_{sbs}.ass"));
        let out = dir.path().join(format!("out_{res_y}_{sbs}.ass"));
        let ass = format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: {res_x}\nPlayResY: {res_y}\nScaledBorderAndShadow: {sbs}\n\
            [V4+ Styles]\n\
            Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
            Style: Default,Arial,35,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,2,2,10,10,10,1\n\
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
        assert_eq!(
            report["font_size"], expected_fs,
            "PlayResY={res_y} sbs={sbs}"
        );
        assert_eq!(report["outline"], expected_ol, "PlayResY={res_y} sbs={sbs}");
        assert_eq!(report["shadow"], expected_ol, "PlayResY={res_y} sbs={sbs}");
        assert_eq!(
            report["margin_v"], expected_mv,
            "PlayResY={res_y} sbs={sbs}"
        );
        assert_eq!(report["bold"], false, "PlayResY={res_y} sbs={sbs}");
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
            dir.path().join("in_480_yes.ass").to_str().unwrap(),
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

#[test]
fn pt22_convert_calibrates_all_dialogue_styles_flashback_blue_and_prunes_unused() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("episode_480.ass");
    let out1 = dir.path().join("out1.ass");
    let out2 = dir.path().join("out2.ass");
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 852\nPlayResY: 480\nScaledBorderAndShadow: yes\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Title3,A Afsaneh,47,&H00A0400F,&H008581E1,&H00FFFFFF,&H0017366F,-1,0,0,0,100,100,0,0,1,0,0,8,27,27,27,1\n",
        "Style: Main top,Arial,35,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,1,1,8,3,3,27,1\n",
        "Style: Default RTL,Estedad ExtraBold,35,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,2,2,10,10,31,1\n",
        "Style: Italics RTL,Arial,35,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,-1,-1,0,0,100,100,0,0,1,0.5,0.5,2,27,27,31,1\n",
        "Style: Default_top RTL,Arial,35,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,1,1,8,3,3,27,1\n",
        "Style: Flashback RTL,Arial,35,&H00FFFFFF,&H000000FF,&H00400000,&H00400000,-1,0,0,0,100,100,0,0,1,1,1,2,3,3,27,1\n",
        "Style: Flashback_Italics RTL,Arial,35,&H00FFFFFF,&H000000FF,&H00000000,&H00400000,-1,-1,0,0,100,100,0,0,1,1,1,2,13,13,27,1\n",
        "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Title3,,0,0,0,,عنوان قسمت\n",
        "Dialogue: 0,0:00:02.00,0:00:03.00,Default RTL,,0,0,0,,سلام خوبی؟\n",
        "Dialogue: 0,0:00:03.00,0:00:04.00,Italics RTL,,0,0,0,,فکر می‌کنم.\n",
        "Dialogue: 0,0:00:04.00,0:00:05.00,Default_top RTL,,0,0,0,,بالای تصویر.\n",
        "Dialogue: 0,0:00:05.00,0:00:06.00,Flashback RTL,,0,0,0,,خاطره اول.\n",
        "Dialogue: 0,0:00:06.00,0:00:07.00,Flashback_Italics RTL,,0,0,0,,خاطره دوم.\n",
    );
    fs::write(&input, ass)?;
    let res = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            out1.to_str().unwrap(),
            "--prune-unused-styles",
        ],
    )?;
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let report: Value = serde_json::from_slice(&res.stdout)?;
    assert_eq!(report["font_size"], 50);
    assert_eq!(report["outline"], 1.0);
    assert_eq!(report["shadow"], 1.0);
    assert_eq!(report["margin_v"], 5);
    assert_eq!(report["bold"], false);
    let pruned = report["pruned_styles"].as_array().expect("pruned_styles");
    assert!(pruned.iter().any(|v| v == "Main top"), "{pruned:?}");
    assert!(pruned.iter().any(|v| v == "Default"), "{pruned:?}");

    let body1 = fs::read_to_string(&out1)?;
    assert!(!body1.contains("RTL RTL"), "{body1}");
    assert!(
        body1.contains("Style: Title3,A Afsaneh,47,&H00A0400F,&H008581E1,&H00FFFFFF,&H0017366F,-1,0,0,0,100,100,0,0,1,0,0,8,27,27,27,1"),
        "{body1}"
    );
    assert!(
        body1.contains("Style: Default RTL,B Koodak,50,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,1,1,2,10,10,5,-1"),
        "{body1}"
    );
    assert!(
        body1.contains("Style: Italics RTL,B Koodak,50,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,-1,0,0,100,100,0,0,1,1,1,2,10,10,5,-1"),
        "{body1}"
    );
    assert!(
        body1.contains("Style: Default_top RTL,B Koodak,50,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,1,8,10,10,5,-1"),
        "{body1}"
    );
    assert!(
        body1.contains("Style: Flashback RTL,B Koodak,50,&H00FFFFFF,&H000000FF,&H00FF7758,&H00000000,0,0,0,0,100,100,0,0,1,1,1,2,10,10,5,-1"),
        "{body1}"
    );
    assert!(
        body1.contains("Style: Flashback_Italics RTL,B Koodak,50,&H00FFFFFF,&H000000FF,&H00FF7758,&H00000000,0,-1,0,0,100,100,0,0,1,1,1,2,10,10,5,-1"),
        "{body1}"
    );
    assert_eq!(body1.matches("{\\fe-1}").count(), 5, "{body1}");

    // Re-running on the normalized output must be byte-identical.
    let res2 = cli(
        dir.path(),
        &[
            "convert",
            out1.to_str().unwrap(),
            "--out",
            out2.to_str().unwrap(),
            "--prune-unused-styles",
        ],
    )?;
    assert!(
        res2.status.success(),
        "{}",
        String::from_utf8_lossy(&res2.stderr)
    );
    assert_eq!(fs::read_to_string(&out2)?, body1);
    Ok(())
}

#[test]
fn pt23_lint_protects_ass_typeset_quotes_ellipsis_kashida_and_trims_post_break_space() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("S02E01.ass");
    let input = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Title3,,0,0,0,,{\\q2\\pos(100,200)}این                         که\\Nهمیشه نجات میده.\n",
        "Dialogue: 0,0:00:02.00,0:00:03.00,NameChat,,0,0,0,,{\\c&H0500CD&}ـا{\\c&H000000&}ویـ{\\c&H0500CD&}لیـ{\\c&H000000&}......\n",
        "Dialogue: 0,0:00:03.00,0:00:04.00,Default RTL,,0,0,0,,{\\fe-1}گوه‌تـــــوش! صبر کن... فقط 500هزار دیا.\n",
        "Dialogue: 0,0:00:04.00,0:00:05.00,Default RTL,,0,0,0,,{\\fe-1}قسمت بعد، \"آیا از زیباییِ\\Nنابودی لذت می‌بری؟\"\n",
        "Dialogue: 0,0:00:05.00,0:00:06.00,Default RTL,,0,0,0,,{\\fe-1}!پس اون غرور کجاست؟ «!کسی که میاد»\n",
        "Dialogue: 0,0:00:06.00,0:00:07.00,Default RTL,,0,0,0,,{\\fe-1}تایتان‌ها، \\N آماده مبارزه می‌شن.\n",
        "Dialogue: 0,0:00:07.00,0:00:08.00,Default RTL,,0,0,0,,{\\fe-1}چه‌جوری ...دقیقاً بزنم، .وایکانت\n",
    );
    fs::write(&file, input)?;

    let fix = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", file.to_str().unwrap()],
    )?;
    assert!(
        fix.status.success(),
        "{}",
        String::from_utf8_lossy(&fix.stderr)
    );
    let fixed = fs::read_to_string(&file)?;
    assert!(
        fixed.contains("این                         که\\Nهمیشه نجات میده."),
        "must preserve 25-space \\pos placeholder:\n{fixed}"
    );
    assert!(
        fixed.contains("{\\c&H0500CD&}ـا{\\c&H000000&}ویـ{\\c&H0500CD&}لیـ{\\c&H000000&}......"),
        "must preserve inline color-tag ligature kashida:\n{fixed}"
    );
    assert!(
        fixed.contains("گوه‌تـــــوش! صبر کن... فقط ۵۰۰هزار دیا."),
        "must keep anime kashida & ASCII ... while converting Persian digits:\n{fixed}"
    );
    assert!(
        fixed.contains("قسمت بعد، «آیا از زیباییِ\\Nنابودی لذت می‌بری؟»"),
        "must convert balanced cross-\\N quotes without stray space:\n{fixed}"
    );
    assert!(
        fixed.contains("پس اون غرور کجاست؟! «کسی که میاد!»"),
        "must repair reversed leading ! and «! in dialogue:\n{fixed}"
    );
    assert!(
        fixed.contains("تایتان‌ها،\\Nآماده مبارزه می‌شن."),
        "must trim both pre- and post-\\N spaces:\n{fixed}"
    );
    assert!(
        fixed.contains("چه‌جوری ...دقیقاً بزنم، وایکانت"),
        "must preserve space before ... while removing stray single .word:\n{fixed}"
    );

    // Must be fully clean & idempotent (only `میده` suggestion remains on dialogue, not Title3).
    let check = cli(
        dir.path(),
        &["lint", "--check", "--json", file.to_str().unwrap()],
    )?;
    let report: Value = serde_json::from_slice(&check.stdout)?;
    assert_eq!(report["stats"], serde_json::json!({}), "{report}");
    assert_eq!(report["changes"], serde_json::json!([]), "{report}");
    assert_eq!(
        report["suggestions"],
        serde_json::json!([]),
        "must skip typeset Title3 `میده` and suppress `میاد`:\n{report}"
    );

    // Opt-in --strip-kashida and --unicode-ellipsis still protect boundary `ـ` next to `{...}`.
    let strip_file = dir.path().join("strip.ass");
    let strip_in = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Default RTL,,0,0,0,,{\\fe-1}گوه‌تـــــوش! صبر کن...\n",
        "Dialogue: 0,0:00:02.00,0:00:03.00,Default RTL,,0,0,0,,{\\c&H0500CD&}ـا{\\c&H000000&}ویـ{\\c&H0500CD&}لیـ{\\c&H000000&}!\n",
    );
    fs::write(&strip_file, strip_in)?;
    let strip_fix = cli(
        dir.path(),
        &[
            "lint",
            "--fix",
            "--in-place",
            "--strip-kashida",
            "--unicode-ellipsis",
            strip_file.to_str().unwrap(),
        ],
    )?;
    assert!(strip_fix.status.success());
    let stripped = fs::read_to_string(&strip_file)?;
    assert!(stripped.contains("گوه‌توش! صبر کن…"), "{stripped}");
    assert!(
        stripped.contains("{\\c&H0500CD&}ـا{\\c&H000000&}ویـ{\\c&H0500CD&}لیـ{\\c&H000000&}!"),
        "{stripped}"
    );
    Ok(())
}
