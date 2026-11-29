use revayat_core::{
    lookup, markup, runtime,
    subtitle_formats::{LineEnding, SubtitleFormat, document},
};

#[test]
fn keeps_source_precision_while_reporting_floored_centiseconds() -> Result<(), String> {
    let source = "\u{feff}1\r\n00:00:00,019 --> 00:00:00,039\r\nHello\r\n";
    let document = document::parse(source, "srt")?;
    assert_eq!(document.format(), Some(SubtitleFormat::Srt));
    assert_eq!(document.line_ending, LineEnding::CrLf);
    assert!(document.bom);
    let cue = &document.cues[0];
    assert_eq!((cue.start_cs(), cue.end_cs()), (1, 3));
    assert_eq!((cue.start, cue.end), (19, 39));
    assert_eq!(
        document::effective_times(cue.start, cue.end, "ass"),
        Ok((10, 30))
    );
    assert!(document::effective_times(11, 19, "ass").is_err());
    Ok(())
}

#[test]
fn finds_the_bundled_koodak_and_terminology_banks() -> Result<(), String> {
    let fonts = runtime::assets::bundled_fonts_dir().ok_or("missing bundled fonts")?;
    let bytes = std::fs::read(fonts.join("BKOODB.TTF")).map_err(|error| error.to_string())?;
    let metrics = markup::font_metrics(&bytes, 0).map_err(|error| error.to_string())?;
    assert_eq!(
        metrics,
        markup::FontMetrics {
            units_per_em: 2048,
            ascender: 1255,
            descender: -793,
            line_gap: 0,
        }
    );
    assert!(markup::font_metrics(&bytes, 1).is_err());
    assert!(markup::font_metrics(&bytes[..4], 0).is_err());
    let glyphs =
        markup::font::check_persian_glyphs(&bytes, 0).map_err(|error| error.to_string())?;
    assert!(glyphs.valid_face);
    assert!(
        glyphs.missing_codepoints.is_empty(),
        "{:?}",
        glyphs.missing_codepoints
    );
    assert!(markup::font::check_persian_glyphs(&bytes[..4], 0).is_err());
    let report = lookup::lookup_text("", false)?;
    assert_eq!(report, serde_json::json!({"idioms": [], "glossary": []}));
    Ok(())
}

#[test]
fn font_validation_requires_a_valid_header_and_maximum_profile() -> Result<(), String> {
    let fonts = runtime::assets::bundled_fonts_dir().ok_or("missing bundled fonts")?;
    let font = std::fs::read(fonts.join("BKOODB.TTF")).map_err(|error| error.to_string())?;
    let table_offset = |tag: &[u8; 4]| {
        font[12..]
            .as_chunks::<16>()
            .0
            .iter()
            .take(usize::from(u16::from_be_bytes([font[4], font[5]])))
            .find(|entry| &entry[..4] == tag)
            .map(|entry| u32::from_be_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize)
            .ok_or("missing expected font table")
    };
    for (tag, field) in [(b"head", 18), (b"maxp", 4)] {
        let mut malformed = font.clone();
        let offset = table_offset(tag)? + field;
        malformed[offset..offset + 2].fill(0);
        assert!(markup::font_metrics(&malformed, 0).is_err());
        assert!(markup::font::check_persian_glyphs(&malformed, 0).is_err());
    }
    Ok(())
}

#[test]
fn borrowed_voice_apis_have_typed_results() -> Result<(), String> {
    let result = revayat_core::persian_lint::normalize_str("عدد ۲", "latin")?;
    assert_eq!(result.text, "عدد 2");
    assert_eq!(result.stats["digits_to_latin"], 1);
    assert!(revayat_core::persian_lint::suggestions_str("plain English", false)?.is_empty());
    let root = tempfile::tempdir().map_err(|error| error.to_string())?;
    let bank = root.path().join("test.tsv");
    std::fs::write(
        &bank,
        "business partner\tشریک\tnote\nbusiness partner\tduplicate\tother\n",
    )
    .map_err(|error| error.to_string())?;
    let matches = lookup::lookup_str(
        "Business partners",
        false,
        bank.to_str().ok_or("UTF-8 test path")?,
    )?;
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].fa, "شریک");
    Ok(())
}
