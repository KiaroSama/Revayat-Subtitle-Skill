//! Subtitle markup and logical bidi normalization.

#![forbid(unsafe_code)]

use crate::workflow::contract::markup_python_type as python_type;
use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashMap;
use unicode_bidi::BidiClass;

macro_rules! pattern {
    ($engine:ty, $source:expr) => {{
        static PATTERN: std::sync::OnceLock<$engine> = std::sync::OnceLock::new();
        // INFALLIBLE: Each pattern is built from static literals, exercised by the port tests.
        PATTERN.get_or_init(|| <$engine>::new($source).expect("valid subtitle pattern"))
    }};
}

pub(crate) mod bidi;
pub(crate) mod bidi_prose;
pub mod font;
mod tokens;

pub use crate::text_pipeline::anchor_rtl_line;
pub use font::{FontMetrics, PersianGlyphReport, check_persian_glyphs, font_metrics};
pub(crate) use tokens::drawing_in;
use tokens::{
    Piece::{Drawing, Tag, Text},
    block_spans, hidden, overrides, pieces,
};

fn regex_error(error: fancy_regex::Error) -> String {
    format!("RuntimeError: {error}")
}

pub(crate) fn python_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

pub(crate) fn tag_fits(tag: &str) -> bool {
    let prefix = if tag.starts_with("</") {
        2
    } else {
        tag.chars().next().map_or(0, char::len_utf8)
    };
    tag.len()
        .saturating_sub(prefix + tag.chars().next_back().map_or(0, char::len_utf8))
        <= 127
}

pub fn srt_tag_fits(tag: String) -> Result<bool, String> {
    Ok(tag_fits(&tag))
}

pub fn has_rtl(text: String) -> Result<bool, String> {
    Ok(bidi::has_rtl(&text))
}

pub fn has_ltr(text: String) -> Result<bool, String> {
    Ok(bidi::has_ltr(&text))
}

pub fn has_rtl_with_classes(text: &str, classes: &HashMap<char, BidiClass>) -> bool {
    bidi::has_rtl_with_classes(text, Some(classes))
}

pub fn has_ltr_with_classes(text: &str, classes: &HashMap<char, BidiClass>) -> bool {
    bidi::has_ltr_with_classes(text, Some(classes))
}

pub fn srt_font_names(tag: String) -> Result<Value, String> {
    srt_font_names_with_legacy_attributes(tag, false)
}

pub fn srt_font_names_with_legacy_attributes(
    tag: String,
    legacy_attributes: bool,
) -> Result<Value, String> {
    Ok(json!({"$set": font::names(&tag, legacy_attributes)?}))
}

pub fn drawing_mode(block: String, drawing: bool) -> Result<bool, String> {
    drawing_in(&block, drawing)
}

/// Split subtitle text into `text`, `tag`, and `drawing` pieces in source order.
pub fn subtitle_pieces<'a>(
    text: &'a str,
    kind: &str,
) -> Result<Vec<(&'static str, &'a str)>, String> {
    let mut out = Vec::new();
    pieces(text, kind, |piece, value| {
        let label = match piece {
            Text => "text",
            Tag => "tag",
            Drawing => "drawing",
        };
        out.push((label, value));
        Ok(())
    })?;
    Ok(out)
}

/// Read command names and arguments from one ASS override block, including nested transforms.
pub fn ass_commands(block: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    overrides(block, |name, range| {
        out.push((name.to_owned(), block[range].to_owned()));
        Ok(())
    })?;
    Ok(out)
}

pub(crate) fn is_decoder_active_srt_tag(full_text: &str, tag_start: usize, tag_str: &str) -> bool {
    if !tag_fits(tag_str) {
        return false;
    }
    let Some(body) = tag_str
        .strip_prefix('<')
        .and_then(|tag| tag.strip_suffix('>'))
    else {
        return false;
    };
    let closing = body.starts_with('/');
    let body = body.strip_prefix('/').unwrap_or(body);
    let name = body
        .trim_start_matches(' ')
        .split(' ')
        .next()
        .unwrap_or_default();
    matches!(
        name.to_ascii_lowercase().as_str(),
        "font" | "b" | "i" | "u" | "s" | "br" | "br/"
    ) || (name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_/".contains(&b))
        && !body.starts_with(' ')
        && (closing || tag_start == 0 || full_text.as_bytes().get(tag_start - 1) != Some(&b'<')))
}

fn starts_tab_font(tag: &str) -> bool {
    // FFmpeg keeps these literal; refuse to join them across a removed comment.
    tag.get(..5)
        .is_some_and(|head| head.eq_ignore_ascii_case("<font"))
        && tag.as_bytes().get(5) == Some(&b'\t')
}

pub fn uncomment(text: String, kind: String) -> Result<String, String> {
    let (mut result, mut cursor, mut drawing) = (String::with_capacity(text.len()), 0, false);
    let (mut boundaries, mut active) = (Vec::new(), Vec::new());
    for span in block_spans(&text, &kind) {
        let (range, next) = span?;
        result.push_str(&text[cursor..range.start]);
        cursor = range.end;
        let block = &text[range];
        let remove = if kind == "srt" {
            hidden(block, &kind)
        } else {
            !block.contains('\\')
        };
        if remove {
            if kind == "srt" {
                boundaries.push(result.len());
            }
            if drawing {
                result.push_str("{}");
            }
        } else {
            result.push_str(block);
            if kind == "srt" {
                active.push(block);
            }
        }
        drawing = next;
    }
    result.push_str(&text[cursor..]);
    if !boundaries.is_empty() {
        const ACTIVATED: &str = "ValueError: SRT comment cleanup would activate literal markup; adapt the reviewed text explicitly";
        let mut boundaries = boundaries.into_iter().peekable();
        for tag in pattern!(Regex, r"</?[^<>]{0,127}>").find_iter(&result) {
            while boundaries.peek().is_some_and(|&p| p <= tag.start()) {
                boundaries.next();
            }
            if boundaries.peek().is_none_or(|&p| p >= tag.end()) || !tag_fits(tag.as_str()) {
                continue;
            }
            if is_decoder_active_srt_tag(&result, tag.start(), tag.as_str())
                || starts_tab_font(tag.as_str())
            {
                return Err(ACTIVATED.into());
            }
        }
        let mut current = Vec::new();
        for span in block_spans(&result, &kind) {
            let (range, _) = span?;
            if hidden(&result[range.clone()], &kind) {
                return Err(ACTIVATED.into());
            }
            current.push(&result[range]);
        }
        if current != active {
            return Err(ACTIVATED.into());
        }
    }
    Ok(result)
}

pub fn remap_resets(text: String, mapping: Value) -> Result<String, String> {
    remap_resets_with(text, |name| mapping.get(name))
}

pub(crate) fn remap_resets_with<'a>(
    text: String,
    lookup_style: impl Fn(&str) -> Option<&'a Value>,
) -> Result<String, String> {
    let (mut result, mut cursor) = (String::with_capacity(text.len()), 0);
    for span in block_spans(&text, "ass") {
        let (range, _) = span?;
        result.push_str(&text[cursor..range.start]);
        cursor = range.end;
        let mut block = text[range].to_owned();
        let mut replacements = Vec::new();
        overrides(&block, |name, range| {
            if name == "r" && !range.is_empty() {
                let value = lookup_style(&block[range.clone()])
                    .ok_or("ValueError: Donor reset references an undefined style")?;
                replacements.push((range, value));
            }
            Ok(())
        })?;
        for (range, value) in replacements.into_iter().rev() {
            let value = value.as_str().ok_or_else(|| {
                format!(
                    "TypeError: can only concatenate str (not \"{}\") to str",
                    python_type(value)
                )
            })?;
            block.replace_range(range, value);
        }
        result.push_str(&block);
    }
    result.push_str(&text[cursor..]);
    Ok(result)
}

pub fn validate_bidi(text: String, kind: String) -> Result<(), String> {
    bidi::validate(&text, &kind)
}

/// `direction` defaults to `"rtl"` and `force` defaults to `False` in Python.
pub fn rtl(text: String, kind: String, direction: String, force: bool) -> Result<String, String> {
    bidi::normalize(&text, &kind, &direction, force, None)
}

pub fn rtl_with_classes(
    text: &str,
    kind: &str,
    direction: &str,
    force: bool,
    classes: &HashMap<char, BidiClass>,
) -> Result<String, String> {
    bidi::normalize(text, kind, direction, force, Some(classes))
}

/// `preserve` defaults to `False` in Python.
pub fn clean_empty_lines(text: String, kind: String, preserve: bool) -> Result<String, String> {
    let mut tokens = Vec::new();
    pieces(&text, &kind, |piece, value| {
        tokens.push((piece, value));
        Ok(())
    })?;
    if preserve || tokens.iter().any(|&(piece, _)| piece == Drawing) {
        return Ok(text);
    }
    if kind == "ass" {
        for &(_, block) in tokens.iter().filter(|&&(piece, _)| piece == Tag) {
            let mut karaoke = false;
            overrides(block, |name, _| {
                karaoke |= matches!(name, "k" | "K" | "kf" | "ko" | "kt");
                Ok(())
            })?;
            if karaoke {
                return Ok(text);
            }
        }
    }
    let delimiter = if kind == "ass" { r"\N" } else { "\n" };
    let (mut lines, mut line) = (Vec::new(), Vec::new());
    for (piece, value) in tokens {
        if piece != Text {
            line.push((piece, value));
            continue;
        }
        for (index, part) in value.split(delimiter).enumerate() {
            if index > 0 {
                lines.push(std::mem::take(&mut line));
            }
            line.push((piece, part));
        }
    }
    lines.push(line);
    let (mut result, mut pending, mut retained) = (String::new(), String::new(), false);
    for line in lines {
        let mut prose = line
            .iter()
            .filter_map(|&(piece, value)| (piece == Text).then_some(value))
            .collect::<String>();
        if kind == "ass" {
            prose = prose.replace(r"\n", " ").replace(r"\h", " ");
        }
        if prose
            .chars()
            .any(|c| !bidi::CONTROLS.contains(c) && !python_space(c))
        {
            if retained {
                result.push_str(delimiter);
            }
            retained = true;
            result.push_str(&pending);
            pending.clear();
            for (_, value) in line {
                result.push_str(value);
            }
        } else {
            for (piece, value) in line {
                if piece == Tag {
                    pending.push_str(value);
                } else {
                    pending.extend(value.chars().filter(|&c| bidi::CONTROLS.contains(c)));
                }
            }
        }
    }
    result.push_str(&pending);
    Ok(result)
}

pub(crate) fn persian_prose(language: &str, direction: &str) -> bool {
    let mut parts = language.split('-');
    direction == "rtl"
        && parts.next().is_some_and(|primary| {
            ["fa", "fas", "pes"]
                .iter()
                .any(|tag| primary.eq_ignore_ascii_case(tag))
        })
        && !parts.any(|part| part.eq_ignore_ascii_case("latn"))
}

pub fn paragraph_direction(language: String) -> Result<String, String> {
    let mut parts = language.split('-');
    let first = parts.next().unwrap_or_default().to_ascii_lowercase();
    let mut rtl = "fa fas pes prs ar ara he heb ur urd ps pus dv div yi yid ckb sd ug"
        .split_ascii_whitespace()
        .any(|language| language == first);
    for part in std::iter::once(first.as_str()).chain(parts) {
        if part.eq_ignore_ascii_case("latn") {
            return Ok("ltr".into());
        }
        rtl |= part.eq_ignore_ascii_case("arab") || part.eq_ignore_ascii_case("hebr");
    }
    Ok(if rtl { "rtl" } else { "ltr" }.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subtitle_pieces_preserve_ass_drawing_and_srt_breaks() {
        assert_eq!(
            subtitle_pieces(r"{\p1}m 0 0{hidden}l 1 1{\p0}é", "ass"),
            Ok(vec![
                ("tag", r"{\p1}"),
                ("drawing", "m 0 0"),
                ("tag", "{}"),
                ("drawing", "l 1 1"),
                ("tag", r"{\p0}"),
                ("text", "é"),
            ])
        );
        assert_eq!(
            subtitle_pieces("é<!-- hidden --><i>x</i><BR/>ø", "srt"),
            Ok(vec![
                ("text", "é"),
                ("tag", "<i>"),
                ("text", "x"),
                ("tag", "</i>"),
                ("text", "\n"),
                ("text", "ø"),
            ])
        );
    }

    #[test]
    fn ass_commands_keep_nested_order_and_argument_text() {
        assert_eq!(
            ass_commands(r"{\K7\t(0,100,\fs42\bord(2))\fnCafé}"),
            Ok(vec![
                ("K".to_owned(), "7".to_owned()),
                ("t".to_owned(), r"(0,100,\fs42\bord(2))".to_owned()),
                ("fs".to_owned(), "42".to_owned()),
                ("bord".to_owned(), "2".to_owned()),
                ("fn".to_owned(), "Café".to_owned()),
            ])
        );
        assert_eq!(ass_commands("not an override block"), Ok(vec![]));
    }

    #[test]
    fn markup_helpers_propagate_override_errors() {
        let block = r"{\t(0,100,\fs42}";
        let error = "ValueError: Unbalanced ASS override parentheses";
        assert_eq!(subtitle_pieces(block, "ass"), Err(error.to_owned()));
        assert_eq!(ass_commands(block), Err(error.to_owned()));
    }

    #[test]
    fn counts_utf8_bytes_only_inside_the_tag() {
        assert_eq!(srt_tag_fits(format!("</{}a>", "é".repeat(63))), Ok(true));
        assert_eq!(srt_tag_fits(format!("</{}>", "é".repeat(64))), Ok(false));
    }

    #[test]
    fn finds_bidi_classes_beyond_arabic_and_latin() {
        assert_eq!(has_rtl("\u{200f}×²".into()), Ok(false));
        assert_eq!(has_rtl("\u{1e900}".into()), Ok(true));
        assert_eq!(has_ltr("漢".into()), Ok(true));
        assert_eq!(has_ltr("\u{200e}\u{0378}\u{1171e}".into()), Ok(false));
        assert_eq!(has_ltr("\u{1d6c1}".into()), Ok(true));
    }

    #[test]
    fn decodes_duplicate_font_attributes_without_reading_comments() {
        let tag =
            r#"<!--<font face=hidden>--><FONT face=" A&amp;B " face='C&#x2b;D' FACE="A&amp;B"/>"#;
        assert_eq!(
            srt_font_names(tag.into()),
            Ok(json!({"$set": ["A&B", "C+D"]}))
        );
        assert_eq!(
            srt_font_names(r#"<font face="&fjlig; &NotEqualTilde; &amp=">"#.into()),
            Ok(json!({"$set": ["fj \u{2242}\u{338} &amp="]}))
        );
    }

    #[test]
    fn legacy_python_attribute_entities_keep_their_prefix_contract() {
        assert_eq!(
            srt_font_names_with_legacy_attributes(
                r#"<font face="&fjlig; &amp= &notit; &unknown;">"#.into(),
                true,
            ),
            Ok(json!({"$set": ["fj &= ¬it; &unknown;"]}))
        );
    }

    #[test]
    fn scans_nested_drawings_and_rejects_bad_modes() {
        assert_eq!(drawing_mode(r"{\t(0,1,\p+0002)}".into(), false), Ok(true));
        assert_eq!(
            drawing_mode(r"{\p-1}".into(), false),
            Err("ValueError: ASS drawing mode must be a nonnegative integer".into())
        );
    }

    #[test]
    fn refuses_to_make_markup_by_removing_comments() {
        assert_eq!(
            uncomment("<fo<!--hidden-->nt>".into(), "srt".into()),
            Err(
                "ValueError: SRT comment cleanup would activate literal markup; adapt the reviewed text explicitly".into()
            )
        );
        assert_eq!(
            uncomment(r"{\p1}m 0 0{hidden}l 1 1".into(), "ass".into()).as_deref(),
            Ok(r"{\p1}m 0 0{}l 1 1")
        );
        assert_eq!(
            uncomment("a<br>b".into(), "other".into()).as_deref(),
            Ok("ab")
        );
    }

    #[test]
    fn replaces_only_the_selected_scalar_in_a_transform() {
        let text = r"{\t(\r( , Old ,ignored))}Hello";
        assert_eq!(
            remap_resets(text.into(), json!({"Old": "جدید"})).as_deref(),
            Ok(r"{\t(\r( , جدید ,ignored))}Hello")
        );
        assert_eq!(
            remap_resets(text.into(), json!({})),
            Err("ValueError: Donor reset references an undefined style".into())
        );
    }

    #[test]
    fn validates_isolates_without_reading_comment_controls() {
        assert_eq!(
            validate_bidi(
                "<!--\u{202c}-->\u{2066}\u{202a}site\u{2069}".into(),
                "srt".into()
            ),
            Ok(())
        );
        assert_eq!(
            validate_bidi("\u{2066}\u{202c}".into(), "srt".into()),
            Err("ValueError: Unbalanced bidi embedding terminator".into())
        );
    }

    #[test]
    fn preserves_cross_line_isolates_without_adding_embeddings() {
        let text = "\u{2066}سلام a\\Nسلام b\u{2069}";
        let normalized = "\u{200f}\u{2066}سلام a\u{200f}\\N\u{200f}سلام b\u{2069}\u{200f}";
        assert_eq!(
            rtl(text.into(), "ass".into(), "rtl".into(), false).as_deref(),
            Ok(normalized)
        );
        assert_eq!(
            rtl(normalized.into(), "ass".into(), "rtl".into(), false).as_deref(),
            Ok(normalized)
        );
    }

    #[test]
    fn keeps_karaoke_and_moves_tags_from_empty_lines() {
        let karaoke = r"{\k2}\NHello";
        assert_eq!(
            clean_empty_lines(karaoke.into(), "ass".into(), false).as_deref(),
            Ok(karaoke)
        );
        assert_eq!(
            clean_empty_lines("<i>\n  \nhello\n</i>".into(), "srt".into(), false).as_deref(),
            Ok("<i>hello</i>")
        );
    }

    #[test]
    fn latin_script_overrides_language_and_other_script_subtags() {
        assert_eq!(
            paragraph_direction("fa-Arab-LATN".into()).as_deref(),
            Ok("ltr")
        );
        assert_eq!(paragraph_direction("und-HeBR".into()).as_deref(), Ok("rtl"));
    }
}
