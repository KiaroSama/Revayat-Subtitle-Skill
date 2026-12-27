use revayat_core::{
    runtime::files,
    subtitle_formats::{conversion, document},
    workflow::{import, review, workspace},
};
use serde_json::json;
use std::fs;

const CONTROLS: &str = "\u{061c}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}";

#[test]
fn converted_dialogue_and_reference_keep_logical_punctuation_and_style() -> Result<(), String> {
    let raw = "{\\i1}\u{200f}\u{2067}.می‌دونم{\\i0}\u{2069}\\N- سلام، OVA 12؟\u{202c}";
    let mut source = document::ass_template(None, "Authored", 1920, 1080)?;
    let mut cue = document::Cue {
        id: "c000001".into(),
        start: 1200,
        end: 2900,
        text: raw.into(),
        ..Default::default()
    };
    cue.fields.insert("style".into(), "Default".into());
    source.cues.push(cue);
    let options = conversion::Options {
        wrap_lines: false,
        strip_watermarks: false,
        ..Default::default()
    };
    let (output, _) = conversion::translator_ass(&source, &[], true, &options)?;
    let payload = document::serialize(&output, &output.cues, false)?;
    assert!(!payload.contains(|c| CONTROLS.contains(c)));
    let parsed = document::parse(&payload, "ass")?;
    assert_eq!(parsed.cues.len(), 1);
    assert_eq!(
        parsed.cues[0].text,
        r"{\fe-1\i1}می‌دونم.{\i0}\N- سلام، OVA 12؟"
    );
    assert_eq!((parsed.cues[0].start, parsed.cues[0].end), (1200, 2900));
    assert_eq!(source.cues[0].text, raw);
    assert_eq!(conversion::convert(&parsed, &options)?.0.cues, parsed.cues);
    Ok(())
}

#[test]
fn reviewed_srt_cleans_malformed_controls_without_moving_ellipses_or_dashes() -> Result<(), String>
{
    let body = "<i>\u{2067}...سلام\u{200f}</i>\n- می‌دونم، علی!\u{2069}\u{202c}";
    let source = document::parse(
        &format!("1\n00:00:01,200 --> 00:00:02,900\n{body}\n"),
        "srt",
    )?;
    let sheet = json!({
        "id": source.cues[0].id, "source_text": body, "action":"preserve",
        "reviewed": true, "start_ms": 1200, "end_ms": 2900, "links": []
    });
    let (cues, _) = review::reviewed_cues(&source, &[sheet], "fa")?;
    assert_eq!(cues[0].text, "<i>...سلام</i>\n- می‌دونم، علی!");
    assert_eq!(source.cues[0].text, body);
    assert_eq!((cues[0].start, cues[0].end), (1200, 2900));
    Ok(())
}

#[test]
fn reviewed_srt_refuses_to_create_a_tag_by_removing_a_control() -> Result<(), String> {
    let body = "سلام <\u{200f}i>دنیا";
    let source = document::parse(
        &format!("1\n00:00:01,200 --> 00:00:02,900\n{body}\n"),
        "srt",
    )?;
    let sheet = json!({
        "id": source.cues[0].id, "source_text": body, "action":"preserve",
        "reviewed": true, "start_ms": 1200, "end_ms": 2900, "links": []
    });
    let error = review::reviewed_cues(&source, &[sheet], "fa").unwrap_err();
    assert!(error.contains("would change subtitle markup"), "{error}");
    Ok(())
}

#[test]
fn long_persian_cue_keeps_repaired_period_on_the_final_wrapped_line() -> Result<(), String> {
    let body = "\u{200f}\u{2067}.سلام امروز هوا خیلی خوبه\u{2069}";
    let source = document::parse(
        &format!("1\n00:00:01,200 --> 00:00:02,900\n{body}\n"),
        "srt",
    )?;
    let options = conversion::Options {
        max_chars: 14,
        ..Default::default()
    };
    let (output, _) = conversion::convert(&source, &options)?;
    let text = &output.cues[0].text;
    assert!(text.contains(r"\N"), "{text}");
    assert_eq!(text.replace(r"\N", " "), r"{\fe-1}سلام امروز هوا خیلی خوبه.");
    Ok(())
}

#[test]
fn paired_reversed_persian_speaker_dashes_move_before_dialogue() -> Result<(), String> {
    for (body, expected) in [
        (
            r"!فکر کنم پام شکسته -\Nبجنب، باید بریم -",
            r"- فکر کنم پام شکسته!\N- بجنب، باید بریم",
        ),
        (r"آره -\Nبفرما -", r"- آره\N- بفرما"),
        (r"{\i1}آره -{\i0}\Nبفرما -", r"{\i1}- آره{\i0}\N- بفرما"),
        (r"این خط -", r"این خط -"),
        (r"آره -\Nبفرما", r"آره -\Nبفرما"),
        (r"- آره\N- بفرما", r"- آره\N- بفرما"),
        (
            r"آره{\i1} بعد -{\i0}\Nبفرما -",
            r"آره{\i1} بعد -{\i0}\Nبفرما -",
        ),
        (r"Version 12 -\Nبفرما -", r"Version 12 -\Nبفرما -"),
    ] {
        let mut source = document::ass_template(None, "Authored", 1920, 1080)?;
        let mut cue = document::Cue {
            id: "c000001".into(),
            start: 1200,
            end: 2900,
            text: body.into(),
            ..Default::default()
        };
        cue.fields.insert("style".into(), "Default".into());
        source.cues.push(cue);
        let options = conversion::Options {
            max_chars: 12,
            ..Default::default()
        };
        let (actual, _) = conversion::convert(&source, &options)?;
        let expected_rtl = if expected.starts_with('{') {
            expected.replacen('{', r"{\fe-1", 1)
        } else {
            format!(r"{{\fe-1}}{expected}")
        };
        assert_eq!(actual.cues[0].text, expected_rtl, "{body}");
        assert_eq!(
            conversion::convert(&actual, &options)?.0.cues[0].text,
            expected_rtl
        );
    }
    Ok(())
}

fn cue_encoding(doc: &document::Document, cue: &document::Cue) -> String {
    let column = doc
        .style_fields
        .iter()
        .position(|field| field == "encoding")
        .expect("encoding column");
    doc.styles[&cue.fields["style"]][column].clone()
}

#[test]
fn conversion_assigns_autodirection_to_persian_dialogue_only() -> Result<(), String> {
    let mut source = document::ass_template(None, "Authored", 1920, 1080)?;
    for (index, text) in [
        r"{\i1}سلام دنیا!{\i0}",
        "HELLO!",
        r"{\fe178}سلام دنیا!",
        r"{\p1}m 0 0 l 10 10{\p0}سلام دنیا!",
        r"{\pos(50,50)}سلام دنیا!",
        r"{\rDefault}سلام دنیا!",
        "دیروز هم رسیدم!",
        "{note}سلام!",
    ]
    .into_iter()
    .enumerate()
    {
        let start = 1000 * (index as i64 + 1);
        let mut cue = document::Cue {
            id: format!("c{:06}", index + 1),
            start,
            end: start + 500,
            text: text.into(),
            ..Default::default()
        };
        cue.fields.insert("style".into(), "Default".into());
        source.cues.push(cue);
    }
    let (converted, _) = conversion::convert(&source, &conversion::Options::default())?;
    let payload = document::serialize(&converted, &converted.cues, false)?;
    let output = document::parse(&payload, "ass")?;
    assert_eq!(
        output
            .cues
            .iter()
            .map(|cue| cue_encoding(&output, cue))
            .collect::<Vec<_>>(),
        ["-1", "1", "1", "1", "1", "1", "-1", "-1"]
    );
    assert_eq!(output.cues[0].text, r"{\fe-1\i1}سلام دنیا!{\i0}");
    assert_eq!(output.cues[0].fields["style"], "Default RTL");
    assert_eq!(output.cues[6].text, r"{\fe-1}دیروز هم رسیدم!");
    assert_eq!(output.cues[7].text, r"{\fe-1}{note}سلام!");
    assert!(!payload.contains(|c| CONTROLS.contains(c)));
    let (again, _) = conversion::convert(&output, &conversion::Options::default())?;
    assert_eq!(document::serialize(&again, &again.cues, false)?, payload);

    // PT-05: Simulate Subtitle Edit 4.0.16 resetting Style Encoding=-1 -> 1.
    let se_saved = payload.replace(",-1\n", ",1\n");
    let se_parsed = document::parse(&se_saved, "ass")?;
    assert!(se_parsed.cues[0].text.starts_with(r"{\fe-1\i1}"));
    assert!(se_parsed.cues[6].text.starts_with(r"{\fe-1}"));
    assert!(!se_saved.contains(|c| CONTROLS.contains(c)));

    let encoding = source.style_fields.len() - 1;
    let mut occupied = source.styles["Default"].clone();
    occupied[0] = "Default RTL".into();
    occupied[encoding] = "178".into();
    source.styles.insert(occupied[0].clone(), occupied.clone());
    let (converted, _) = conversion::convert(&source, &conversion::Options::default())?;
    assert_eq!(converted.styles["Default RTL"], occupied);
    for index in [0, 6] {
        assert_eq!(converted.cues[index].fields["style"], "Default RTL 2");
        assert_eq!(cue_encoding(&converted, &converted.cues[index]), "-1");
    }
    source.styles.get_mut("Default").expect("default style")[encoding] = "178".into();
    let (converted, _) = conversion::convert(&source, &conversion::Options::default())?;
    assert_eq!(cue_encoding(&converted, &converted.cues[0]), "178");
    Ok(())
}

#[test]
fn reviewed_ass_and_srt_upgrade_emit_separate_rtl_and_latin_styles() -> Result<(), String> {
    let authored =
        "1\n00:00:01,000 --> 00:00:01,500\nسلام دنیا!\n\n2\n00:00:02,000 --> 00:00:02,500\nHELLO!\n";
    let srt = document::parse(authored, "srt")?;
    let options = conversion::Options {
        direction: "ltr",
        ..Default::default()
    };
    let (ass, _) = conversion::convert(&srt, &options)?;
    let ass = document::serialize(&ass, &ass.cues, false)?;
    for (ext, source) in [("ass", ass.as_str()), ("srt", authored)] {
        let root = tempfile::tempdir().map_err(|error| error.to_string())?;
        let input = root.path().join(format!("S01E01.{ext}"));
        fs::write(&input, source).map_err(|error| error.to_string())?;
        let work = root.path().join("work");
        import::prepare(
            std::slice::from_ref(&input),
            &work,
            &import::ImportOptions {
                series: "Authored editor-safe ASS",
                season: 1,
                encoding: "utf-8",
                glossary: None,
                language: "fa",
                output_format: "ass",
            },
        )?;
        let mut project = workspace::read_record(&work, "project.json")?;
        project["episodes"] =
            json!([{"id":"S01E01","base":"s0001","comparison":"Authored style fixture"}]);
        files::write_json(&work.join("project.json"), &project)?;
        files::write_json(
            &work.join("glossary.json"),
            &json!({
                "series":"Authored editor-safe ASS","terms":[], "terms_reviewed":true,
                "research":[{"url":"https://github.com/libass/libass/wiki", "note":"Authored style fixture"}]
            }),
        )?;
        let mut rows = workspace::read_record(&work, "worksheets/s0001.json")?;
        for row in rows.as_array_mut().expect("worksheet array") {
            row["action"] = json!("preserve");
            row["reviewed"] = json!(true);
        }
        files::write_json(&work.join("worksheets/s0001.json"), &rows)?;
        let built = workspace::assemble(&work, None)?;
        let payload =
            std::str::from_utf8(&built.files["S01E01.ass"]).map_err(|error| error.to_string())?;
        let output = document::parse(payload, "ass")?;
        assert_eq!(cue_encoding(&output, &output.cues[0]), "-1", "{ext}");
        assert_eq!(cue_encoding(&output, &output.cues[1]), "1", "{ext}");
        assert_eq!(
            fs::read(&input).map_err(|error| error.to_string())?,
            source.as_bytes()
        );
    }
    Ok(())
}

#[test]
fn p058_recover_word_boundary() -> Result<(), String> {
    let body = "<i>\u{200f}\u{0645}\u{06cc}\u{200f}\u{0631}\u{0648}\u{0645}!</i>";
    let source = document::parse(
        &format!("1\n00:00:01,200 --> 00:00:02,900\n{body}\n"),
        "srt",
    )?;
    let literal = body.replace('\u{200f}', "");
    let repaired = literal.replace("\u{06cc}\u{0631}", "\u{06cc}\u{200c}\u{0631}");
    for action in ["preserve", "edit"] {
        let sheet = json!({"id": source.cues[0].id, "source_text": body, "action": action,
            "reviewed": true, "start_ms": 1200, "end_ms": 2900, "links": [], "text": body});
        let (cues, _) = review::reviewed_cues(&source, std::slice::from_ref(&sheet), "fa")?;
        assert_eq!(cues[0].text, repaired);
        let (cues, _) = review::reviewed_cues(&source, &[sheet], "ar")?;
        assert_eq!(cues[0].text, literal);
    }
    let options = conversion::Options {
        wrap_lines: false,
        ..Default::default()
    };
    let (converted, _) = conversion::convert(&source, &options)?;
    assert!(converted.cues[0].text.contains('\u{200c}'));
    assert!(!converted.cues[0].text.contains(|c| CONTROLS.contains(c)));
    assert_eq!(
        conversion::convert(&converted, &options)?.0.cues,
        converted.cues
    );
    Ok(())
}

#[test]
fn p059_speaker_em_dash() -> Result<(), String> {
    for dash in ['-', '\u{2013}', '\u{2014}'] {
        let authored = format!("{{\\i1}}{dash} First speaker{{\\i0}}\\N{dash} Second speaker");
        let wrapped =
            revayat_core::text_pipeline::wrap_subtitle_lines(authored.clone(), Some(8), Some(2))?;
        assert_eq!(wrapped, authored);
        let ordinary = format!("First topic\\N{dash}second topic");
        let wrapped =
            revayat_core::text_pipeline::wrap_subtitle_lines(ordinary, Some(50), Some(2))?;
        assert!(wrapped.contains(&format!("{dash}second")));
    }
    Ok(())
}

#[test]
fn pt12_pt13_double_punctuation_and_multistyle_persian_rtl() -> Result<(), String> {
    let mut source = document::ass_template(None, "MultiStyle", 1920, 1080)?;
    let mut italics = source.styles["Default"].clone();
    italics[0] = "Italics".into();
    source.styles.insert("Italics".into(), italics);
    let mut sign = source.styles["Default"].clone();
    sign[0] = "Eyecatch".into();
    source.styles.insert("Eyecatch".into(), sign);

    for (id, style, text) in [
        ("c000001", "Italics", "!!چه خبر"),
        ("c000002", "Eyecatch", "عنوان"),
    ] {
        let mut cue = document::Cue {
            id: id.into(),
            start: 1000,
            end: 2500,
            text: text.into(),
            ..Default::default()
        };
        cue.fields.insert("style".into(), style.into());
        source.cues.push(cue);
    }
    let (converted, _) = conversion::convert(&source, &conversion::Options::default())?;
    assert_eq!(converted.cues[0].text, r"{\fe-1}چه خبر!!");
    assert_eq!(converted.cues[0].fields["style"], "Italics RTL");
    assert_eq!(cue_encoding(&converted, &converted.cues[0]), "-1");
    assert_eq!(converted.cues[1].fields["style"], "Eyecatch");
    assert_eq!(cue_encoding(&converted, &converted.cues[1]), "1");
    Ok(())
}
