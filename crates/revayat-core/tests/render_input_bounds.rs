use revayat_core::{
    render::{sample_plan, sampling},
    subtitle_formats::document::{Cue, Document, parse},
    validation::MAX_TIME_MS,
};
use serde_json::json;

#[test]
fn public_sampling_rejects_invalid_timing_without_panicking_or_wrapping() {
    for (start, end) in [
        (i64::MIN, 1),
        (-1, 1000),
        (1000, 1000),
        (2000, 1000),
        (0, i64::MAX),
        (MAX_TIME_MS, MAX_TIME_MS + 1),
    ] {
        let doc = Document {
            kind: "srt".into(),
            cues: vec![Cue {
                id: "c000001".into(),
                start,
                end,
                text: "Authored fixture".into(),
                ..Cue::default()
            }],
            ..Document::default()
        };
        assert!(sampling::samples(&doc, false, &[]).is_err());
        assert!(sample_plan(json!({"$object": "Document", "attrs": doc}), true, None).is_err());
    }
}

#[test]
fn sampling_valid_source_precision_and_shared_frames_are_unchanged() -> Result<(), String> {
    let doc = parse(
        "1\n00:00:01,001 --> 00:00:02,009\nFirst\n\n2\n00:00:01,201 --> 00:00:01,809\nSecond\n",
        "srt",
    )?;
    assert_eq!(
        sampling::samples(&doc, true, &[])?,
        [json!({"time_seconds": 1.505, "cue_indices": [1, 2]})]
    );
    Ok(())
}

#[test]
fn p075_requested_font_cap() -> Result<(), String> {
    let mut doc = Document {
        kind: "ass".into(),
        style_fields: vec!["fontname".into()],
        ..Default::default()
    };
    doc.styles
        .insert("Default".into(), vec!["Font00000".into()]);
    for index in 0..10_000 {
        doc.cues.push(Cue {
            text: format!("{{\\fnFont{index:05}}}x"),
            ..Default::default()
        });
    }
    doc.cues.push(doc.cues[0].clone());
    let fonts = sampling::requested_fonts(&doc)?;
    assert_eq!(fonts.len(), 10_000);
    assert_eq!(fonts[0], "Font00000");
    assert_eq!(fonts[9_999], "Font09999");
    doc.styles.insert("Extra".into(), vec!["Over limit".into()]);
    assert!(
        sampling::requested_fonts(&doc)
            .unwrap_err()
            .contains("unique requested fonts")
    );
    doc.kind = "srt".into();
    doc.cues[0].text = "<font face='Font00000'>duplicate</font>".into();
    assert_eq!(
        sampling::requested_fonts(&doc)?,
        ["Font00000", "Over limit"]
    );
    Ok(())
}
