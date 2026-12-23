use revayat_core::{
    render::{ProcessingMode, delivery, renderer},
    runtime::files::write_json,
    subtitle_formats::{
        conversion::{self, Options},
        document::{parse, serialize},
    },
    workflow::workspace::{digest, read_record},
};
use serde_json::json;
use std::fs;
#[path = "support/render_fixture.rs"]
mod fixture;
use fixture::{
    EPISODE, FIXTURE_STYLE, ass, edition, episode, event, ffmpeg, frame_pixels, ink, inspect, io,
    one_edition, paint, path, receipt, refuses, source, workspace,
};

const STYLE: &str = "Default,Arial,42,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,30,30,35,1";
const SRT: &str = "1\n00:00:01,001 --> 00:00:02,009\nx < 5 and y > 2\n";

#[test]
fn reports_missing_ffmpeg_with_actionable_diagnostic() -> Result<(), String> {
    let root = tempfile::tempdir().map_err(io)?;
    let missing = root.path().join("missing-ffmpeg");
    let explicit = missing.to_str().ok_or("expected UTF-8 path")?;
    let report = renderer::doctor(Some(explicit))?;
    assert_eq!(report["ready"], false);
    let error = refuses(renderer::ffmpeg_path(Some(explicit)), "FFmpeg not found");
    assert!(error.contains("libass-enabled"));
    assert!(error.contains("REVAYAT_FFMPEG"));
    assert!(error.ends_with(report["error"].as_str().ok_or("expected diagnostic")?));
    Ok(())
}

#[test]
fn ffmpeg_provides_real_ass_subtitles_and_color_filters() -> Result<(), String> {
    let report = renderer::doctor(None)?;
    assert_eq!(report["ready"], true, "{report}");
    assert_eq!(report["libass"], true, "{report}");
    Ok(())
}

#[test]
fn cpu_and_gpu_requests_render_unsupported_video_with_software() -> Result<(), String> {
    let (root, _work, output) = one_edition()?;
    let video = root.path().join("cpu-only.mkv");
    ffmpeg(
        root.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:d=4",
            "-threads",
            "1",
            "-c:v",
            "ffv1",
            "cpu-only.mkv",
        ],
    )?;
    let render = |mode| {
        renderer::render_with_processing(&output, EPISODE, None, Some(&video), None, false, mode)
    };
    let cpu = render(ProcessingMode::Cpu)?;
    let gpu = render(ProcessingMode::Gpu)?;
    assert_eq!(cpu["video_decoding"]["requested"], "cpu");
    assert_eq!(cpu["video_decoding"]["gpu_frames"], 0);
    assert_eq!(cpu["video_decoding"]["cpu_frames"], 1);
    assert!(cpu["video_decoding"]["fallback"].is_null());
    assert_eq!(gpu["video_decoding"]["requested"], "gpu");
    assert_eq!(gpu["video_decoding"]["gpu_frames"], 0);
    assert_eq!(gpu["video_decoding"]["cpu_frames"], 1);
    assert!(gpu["video_decoding"]["hardware_backend"].is_null());
    assert!(gpu["video_decoding"]["fallback"].as_str().is_some());
    assert_eq!(cpu["frames"][0]["sha256"], gpu["frames"][0]["sha256"]);
    assert_eq!(
        gpu["video_decoding"],
        receipt(&output, &gpu)?["recipe"]["video_decoding"]
    );
    let neutral = renderer::render_with_processing(
        &output,
        EPISODE,
        None,
        None,
        None,
        false,
        ProcessingMode::Gpu,
    )?;
    assert_eq!(neutral["video_decoding"]["cpu_frames"], 0);
    assert_eq!(neutral["video_decoding"]["gpu_frames"], 0);
    assert_eq!(
        neutral["video_decoding"]["fallback"],
        "No video input to decode"
    );
    Ok(())
}

fn oracle(text: &str, bundled: bool) -> Result<(Vec<u8>, String), String> {
    let root = tempfile::tempdir().map_err(io)?;
    fs::write(root.path().join("sample.ass"), text).map_err(io)?;
    let mut filter = "settb=AVTB,setpts=PTS+1.5/TB,ass=sample.ass:shaping=complex".to_owned();
    if bundled {
        let fonts = root.path().join("fonts");
        fs::create_dir(&fonts).map_err(io)?;
        fs::copy(
            renderer::bundled_fonts_dir()
                .ok_or("missing bundled fonts")?
                .join("BKOODB.TTF"),
            fonts.join("BKOODB.TTF"),
        )
        .map_err(io)?;
        filter.push_str(":fontsdir=fonts");
    }
    let output = ffmpeg(
        root.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=0x202020:s=640x360:r=1:d=1",
            "-filter_threads",
            "1",
            "-vf",
            &filter,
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
    ink(&output.stdout, 640, 360);
    Ok((
        output.stdout,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

fn same_pixels(expected: &[u8], actual: &[u8]) {
    assert_eq!(expected.len(), actual.len());
    assert_eq!(
        expected.iter().zip(actual).filter(|(a, b)| a != b).count(),
        0,
        "RGB channels changed"
    );
}

#[test]
fn renders_attested_png_from_unicode_and_space_paths() -> Result<(), String> {
    let (_root, _work, output) = one_edition()?;
    assert!(output.to_string_lossy().contains("فضای کار subtitle tests"));
    let evidence = paint(&output, false)?;
    let original = read_record(&output, "renders/S01E01.json")?;
    let receipt = receipt(&output, &evidence)?;
    let first = &evidence["frames"][0];
    let pixels = frame_pixels(&output, first)?;
    assert_eq!(receipt["subtitle_sha256"], episode(&output)?["sha256"]);
    assert_eq!(receipt["frames"][0]["sha256"], first["sha256"]);
    assert_eq!(receipt["recipe"]["profile"], "rgb24-v1");
    assert_eq!(receipt["recipe"]["fonts"][0]["name"], "BKOODB.TTF");
    assert!(
        receipt["recipe"]["requested_fonts"]
            .as_array()
            .ok_or("expected font list")?
            .contains(&json!("B Koodak"))
    );
    refuses(delivery::qa(&output), "Inspect every");
    assert_eq!(read_record(&output, "renders/S01E01.json")?, original);
    inspect(&output)?;
    assert_eq!(delivery::qa(&output)?["reviewed_frames"], 1);
    let second = paint(&output, false)?;
    assert_ne!(first["file"], second["frames"][0]["file"]);
    assert_eq!(first["sha256"], second["frames"][0]["sha256"]);
    same_pixels(&pixels, &frame_pixels(&output, &second["frames"][0])?);
    assert!(
        !fs::read_dir(&output)
            .map_err(io)?
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().starts_with(".render-"))
    );
    Ok(())
}

#[test]
fn renders_every_cue_and_attests_the_all_cues_recipe() -> Result<(), String> {
    let text = &ass(
        FIXTURE_STYLE,
        "",
        &(0..4)
            .map(|i| event(i, i + 1, "VISIBLE"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let (_root, work) = workspace(&[("S01E01.ass", text)], "en")?;
    let output = edition(&work)?;
    assert_eq!(
        paint(&output, false)?["frames"]
            .as_array()
            .ok_or("expected frames")?
            .len(),
        2
    );
    let all = paint(&output, true)?;
    let receipt = receipt(&output, &all)?;
    assert_eq!(receipt["all_cues"], true);
    let frames = all["frames"].as_array().ok_or("expected frames")?;
    assert_eq!(frames.len(), 4);
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame["cue_indices"], json!([index + 1]));
        frame_pixels(&output, frame)?;
    }
    Ok(())
}

#[test]
fn renders_literal_srt_delimiters_as_visible_content() -> Result<(), String> {
    let (_root, work) = workspace(&[("S01E01.srt", SRT)], "fa")?;
    let sheet = "worksheets/s0001.json";
    let mut rows = read_record(&work, sheet)?;
    rows[0]["action"] = json!("edit");
    rows[0]["text"] = json!("x < 5 و y > 2 رو نگه دار.");
    write_json(&work.join(sheet), &rows)?;
    let output = edition(&work)?;
    let built = fs::read_to_string(output.join("Sub/S01E01.srt")).map_err(io)?;
    assert!(built.contains("x < 5") && built.contains("y > 2"));
    let evidence = paint(&output, true)?;
    frame_pixels(&output, &evidence["frames"][0])?;
    Ok(())
}

#[test]
fn renders_inline_font_and_reset_only_style_with_verified_font_bytes() -> Result<(), String> {
    let reset = FIXTURE_STYLE.replacen("Default", "ResetOnly", 1);
    let text = ass(
        &format!("{FIXTURE_STYLE}\nStyle: {reset}"),
        "",
        &[
            event(0, 1, "Visible"),
            event(
                1,
                2,
                r"{\rResetOnly\fnB Koodak\fsp0\fe-1}من دیروز OVA رو دیدم؛ اسمش «امید» بود.",
            ),
            event(2, 3, "Visible"),
        ]
        .join("\n"),
    );
    let (root, work) = workspace(&[("S01E01.ass", &text)], "fa")?;
    let output = edition(&work)?;
    let fonts = root.path().join("controlled fonts");
    fs::create_dir(&fonts).map_err(io)?;
    let font = fonts.join("authored.ttf");
    let original = fs::read(
        renderer::bundled_fonts_dir()
            .ok_or("missing bundled fonts")?
            .join("BKOODB.TTF"),
    )
    .map_err(io)?;
    fs::write(&font, &original).map_err(io)?;
    let evidence = renderer::render(&output, EPISODE, None, None, Some(&fonts), false)?;
    let record = receipt(&output, &evidence)?;
    assert_eq!(record["recipe"]["fonts"][0]["name"], "authored.ttf");
    assert_eq!(record["recipe"]["fonts"][0]["sha256"], digest(&original));
    assert_eq!(record["recipe"]["requested_fonts"], json!(["B Koodak"]));
    assert_eq!(fs::read(font).map_err(io)?, original);
    let frames = evidence["frames"].as_array().ok_or("expected frames")?;
    let selected = frames
        .iter()
        .find(|f| f["cue_indices"] == json!([2]))
        .ok_or("reset-only cue was not sampled")?;
    frame_pixels(&output, selected)?;
    Ok(())
}

#[test]
fn renders_fr019_editor_safe_latin_first_persian_with_bold_italic() -> Result<(), String> {
    let subtitle = r"{\b1\i1}NASA اینجاست!{\i0\b0}";
    let (_root, work) = workspace(&[("S01E01.ass", &source(subtitle))], "fa")?;
    let output = edition(&work)?;
    let raw = fs::read_to_string(output.join(path(&episode(&output)?["file"])?)).map_err(io)?;
    assert_eq!(parse(&raw, "ass")?.cues[0].text, subtitle);
    let evidence = paint(&output, false)?;
    frame_pixels(&output, &evidence["frames"][0])?;
    let (styled, trace) = oracle(&raw, true)?;
    assert!(
        trace.lines().any(|line| line.contains("fontselect:")
            && line.contains("B Koodak")
            && (line.contains("BKOODB") || line.contains("BKoodak"))),
        "bundled Koodak was not selected: {trace}"
    );
    let plain = raw.replace(r"{\b1\i1}", r"{\b0\i0}");
    assert!(
        styled != oracle(&plain, true)?.0,
        "formatting did not change any pixels"
    );
    Ok(())
}

#[test]
fn renders_persian_terminal_punctuation_with_libass_autodirection() -> Result<(), String> {
    let dialogue = event(1, 3, "تکون نخور!");
    let legacy = ass(FIXTURE_STYLE, "", &dialogue);
    let style = format!(
        "{},-1",
        FIXTURE_STYLE
            .strip_suffix(",1")
            .ok_or("expected authored encoding")?
    );
    let oracle_text = ass(&style, "", &dialogue);
    let input = parse(&legacy, "ass")?;
    let options = Options {
        style: Some(FIXTURE_STYLE),
        wrap_lines: false,
        ..Options::default()
    };
    let (converted, _) = conversion::convert(&input, &options)?;
    let output = serialize(&converted, &converted.cues, false)?;
    let actual = oracle(&output, true)?.0;
    let expected = oracle(&oracle_text, true)?.0;
    same_pixels(&actual, &expected);
    assert_ne!(actual, oracle(&legacy, true)?.0);
    assert_eq!(parse(&output, "ass")?.cues[0].text, r"{\fe-1}تکون نخور!");
    Ok(())
}

#[test]
fn translator_mode_preserves_source_compositing_pixels() -> Result<(), String> {
    let later = event(1, 3, r"{\pos(160,90)\1c&H0000FF&}VISIBLE");
    let earlier = event(0, 3, r"{\pos(160,90)\1c&H00FF00&}VISIBLE");
    let raw = ass(STYLE, "", &format!("{later}\n{earlier}"));
    let doc = parse(&raw, "ass")?;
    let options = Options {
        style: Some(STYLE),
        direction: "ltr",
        fix_zwnj: false,
        wrap_lines: false,
        strip_watermarks: false,
        ..Options::default()
    };
    let (translated, stats) = conversion::build_translator_ass(&doc, &[], true, &options)?;
    let serialized = serialize(&translated, &translated.cues, false)?;
    let roundtrip = parse(&serialized, "ass")?;
    assert_eq!(
        roundtrip.cues.iter().map(|c| c.start).collect::<Vec<_>>(),
        [1000, 0]
    );
    assert!(
        roundtrip
            .cues
            .iter()
            .zip(&doc.cues)
            .all(|(a, b)| a.text == b.text)
    );
    assert_eq!(stats["placeholder_slots"], 0);
    let baseline = oracle(&raw, false)?.0;
    let swapped = oracle(&ass(STYLE, "", &format!("{earlier}\n{later}")), false)?.0;
    assert!(
        baseline != swapped,
        "fixture must detect reversed compositing"
    );
    same_pixels(&baseline, &oracle(&serialized, false)?.0);
    Ok(())
}

#[test]
fn ass_conversion_keeps_literal_tag_pixels() -> Result<(), String> {
    let raw = ass(STYLE, "", &event(1, 3, "A <i> B <br> C"));
    let doc = parse(&raw, "ass")?;
    let (converted, _) = conversion::ass_document_to_ass(
        &doc,
        &Options {
            style: Some(STYLE),
            direction: "ltr",
            fix_zwnj: false,
            wrap_lines: false,
            strip_watermarks: false,
            ..Options::default()
        },
    )?;
    let result = serialize(&converted, &converted.cues, false)?;
    assert_eq!(parse(&result, "ass")?.cues[0].text, "A <i> B <br> C");
    same_pixels(&oracle(&raw, false)?.0, &oracle(&result, false)?.0);
    Ok(())
}

#[test]
fn native_numeric_prefix_padding_changes_libass_pixels() -> Result<(), String> {
    let plain =
        ass(STYLE, "", &event(1, 3, "AVAVAV To To")).replace("PlayResX: 320", "PlayResX:&H140");
    let padded = plain.replace("PlayResX:&H140", "PlayResX: &H140");
    let a = oracle(&plain, false)?.0;
    let b = oracle(&padded, false)?.0;
    same_pixels(&a, &oracle(&plain.replace("&H140", "320"), false)?.0);
    same_pixels(&b, &oracle(&plain.replace("&H140", "240"), false)?.0);
    assert!(a != b, "libass treated leading padding as cosmetic");
    Ok(())
}

#[test]
fn native_unicode_kerning_padding_changes_libass_pixels() -> Result<(), String> {
    let event = event(1, 3, "AVAVAV To To");
    let style = if cfg!(windows) {
        STYLE.to_owned()
    } else {
        STYLE.replace("Arial", "DejaVu Sans")
    };
    let a = oracle(&ass(&style, "Kerning: yes", &event), false)?.0;
    let b = oracle(&ass(&style, "Kerning: \u{a0}yes", &event), false)?.0;
    assert!(
        a != b,
        "kerning fixture must distinguish unicode padding on native libass"
    );
    Ok(())
}

#[test]
fn multi_frame_render_publishes_frames_in_sample_order() -> Result<(), String> {
    let (_root, work) = workspace(
        &[(
            "S01E01.srt",
            "1\n00:00:01,000 --> 00:00:02,000\nFirst\n\n2\n00:00:03,000 --> 00:00:04,000\nSecond\n\n3\n00:00:05,000 --> 00:00:06,000\nThird\n",
        )],
        "en",
    )?;
    let edition = edition(&work)?;
    let evidence = paint(&edition, true)?;
    let frames = evidence["frames"].as_array().ok_or("Expected frames")?;
    assert_eq!(frames.len(), 3);
    for (i, (frame, time)) in frames.iter().zip([1.5, 3.5, 5.5]).enumerate() {
        assert_eq!(frame["time_seconds"], time);
        assert!(path(&frame["file"])?.ends_with(format!("frame-{:04}.png", i + 1)));
    }
    Ok(())
}
