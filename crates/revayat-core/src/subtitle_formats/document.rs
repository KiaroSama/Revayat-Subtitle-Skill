use super::model::line_ending;
pub use super::model::{
    Cue, Document, LineEnding, SubtitleCue, SubtitleDocument, SubtitleFormat, TimestampCs,
};
pub use super::srt::{srt_tags, srt_to_ass};
use super::{
    ass::{fields, parse_ass},
    invalid, markup,
    srt::{parse_srt, serialize_srt},
};
use indexmap::IndexMap;
use std::collections::HashSet;

pub const ASS_FIELDS: &str =
    "Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text";
pub const STYLE_FIELDS: &str = "Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding";
pub const DEFAULT_STYLE: &str = "Default,B Koodak,112,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2.25,2.25,2,10,10,10,1";

pub(crate) use super::style_calibration::normalize_persian_dialogue_styles;
pub use super::style_calibration::{
    DEFAULT_FLASHBACK_BACK_COLOUR, DEFAULT_FLASHBACK_OUTLINE_COLOUR, DEFAULT_FONT_SIZE_1080,
    DEFAULT_MARGIN_L_R, DEFAULT_OUTLINE_SHADOW_1080, calibrated_default_style,
    has_rtl_style_suffix, is_flashback_style, is_persian_dialogue_style, is_valid_ass_colour,
    prune_unused_styles, scaled_border_and_shadow, scaled_default_font_size,
    scaled_default_margin_v, scaled_default_outline_shadow, strip_rtl_style_suffix,
};

pub use super::timing::{effective_times, timecode, timestamp};

pub fn ass_key(s: &str) -> String {
    s.to_ascii_lowercase()
}
pub fn ass_line_start(s: &str) -> &str {
    s.trim_start_matches('\u{feff}')
        .trim_start_matches([' ', '\t'])
}
pub fn ass_style_name(s: &str, reference: bool) -> &str {
    let name = s.trim_start_matches([' ', '\t']).trim_start_matches('*');
    if if reference {
        name.eq_ignore_ascii_case("Default")
    } else {
        name.is_empty()
    } {
        "Default"
    } else {
        name
    }
}

pub(super) fn push_cue(
    doc: &mut Document,
    start: i64,
    end: i64,
    text: String,
    fields: IndexMap<String, String>,
) -> Result<(), String> {
    if doc.cues.len() >= 100000 {
        return Err(invalid("Subtitle exceeds 100000 cues"));
    }
    doc.cues.push(Cue {
        id: format!("c{:06}", doc.cues.len() + 1),
        start,
        end,
        text,
        fields,
    });
    Ok(())
}

pub fn parse(data: &str, kind: &str) -> Result<Document, String> {
    if data.chars().take(16 * 1024 * 1024 + 1).count() > 16 * 1024 * 1024 {
        return Err(invalid("Subtitle text exceeds the supported parse budget"));
    }
    let bom = data.starts_with('\u{feff}');
    let line_ending = line_ending(data);
    let data = data
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    if data.contains(['\0', '\u{fffd}']) {
        return Err(invalid(
            "NUL or replacement characters in subtitles; check the input encoding",
        ));
    }
    let mut doc = Document {
        kind: kind.into(),
        bom,
        line_ending,
        ..Document::default()
    };
    match kind {
        "srt" => parse_srt(&data, &mut doc)?,
        "ass" => parse_ass(&data, &mut doc)?,
        _ => return Err(invalid("Supported formats are .ass and .srt")),
    }
    if doc.cues.is_empty() {
        return Err(invalid("No subtitle cues found"));
    }
    if let Some(cue) = doc.cues.iter().find(|cue| cue.end <= cue.start) {
        return Err(invalid(&format!(
            "Cue {} ends before or at its start",
            cue.id
        )));
    }
    Ok(doc)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresentationOrder {
    Chronological,
    PreserveAssOverlaps,
}

pub fn presentation_order(cues: &[Cue], kind: &str) -> Result<Vec<usize>, String> {
    let policy = match kind {
        "ass" => PresentationOrder::PreserveAssOverlaps,
        "srt" => PresentationOrder::Chronological,
        _ => return Err(invalid("Cue ordering requires ASS or SRT format")),
    };
    let times = cues
        .iter()
        .map(|cue| effective_times(cue.start, cue.end, kind))
        .collect::<Result<Vec<_>, _>>()?;
    let mut order: Vec<_> = (0..times.len()).collect();
    order.sort_by_key(|&i| times[i].0);
    if policy == PresentationOrder::PreserveAssOverlaps {
        let mut begin = 0;
        let mut right = 0;
        for pos in 0..order.len() {
            let (start, end) = times[order[pos]];
            if start >= right {
                order[begin..pos].sort_unstable();
                begin = pos;
                right = end;
            } else {
                right = right.max(end);
            }
        }
        order[begin..].sort_unstable();
    }
    Ok(order)
}
pub fn style_references(cue: &Cue) -> Result<Vec<String>, String> {
    let mut styles = vec![
        ass_style_name(
            cue.fields.get("style").map_or("Default", String::as_str),
            true,
        )
        .to_owned(),
    ];
    styles.extend(
        ass_commands(&cue.text)?
            .into_iter()
            .filter_map(|(n, a)| (n == "r" && !a.is_empty()).then_some(a)),
    );
    styles.sort();
    styles.dedup();
    Ok(styles)
}
pub fn serialize(doc: &Document, cues: &[Cue], remove_fonts: bool) -> Result<String, String> {
    if cues.is_empty() {
        return Err(invalid("Refusing an episode with no retained cues"));
    }
    let order = if doc.chronological {
        let mut order = cues
            .iter()
            .enumerate()
            .map(|(i, c)| Ok((effective_times(c.start, c.end, &doc.kind)?.0, i)))
            .collect::<Result<Vec<_>, String>>()?;
        order.sort_unstable();
        order.into_iter().map(|(_, i)| i).collect()
    } else {
        presentation_order(cues, &doc.kind)?
    };

    if doc.kind == "srt" {
        return serialize_srt(cues, &order);
    }
    let mut used = HashSet::new();
    for cue in cues {
        used.extend(style_references(cue)?);
    }
    if used.iter().any(|name| !doc.styles.contains_key(name)) {
        return Err(invalid("Subtitle references an undefined ASS style"));
    }
    let mut out = Vec::new();
    for (section, lines) in &doc.sections {
        let key = ass_key(section);
        if key == "[aegisub project garbage]"
            || (remove_fonts && matches!(key.as_str(), "[fonts]" | "[graphics]"))
        {
            continue;
        }
        out.push(section.clone());
        if key == "[events]" {
            out.push(format!("Format: {}", doc.event_fields.join(", ")));
            for &index in &order {
                let cue = &cues[index];
                let start = timecode(cue.start, "ass")?;
                let end = timecode(cue.end, "ass")?;
                if cue.text.contains(['\n', '\r']) {
                    return Err(invalid(
                        r"ASS cue text must use literal \N instead of a physical newline",
                    ));
                }
                let row = |text: &str| {
                    doc.event_fields
                        .iter()
                        .map(|k| match k.as_str() {
                            "start" => start.as_str(),
                            "end" => end.as_str(),
                            "text" => text,
                            _ => cue.fields.get(k).map_or("", String::as_str),
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                };
                if let Some(references) = doc.source_comments.get(&cue.id) {
                    for r in references {
                        out.push(format!("Comment: {}", row(r)));
                    }
                }
                out.push(format!("Dialogue: {}", row(&cue.text)));
            }
        } else if key == "[v4+ styles]" {
            out.push(format!("Format: {}", doc.style_fields.join(", ")));
            out.extend(
                doc.styles
                    .iter()
                    .filter(|(name, _)| used.contains(*name))
                    .map(|(_, row)| format!("Style: {}", row.join(","))),
            );
        } else {
            out.extend(
                lines
                    .iter()
                    .filter(|line| {
                        !line.trim().is_empty()
                            && (matches!(key.as_str(), "[fonts]" | "[graphics]")
                                || !line.trim_start().starts_with(';'))
                    })
                    .cloned(),
            );
        }
        out.push(String::new());
    }
    Ok(out.join("\n"))
}
pub fn source_default_style_is_bold(doc: &Document) -> bool {
    if doc.kind != "ass" {
        return false;
    }
    let Some(index) = doc.style_fields.iter().position(|field| field == "bold") else {
        return false;
    };
    let Some(raw) = doc.styles.get("Default").and_then(|row| row.get(index)) else {
        return false;
    };
    if raw.trim().eq_ignore_ascii_case("true") {
        return true;
    }
    let value = raw.trim_start_matches([' ', '\t']);
    let (radix, digits) = ["&H", "&h", "0x", "0X"]
        .iter()
        .find_map(|prefix| value.strip_prefix(prefix))
        .map_or((10u32, value), |hex| (16, hex));
    // libass reads the integer prefix modulo 2^32. Its sign does not affect zero.
    let digits = digits.trim_start_matches([' ', '\t']);
    let digits = digits.strip_prefix(['+', '-']).unwrap_or(digits);
    // Its hexadecimal reader also accepts 0x after the sign and initial base marker.
    let digits = if radix == 16 {
        digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
            .unwrap_or(digits)
    } else {
        digits
    };
    digits
        .chars()
        .map_while(|c| c.to_digit(radix))
        .fold(0u32, |n, digit| n.wrapping_mul(radix).wrapping_add(digit))
        != 0
}

pub(crate) fn ass_bidi_context(doc: &Document, cue: &Cue) -> crate::markup::bidi_prose::AssContext {
    use crate::markup::bidi_prose::{AssContext, header_integer};
    let mut wrap_style = 0;
    if doc.kind == "ass" {
        for (_, lines) in doc
            .sections
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("[script info]"))
        {
            for line in lines {
                if let Some(value) = ass_line_start(line).strip_prefix("WrapStyle:") {
                    wrap_style = header_integer(value);
                }
            }
        }
    }
    AssContext::new(
        wrap_style,
        cue.fields.get("effect").map_or("", String::as_str),
    )
}

/// Parse PlayResY from `[Script Info]`, defaulting to 1080 when missing or invalid.
pub fn play_res_y(doc: &Document) -> i64 {
    doc.sections
        .iter()
        .find(|(name, _)| ass_key(name) == "[script info]")
        .and_then(|(_, lines)| {
            lines.iter().find_map(|line| {
                let trimmed = ass_line_start(line).trim();
                let (key, val) = trimmed.split_once(':')?;
                ass_key(key.trim())
                    .eq("playresy")
                    .then(|| val.trim().parse::<i64>().ok())?
                    .filter(|&v| v > 0)
            })
        })
        .unwrap_or(1080)
}

/// Add fallback Style rows for any ASS style referenced by cues but missing from `[V4+ Styles]`.
pub fn repair_undefined_styles(doc: &mut Document, fallback_style: &str) -> Vec<String> {
    if doc.kind != "ass" {
        return Vec::new();
    }
    let Some(base_row) = doc
        .styles
        .get(fallback_style)
        .or_else(|| doc.styles.get("Default"))
        .or_else(|| doc.styles.values().next())
        .cloned()
    else {
        return Vec::new();
    };
    let name_idx = doc.style_fields.iter().position(|f| f == "name");
    let align_idx = doc.style_fields.iter().position(|f| f == "alignment");
    let mut repaired = Vec::new();
    for cue in &doc.cues {
        let Ok(refs) = style_references(cue) else {
            continue;
        };
        for name in refs {
            if doc.styles.contains_key(&name) {
                continue;
            }
            let mut row = base_row.clone();
            if let Some(i) = name_idx {
                row[i] = name.clone();
            }
            if let Some(i) = align_idx
                && name.to_ascii_lowercase().contains("top")
            {
                row[i] = "8".into();
            }
            doc.styles.insert(name.clone(), row);
            repaired.push(name);
        }
    }
    repaired
}

pub(crate) fn use_rtl_dialogue_style(
    doc: &mut Document,
    cue: &mut Cue,
    generated_style: &str,
    selected_style: &mut Option<String>,
) -> Result<(), String> {
    use crate::markup::bidi_prose::{header_integer, project};
    use unicode_bidi::{BidiClass, bidi_class};

    let style = ass_style_name(
        cue.fields.get("style").map_or("Default", String::as_str),
        true,
    );
    if !is_persian_dialogue_style(style, generated_style)
        || cue
            .fields
            .get("effect")
            .is_some_and(|effect| !effect.trim().is_empty())
    {
        return Ok(());
    }
    let (Some(name), Some(encoding)) = (
        doc.style_fields.iter().position(|field| field == "name"),
        doc.style_fields
            .iter()
            .position(|field| field == "encoding"),
    ) else {
        return Ok(());
    };
    let Some(row) = doc.styles.get(style) else {
        return Ok(());
    };
    let already_rtl = has_rtl_style_suffix(style);
    let enc_value = row.get(encoding).map(|value| header_integer(value));
    if !already_rtl && enc_value != Some(1) {
        return Ok(());
    }
    if already_rtl && !matches!(enc_value, Some(-1 | 1)) {
        return Ok(());
    }
    let prose = project(&cue.text, "ass", &mut ass_bidi_context(doc, cue))?;
    let rtl = prose.split('\n').any(|line| {
        line.chars()
            .map(bidi_class)
            .find(|direction| matches!(direction, BidiClass::L | BidiClass::R | BidiClass::AL))
            .is_some_and(|direction| matches!(direction, BidiClass::R | BidiClass::AL))
    });
    if !rtl
        || ass_commands(&cue.text)?.iter().any(|(tag, _)| {
            matches!(
                tag.as_str(),
                "fe" | "p"
                    | "r"
                    | "k"
                    | "K"
                    | "kf"
                    | "ko"
                    | "kt"
                    | "pos"
                    | "move"
                    | "org"
                    | "clip"
                    | "iclip"
                    | "t"
            )
        })
    {
        return Ok(());
    }
    if already_rtl {
        ensure_fe_minus_one(&mut cue.text);
        return Ok(());
    }
    if let Some(selected) = selected_style {
        cue.fields.insert("style".into(), selected.clone());
        ensure_fe_minus_one(&mut cue.text);
        return Ok(());
    }
    if row.len() != doc.style_fields.len() {
        return Err(invalid("ASS style does not match its Format"));
    }
    let mut row = row.clone();
    row[encoding] = "-1".into();
    // Use libass autodirection only for dialogue with an RTL paragraph.
    let prefix = format!("{style} RTL");
    let mut selected = prefix.clone();
    for suffix in 2.. {
        row[name].clone_from(&selected);
        match doc.styles.get(&selected) {
            Some(existing) if existing != &row => selected = format!("{prefix} {suffix}"),
            Some(_) => break,
            None => {
                doc.styles.insert(selected.clone(), row);
                break;
            }
        }
    }
    cue.fields.insert("style".into(), selected.clone());
    ensure_fe_minus_one(&mut cue.text);
    *selected_style = Some(selected);
    Ok(())
}

/// Preserve libass whole-text RTL layout even if an editor like Subtitle Edit 4.0.16 resets Encoding=-1 to 1.
pub(crate) fn ensure_fe_minus_one(text: &mut String) {
    if let Some(after_open) = text.strip_prefix('{')
        && let Some(close) = after_open.find('}')
        && after_open[..close].starts_with('\\')
    {
        if after_open[..close].contains(r"\fe") {
            return;
        }
        text.insert_str(1, r"\fe-1");
    } else {
        text.insert_str(0, r"{\fe-1}");
    }
}

pub(crate) fn inherited_style_value(field: &str) -> String {
    // libass initializes native V4+ styles to zero, except for these three fields.
    match field {
        "scalex" | "scaley" => "100",
        "fontname" => "Arial",
        _ => "0",
    }
    .to_owned()
}

pub(crate) fn insert_generated_style(
    doc: &mut Document,
    name: &str,
    layout: &[String],
    row: &[String],
) {
    let missing: Vec<_> = layout
        .iter()
        .filter(|field| !doc.style_fields.contains(field))
        .cloned()
        .collect();
    if !missing.is_empty() {
        // Prepending keeps the source's last field last and preserves a custom format,
        // which enables libass's implicit ScaledBorderAndShadow setting.
        let inherited: Vec<_> = missing
            .iter()
            .map(|field| inherited_style_value(field))
            .collect();
        for existing in doc.styles.values_mut() {
            existing.splice(..0, inherited.iter().cloned());
        }
        doc.style_fields.splice(..0, missing);
    }
    let generated = doc.styles.entry(name.to_owned()).or_default();
    generated.resize_with(doc.style_fields.len(), String::new);
    for (field, value) in layout.iter().zip(row) {
        if let Some(index) = doc.style_fields.iter().position(|f| f == field) {
            generated[index].clone_from(value);
        }
    }
}

// Only reconcile widened rows from formerly identical source layouts. Other donor
// schemas must still be adapted explicitly so unrelated presentation changes stay visible.
pub(crate) fn donor_style_prefix<'a>(base: &'a Document, donor: &Document) -> Option<&'a [String]> {
    let prefix = base
        .style_fields
        .strip_suffix(donor.style_fields.as_slice())?;
    if prefix.is_empty() {
        return Some(prefix);
    }
    let original = base
        .sections
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("[V4+ Styles]"))?
        .1
        .iter()
        .find_map(|line| ass_line_start(line).strip_prefix("Format:"))?;
    (fields(original) == donor.style_fields).then_some(prefix)
}

pub fn ass_template(
    style_line: Option<&str>,
    title: &str,
    x: i64,
    y: i64,
) -> Result<Document, String> {
    let style_fields = fields(STYLE_FIELDS);
    let event_fields = fields(ASS_FIELDS);
    let (name, style) = generated_style(style_line)?;
    if x <= 0 || y <= 0 {
        return Err(invalid("ASS script resolution requires positive integers"));
    }
    let mut info = vec![
        "ScriptType: v4.00+".into(),
        format!("PlayResX: {x}"),
        format!("PlayResY: {y}"),
        "ScaledBorderAndShadow: yes".into(),
        "WrapStyle: 0".into(),
    ];
    if !title.is_empty() {
        if title.contains(['\r', '\n', '\0']) {
            return Err(invalid("ASS title must fit on one line"));
        }
        info.insert(0, format!("Title: {title}"));
    }
    let styles = IndexMap::from([(name, style)]);
    Ok(Document {
        kind: "ass".into(),
        sections: vec![
            ("[Script Info]".into(), info),
            ("[V4+ Styles]".into(), Vec::new()),
            ("[Events]".into(), Vec::new()),
        ],
        event_fields,
        style_fields,
        styles,
        ..Document::default()
    })
}

pub(crate) fn generated_style(style_line: Option<&str>) -> Result<(String, Vec<String>), String> {
    let mut style: Vec<_> = style_line
        .map_or(DEFAULT_STYLE, |s| {
            s.strip_prefix("Style:")
                .unwrap_or(s)
                .trim_start_matches([' ', '\t'])
        })
        .split(',')
        .map(str::to_owned)
        .collect();
    if style.len() != fields(STYLE_FIELDS).len()
        || style[0].trim().is_empty()
        || style.iter().any(|v| v.contains(['\r', '\n', '\0']))
    {
        return Err(invalid("ASS style must be a single V4+ Style row"));
    }
    // Generated definitions must use the same name the ASS renderer resolves
    // from their event references; meaningful non-ASCII spaces remain literal.
    let name = ass_style_name(ass_style_name(&style[0], false), true).to_owned();
    style[0] = name.clone();
    Ok((name, style))
}
pub fn ass_commands(text: &str) -> Result<Vec<(String, String)>, String> {
    markup::ass_commands(text)
}

/// True when an ASS cue is a non-dialogue sign or uses positioning, animation, or drawing tags
/// that must remain verbatim (no wrapping, punctuation shifting, or bidi stripping) in `convert`.
/// Intentionally excludes `\q` so dialogue cues carrying `{\q2}` still clean nested bidi controls.
pub fn is_ass_typeset_or_sign_for_convert(
    style_name: Option<&str>,
    text: &str,
    default_style: &str,
) -> bool {
    if style_name.is_some_and(|s| !is_persian_dialogue_style(s, default_style)) {
        return true;
    }
    let Ok(commands) = ass_commands(text) else {
        return false;
    };
    commands.iter().any(|(tag, arg)| {
        matches!(
            tag.as_str(),
            "pos" | "move" | "org" | "clip" | "iclip" | "fad" | "fade" | "t"
        ) || (tag == "p" && arg.trim() != "0")
    })
}

/// True when the effective ASS wrap mode override in `text` is `\q2` (no automatic wrapping).
pub fn has_ass_no_wrap_override(text: &str) -> bool {
    let Ok(commands) = ass_commands(text) else {
        return false;
    };
    let mut no_wrap = false;
    for (tag, arg) in commands {
        if tag == "q" {
            no_wrap = arg.trim() == "2";
        }
    }
    no_wrap
}
