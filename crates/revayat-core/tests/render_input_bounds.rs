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
    // A direct JSON Document may retain milliseconds which ASS serialization
    // floors. Both the static midpoint and animation fractions must then lie
    // inside the emitted interval, even for a single-centisecond cue.
    for (text, expected) in [
        ("Static", vec![1.005]),
        (r"{\move(0,0,10,10)}Animated", vec![1.001, 1.005, 1.009]),
    ] {
        let raw = Document {
            kind: "ass".into(),
            cues: vec![Cue {
                id: "c000001".into(),
                start: 1009,
                end: 1011,
                text: text.into(),
                ..Cue::default()
            }],
            ..Document::default()
        };
        let mut effective = raw.clone();
        effective.cues[0].start = 1000;
        effective.cues[0].end = 1010;
        let expected = expected
            .into_iter()
            .map(|time| json!({"time_seconds": time, "cue_indices": [1]}))
            .collect::<Vec<_>>();
        assert_eq!(sampling::samples(&effective, false, &[])?, expected);
        assert_eq!(sampling::samples(&raw, false, &[])?, expected);
        assert_eq!(
            sample_plan(json!({"$object": "Document", "attrs": raw}), true, None)?,
            expected
        );
    }

    // Quantized extrema use the same first-in-document tie policy as an
    // already parsed ASS edition. Raw fractional ties cannot choose a
    // different cue from the emitted interval in sparse sampling.
    let mut raw = Document {
        kind: "ass".into(),
        cues: [(2000, 3010), (1009, 5000), (1000, 5009), (4000, 4500)]
            .into_iter()
            .enumerate()
            .map(|(index, (start, end))| Cue {
                id: format!("c{:06}", index + 1),
                start,
                end,
                text: "Same style".into(),
                ..Cue::default()
            })
            .collect(),
        ..Document::default()
    };
    let plan = sampling::samples(&raw, false, &[])?;
    for cue in &mut raw.cues {
        cue.start = cue.start / 10 * 10;
        cue.end = cue.end / 10 * 10;
    }
    assert_eq!(plan, sampling::samples(&raw, false, &[])?);
    assert_eq!(
        plan.iter()
            .flat_map(|frame| frame["cue_indices"].as_array().unwrap())
            .map(|index| index.as_u64().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([1_u64, 2, 4])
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
