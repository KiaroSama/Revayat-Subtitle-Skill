//! Compatibility bridge tests against literal ASS and SRT wire output.

use revayat_core::subtitle_formats::{self as formats, document};
use serde_json::{Value, json};

fn cue(id: &str, start: i64, end: i64, text: &str) -> Value {
    json!({"$object":"Cue","attrs":{"id":id,"start":start,"end":end,"text":text}})
}

fn srt(cues: Vec<Value>) -> Value {
    json!({"$object":"Document","attrs":{"kind":"srt","cues":cues}})
}

#[test]
fn marked_srt_document_converts_to_ass_and_can_be_serialized_twice() -> Result<(), String> {
    let source = srt(vec![
        cue("dialogue", 1205, 2229, "<i>Stay here.</i>\nPlease."),
        cue("credit", 3000, 3999, "https://example.test"),
    ]);
    let first = formats::srt_document_to_ass(
        source,
        None,
        "Authored fixture".into(),
        Some(640),
        Some(360),
        "ltr".into(),
        false,
        true,
        false,
        42,
    )?;
    assert_eq!(
        first["$tuple"][1],
        json!([{
            "id":"credit","start_ms":3000,"end_ms":3999,"reason":"url-ad","text":"https://example.test"
        }])
    );
    let first_doc = first["$tuple"][0].clone();
    assert_eq!(first_doc["$object"], "Document");
    assert_eq!(
        first_doc["attrs"]["sections"][0]["$tuple"][0],
        "[Script Info]"
    );
    let second = formats::ass_document_to_ass(
        first_doc,
        None,
        "Revised title".into(),
        "ltr".into(),
        false,
        true,
        false,
        42,
    )?;
    assert_eq!(second["$tuple"][1], json!([]));
    let doc = second["$tuple"][0].clone();
    let cue_rows = doc["attrs"]["cues"].as_array().ok_or("marked cue array")?;
    let wire = formats::serialize(doc.clone(), cue_rows.clone(), false)?;
    assert!(wire.contains("Title: Revised title") && !wire.contains("Title: Authored fixture"));
    assert!(wire.contains("PlayResX: 640\nPlayResY: 360"));
    assert!(wire.contains(r",0:00:01.20,0:00:02.22,Default,,0,0,0,,{\i1}Stay here.{\i0}\NPlease."));
    let parsed = document::parse(&wire, "ass")?;
    assert_eq!(parsed.cues.len(), 1);
    assert_eq!(parsed.cues[0].text, r"{\i1}Stay here.{\i0}\NPlease.");
    Ok(())
}

#[test]
fn translator_bridge_accepts_both_donor_encodings_and_emits_a_review_slot() -> Result<(), String> {
    let primary = srt(vec![cue("p", 1000, 1600, "Keep me.")]);
    let donor_list = json!(["Release A", srt(vec![cue("a", 1000, 1510, "Aligned note")])]);
    let donor_tuple =
        json!({"$tuple":["Release B", srt(vec![cue("b", 3000, 3520, "Missing line")])]});
    let build = |donors| {
        formats::build_translator_ass(
            primary.clone(),
            Some(donors),
            true,
            None,
            "Authored fixture".into(),
            true,
            "ltr".into(),
            false,
            false,
            42,
        )
    };
    let edition = build(vec![donor_list, donor_tuple])?;
    let output = edition["$tuple"][0].clone();
    assert_eq!(
        edition["$tuple"][1],
        json!({
            "primary_cues":1,"placeholder_slots":1,"watermarks_removed":0,"style":"Default"
        })
    );
    assert_eq!(
        output["attrs"]["source_comments"]["p"],
        json!(["Primary: Keep me.", "Release A: Aligned note"])
    );
    assert_eq!(
        output["attrs"]["source_comments"]["slot-1"],
        json!(["Release B: Missing line"])
    );
    let cues = output["attrs"]["cues"]
        .as_array()
        .ok_or("marked cue array")?;
    let wire = formats::serialize(output.clone(), cues.clone(), false)?;
    assert!(wire.contains("Comment:") && wire.contains("Release B: Missing line"));
    let parsed = document::parse(&wire, "ass")?;
    assert_eq!(parsed.cues[1].text, "");
    assert_eq!((parsed.cues[1].start, parsed.cues[1].end), (3000, 3520));
    assert!(
        build(vec![json!({"$tuple":["only a label"]})])
            .unwrap_err()
            .contains("Invalid donor document record")
    );
    assert!(
        build(vec![json!([42, primary])])
            .unwrap_err()
            .contains("Invalid donor label")
    );
    Ok(())
}

#[test]
fn marked_cue_order_preserves_ass_layers_and_roundtrips_srt_clock() -> Result<(), String> {
    let inputs = vec![
        cue("later-overlap", 1200, 2000, "First layer"),
        cue("earlier-overlap", 800, 1500, "Second layer"),
        cue("independent", 210, 440, "Early cue"),
    ];
    assert_eq!(
        formats::presentation_order(inputs.clone(), "ass".into())?,
        [2, 0, 1]
    );
    assert_eq!(
        formats::presentation_order(inputs.clone(), "srt".into())?,
        [2, 1, 0]
    );
    let wire = formats::serialize(srt(inputs.clone()), inputs, false)?;
    assert!(wire.starts_with("1\n00:00:00,210 --> 00:00:00,440\nEarly cue\n"));
    assert_eq!(document::parse(&wire, "srt")?.cues[1].text, "Second layer");
    assert_eq!(
        formats::timestamp(" 02:07:10,005\t".into(), "srt".into())?,
        7_630_005
    );
    assert_eq!(formats::timecode(7_630_005, "ass".into())?, "2:07:10.00");
    let marked = formats::srt_to_ass(cue("short", 153, 859, "<b>Hold.</b>"))?;
    assert_eq!(marked["attrs"]["text"], r"{\b1}Hold.{\b0}");
    assert_eq!(marked["attrs"]["start"], 150);
    assert_eq!(marked["attrs"]["end"], 850);
    Ok(())
}

#[test]
fn bridge_rejects_malformed_objects_and_out_of_range_timing() {
    assert!(
        formats::ass_template(None, String::new(), None, Some(360))
            .unwrap_err()
            .contains("resolution")
    );
    assert!(
        formats::ass_template(None, String::new(), Some(640), None)
            .unwrap_err()
            .contains("resolution")
    );
    let malformed = json!({"$object":"Document","attrs":{"kind":"srt","cues":17}});
    let good = cue("good", 0, 1000, "Hi.");
    assert_eq!(
        formats::serialize(malformed, vec![good], false),
        Err("ValueError: Invalid subtitle document".into())
    );
    let invalid_cue = json!({"$object":"Cue","attrs":{"start":"tomorrow","end":1000}});
    assert_eq!(
        formats::srt_to_ass(invalid_cue),
        Err("ValueError: Invalid subtitle cue".into())
    );
    assert_eq!(
        formats::srt_to_ass(json!(false)),
        Err("AttributeError: 'bool' object has no attribute 'text'".into())
    );
    assert!(formats::validate_srt_donor_markup("<b>Hold</b>".into()).is_ok());
    assert!(formats::validate_srt_donor_markup("<font face='Arial'>Hold</font>".into()).is_err());
    assert!(formats::timecode(-1, "ass".into()).is_err());
    assert!(formats::timestamp("0:60:00.00".into(), "ass".into()).is_err());
}

#[test]
fn bridge_preserves_style_name_rules_and_nested_reset_references() -> Result<(), String> {
    assert_eq!(formats::ass_key("FontName".into())?, "fontname");
    assert_eq!(
        formats::ass_line_start("\u{feff}\t Style: Default".into())?,
        "Style: Default"
    );
    assert_eq!(
        formats::ass_style_name("  *dEfAuLt".into(), true)?,
        "Default"
    );
    assert_eq!(
        formats::ass_style_name("  *dEfAuLt".into(), false)?,
        "dEfAuLt"
    );
    let marked = json!({"$object":"Cue","attrs":{
        "fields":{"style":"Opening"},
        "text":r"{\rOpening\t(0,100,\rSign)\r}Scene"
    }});
    assert_eq!(
        formats::style_references(marked)?,
        json!({"$set":["Opening","Sign"]})
    );
    let template = formats::ass_template(None, "Authoring canvas".into(), Some(640), Some(360))?;
    let script = &template["attrs"]["sections"][0]["$tuple"][1];
    assert!(script.as_array().is_some_and(|lines| {
        ["Title: Authoring canvas", "PlayResX: 640", "PlayResY: 360"]
            .iter()
            .all(|line| lines.contains(&json!(line)))
    }));
    assert_eq!(template["attrs"]["styles"]["Default"][1], "B Koodak");
    assert_eq!(
        formats::structure(r"{\p1}m 0 0 l 2 2{\p0}text".into(), "ass".into())?,
        vec![
            json!({"$tuple":["tag",r"{\p1}"]}),
            json!({"$tuple":["drawing","m 0 0 l 2 2"]}),
            json!({"$tuple":["tag",r"{\p0}"]})
        ]
    );
    Ok(())
}

#[test]
fn style_builder_roundtrips_decimal_precision_and_preserves_color_bytes() -> Result<(), String> {
    let style = formats::build_ass_style_with_margins(
        "Opening".into(),
        Some(json!("B Koodak")),
        110,
        Some(json!(true)),
        Some(json!(0.00000012)),
        Some(json!("&H02030104")),
        Some(json!("&H11121314")),
        json!(-1.0),
        8,
        12,
        24,
        31,
    )?;
    assert_eq!(
        style,
        "Opening,B Koodak,110,&H00FFFFFF,&H000000FF,&H02030104,&H11121314,-1.0,0,0,0,100,100,0,0,1,1,1.2e-07,8,12,24,31,1"
    );
    let default = formats::build_ass_style(
        "Opening".into(),
        None,
        30,
        None,
        None,
        None,
        None,
        json!(false),
        2,
        21,
    )?;
    assert!(default.starts_with("Opening,B Koodak,30,"));
    assert!(default.ends_with(",1,2.25,2.25,2,10,10,21,1"));
    Ok(())
}

#[test]
fn style_builder_rejects_row_injection_and_wrong_colour_or_numeric_types() {
    let style = |name: &str, font, size, outline, color, margin| {
        formats::build_ass_style(
            name.into(),
            font,
            size,
            outline,
            None,
            color,
            None,
            json!(0),
            2,
            margin,
        )
    };
    assert!(
        style("Injected,Style", None, 20, None, None, 0)
            .unwrap_err()
            .contains("cannot contain commas")
    );
    assert!(
        style("Default", Some(json!(42)), 20, None, None, 0)
            .unwrap_err()
            .contains("attribute 'strip'")
    );
    assert!(
        style("Default", None, 20, Some(json!([])), None, 0)
            .unwrap_err()
            .contains("real number")
    );
    assert!(
        style("Default", None, 0, None, None, 0)
            .unwrap_err()
            .contains("font size must be positive")
    );
    assert!(
        style("Default", None, 20, None, Some(json!(7)), 0)
            .unwrap_err()
            .contains("expected string")
    );
    assert!(
        style("Default", None, 20, None, Some(json!("#123456")), 0)
            .unwrap_err()
            .contains("&HAABBGGRR")
    );
    assert!(
        style("Default", None, 20, None, None, -1)
            .unwrap_err()
            .contains("margins")
    );
}

#[test]
fn p117_plain_json_types() {
    use revayat_core::{runtime, validation, workflow::contract};
    for (value, plain) in [
        (Value::Null, "NoneType"),
        (json!(true), "bool"),
        (json!(1), "int"),
        (json!(1.0), "float"),
        (json!("plain"), "str"),
        (json!([]), "list"),
        (json!({"plain": true}), "dict"),
        (json!({"$int": "123"}), "dict"),
    ] {
        assert_eq!(
            runtime::read_limited(value.clone(), 10).unwrap_err(),
            format!("AttributeError: '{plain}' object has no attribute 'stat'")
        );
        assert_eq!(
            validation::matched(json!("test"), value, "type test".into()).unwrap_err(),
            format!("AttributeError: '{plain}' object has no attribute 'fullmatch'")
        );
    }
    assert_eq!(contract::python_type(&json!({"$int":"123"})), "int");
}
