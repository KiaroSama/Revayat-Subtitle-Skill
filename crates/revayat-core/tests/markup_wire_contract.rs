//! Renderer-facing markup and runtime Unicode compatibility.

use revayat_core::{markup, text_pipeline as text};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use unicode_bidi::BidiClass;

#[test]
fn font_scan_ignores_hidden_elements_and_decodes_attribute_references() -> Result<(), String> {
    let fragment = concat!(
        "<!DOCTYPE html><!--<font face=Hidden>--!>",
        "<![CDATA[<font face=HiddenCdata>]]>",
        "<title>&amp; <font face=HiddenTitle></TiTlE>",
        "<script><font face=HiddenScript></script>",
        "</9><font face=Vazir>",
        "<FONT FACE='A&#0000;B' face='Euro&#x80;Name' FACE='Bound&#1;ary'/>",
    );
    assert_eq!(
        markup::srt_font_names(fragment.into())?,
        json!({"$set":["A\u{fffd}B","Boundary","Euro€Name","Vazir"]})
    );
    assert_eq!(
        markup::srt_font_names(format!("<font face='&#{};'>", "9".repeat(4301))),
        Err("ValueError: HTML numeric character reference exceeds the 4300-digit limit".into())
    );
    Ok(())
}

#[test]
fn unicode_runtime_can_use_older_letter_database_without_discarding_text() -> Result<(), String> {
    // Cyrillic Tje is assigned in Unicode 16.0 but unassigned in the Unicode
    // 15.1 tables used by Python 3.13. Its bytes must still reach the editor.
    let tje = '\u{1c89}';
    let runtime = text::python_word_class(&[(tje, false), ('A', true)])
        .ok_or("covered runtime Unicode table is older than the regex database")?;
    let raw = format!("{tje}می رو");
    assert_eq!(text::normalize_persian_zwnj(raw.clone())?, raw);
    assert_eq!(
        text::normalize_persian_zwnj_with_word_class(raw, Some(&runtime))?,
        format!("{tje}می‌رو")
    );
    let prepared = text::prepare_watermark_text(format!("<i>Subtitles by {tje}</i>"))?;
    // The preparation step case-folds the uppercase Tje to its lowercase pair.
    let lower_runtime = text::python_word_class(&[('\u{1c8a}', false)])
        .ok_or("covered runtime Unicode table is older than the case-fold database")?;
    assert_eq!(
        text::watermark_reason_prepared(prepared.clone(), None)?,
        "fansub-credit"
    );
    assert_eq!(
        text::watermark_reason_prepared(prepared, Some(&lower_runtime))?,
        ""
    );
    Ok(())
}

#[test]
fn watermark_preparation_respects_srt_markup_and_literal_ass_markup() -> Result<(), String> {
    let srt = "<i>SUBTITLES BY ALEX</i><br/>\u{200f}@TEAM";
    let prepared = text::prepare_watermark_text(srt.into())?;
    assert_eq!(prepared, "subtitles by alex\n@team");
    assert_eq!(
        text::watermark_reason_prepared(prepared, None)?,
        "fansub-credit"
    );
    let ass = r"<i>SUBTITLES BY ALEX</i>\N@TEAM";
    assert_eq!(
        text::prepare_watermark_text_with_kind(ass.into(), "ass")?,
        "<i>subtitles by alex</i>\n@team"
    );
    assert_eq!(text::watermark_reason_with_kind(ass.into(), "ass")?, "");
    assert!(text::prepare_watermark_text_with_kind("Title".into(), "vtt").is_err());
    Ok(())
}

#[test]
fn supplied_bidi_classes_are_used_for_non_arabic_rtl_scripts() -> Result<(), String> {
    let adlam = '\u{1e900}';
    let phrase = format!("{adlam} A.");
    let classes = HashMap::from([(adlam, BidiClass::R), ('A', BidiClass::L)]);
    assert!(markup::has_rtl_with_classes(&phrase, &classes));
    assert!(markup::has_ltr_with_classes(&phrase, &classes));
    assert!(!markup::has_rtl_with_classes(&phrase, &HashMap::new()));
    let wrapped = format!("\u{200f}\u{2067}{phrase}\u{2069}");
    assert_eq!(
        markup::rtl_with_classes(&phrase, "srt", "rtl", false, &classes)?,
        wrapped
    );
    assert_eq!(
        text::anchor_rtl_line_with_letters(
            phrase,
            Some("srt".into()),
            Some("rtl".into()),
            Some(&HashSet::from([adlam])),
        )?,
        wrapped
    );
    Ok(())
}

#[test]
fn wrapping_requires_dimensions_only_when_requested() -> Result<(), String> {
    let prepare = |wrap| {
        text::prepare_cue_text_with_word_class(
            "<i>می رو</i>".into(),
            Some("ass".into()),
            Some("rtl".into()),
            None,
            Some(true),
            Some(wrap),
            None,
        )
    };
    assert_eq!(prepare(false)?, r"{\i1}می‌رو{\i0}");
    assert!(prepare(true).unwrap_err().contains("NoneType"));
    assert!(
        text::wrap_subtitle_lines("Hello".into(), None, Some(2))
            .unwrap_err()
            .contains("NoneType")
    );
    assert!(
        text::wrap_subtitle_lines("Hello".into(), Some(42), None)
            .unwrap_err()
            .contains("NoneType")
    );
    Ok(())
}
