use skrifa::GlyphId;
use skrifa::charmap::Charmap;
use skrifa::raw::{FontRef, ReadError, TableProvider, types::Version16Dot16};
use std::collections::BTreeSet;

/// Vertical metrics from OpenType `head` and `hhea`, in raw font units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FontMetrics {
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
}

fn validated_font(data: &[u8], face_index: u32) -> Result<(FontRef<'_>, FontMetrics), ReadError> {
    let face = FontRef::from_index(data, face_index)?;
    // Reading the directory alone does not validate the required font tables.
    let head = face.head()?;
    let hhea = face.hhea()?;
    let maxp = face.maxp()?;
    let units_per_em = head.units_per_em();
    if !(16..=16384).contains(&units_per_em) || !matches!(head.index_to_loc_format(), 0 | 1) {
        return Err(ReadError::MalformedData("Invalid head table"));
    }
    if maxp.num_glyphs() == 0
        || !matches!(
            maxp.version(),
            Version16Dot16::VERSION_0_5 | Version16Dot16::VERSION_1_0
        )
    {
        return Err(ReadError::MalformedData("Invalid maxp table"));
    }
    let metrics = FontMetrics {
        units_per_em,
        ascender: hhea.ascender().to_i16(),
        descender: hhea.descender().to_i16(),
        line_gap: hhea.line_gap().to_i16(),
    };
    Ok((face, metrics))
}

pub fn font_metrics(data: &[u8], face_index: u32) -> Result<FontMetrics, ReadError> {
    validated_font(data, face_index).map(|(_, metrics)| metrics)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PersianGlyphReport {
    pub valid_face: bool,
    pub missing_codepoints: Vec<char>,
}

/// Check cmap coverage only; render and inspect the subtitle to verify shaping.
pub fn check_persian_glyphs(data: &[u8], face_index: u32) -> Result<PersianGlyphReport, ReadError> {
    const PERSIAN: &str = "آابپتثجچحخدذرزژسشصضطظعغفقکگلمنوهی۰۱۲۳۴۵۶۷۸۹«»،؟";
    let (face, _) = validated_font(data, face_index)?;
    let charmap = Charmap::new(&face);
    let missing_codepoints = PERSIAN
        .chars()
        .filter(|&ch| charmap.map(ch).is_none_or(|glyph| glyph == GlyphId::NOTDEF))
        .collect();
    Ok(PersianGlyphReport {
        valid_face: true,
        missing_codepoints,
    })
}

use super::{Regex, python_space};

struct StartTag<'a> {
    name: &'a str,
    values: Vec<(&'a str, &'a str)>,
    end: usize,
    self_closing: bool,
}

fn html_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn scan_start_tag(input: &str) -> Option<StartTag<'_>> {
    let bytes = input.as_bytes();
    if !bytes.first()?.is_ascii_alphabetic() {
        return None;
    }
    let mut pos = 1;
    while bytes
        .get(pos)
        .is_some_and(|&b| !html_space(b) && !b"/>".contains(&b))
    {
        pos += 1;
    }
    let name = &input[..pos];
    let mut values = Vec::new();
    loop {
        let self_closing = loop {
            match *bytes.get(pos)? {
                b'>' => break Some(false),
                b'/' if bytes.get(pos + 1) == Some(&b'>') => break Some(true),
                b if html_space(b) || b == b'/' => pos += 1,
                _ => break None,
            }
        };
        if let Some(self_closing) = self_closing {
            return Some(StartTag {
                name,
                values,
                end: pos + 1 + usize::from(self_closing),
                self_closing,
            });
        }
        if !html_space(bytes[pos - 1]) && !b"/'\"".contains(&bytes[pos - 1]) {
            return None;
        }
        let start = pos;
        pos += 1;
        while bytes
            .get(pos)
            .is_some_and(|&b| !html_space(b) && !b"/=>".contains(&b))
        {
            pos += 1;
        }
        let key = &input[start..pos];
        let delimiter = pos;
        while bytes.get(pos).copied().is_some_and(html_space) {
            pos += 1;
        }
        if bytes.get(pos) != Some(&b'=') {
            continue;
        }
        let mut value = pos + 1;
        while bytes.get(value).copied().is_some_and(html_space) {
            value += 1;
        }
        if let Some(quote @ (b'\'' | b'"')) = bytes.get(value).copied() {
            // A missing closing quote can scan the remainder only once per quote kind.
            if let Some(close) = bytes[value + 1..].iter().position(|&b| b == quote) {
                let end = value + 1 + close;
                values.push((key, &input[value + 1..end]));
                pos = end + 1;
            } else if delimiter < pos {
                // A separated equals sign can start its own attribute.
                pos += 1;
            } else {
                return None;
            }
        } else {
            let mut end = value;
            while bytes.get(end).is_some_and(|&b| !html_space(b) && b != b'>') {
                end += 1;
            }
            values.push((key, &input[value..end]));
            pos = end;
        }
    }
}

fn numeric_reference(digits: &str, radix: u32) -> Result<Option<char>, String> {
    if radix == 10 && digits.len() > 4300 {
        return Err(
            "ValueError: HTML numeric character reference exceeds the 4300-digit limit".into(),
        );
    }
    let code = u32::from_str_radix(digits.trim_start_matches('0'), radix).unwrap_or(
        if digits.bytes().all(|c| c == b'0') {
            0
        } else {
            u32::MAX
        },
    );
    Ok(match code {
        0 => Some('\u{fffd}'),
        0x80..=0x9f => {
            const C1: [char; 32] = [
                '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}',
                '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}',
                '\u{17d}', '\u{8f}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
                '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}',
                '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
            ];
            Some(C1[(code - 0x80) as usize])
        }
        1..=8 | 11 | 14..=31 | 127 | 0xfdd0..=0xfdef => None,
        0..=0x10ffff if code & 0xffff >= 0xfffe => None,
        _ => Some(char::from_u32(code).unwrap_or('\u{fffd}')),
    })
}

fn named_reference(body: &str) -> Option<&'static str> {
    // WHATWG legacy names recognized without a semicolon in an attribute.
    const LEGACY: &str = " AElig AMP Aacute Acirc Agrave Aring Atilde Auml COPY Ccedil ETH Eacute Ecirc Egrave Euml GT Iacute Icirc Igrave Iuml LT Ntilde Oacute Ocirc Ograve Oslash Otilde Ouml QUOT REG THORN Uacute Ucirc Ugrave Uuml Yacute aacute acirc acute aelig agrave amp aring atilde auml brvbar ccedil cedil cent copy curren deg divide eacute ecirc egrave eth euml frac12 frac14 frac34 gt iacute icirc iexcl igrave iquest iuml laquo lt macr micro middot nbsp not ntilde oacute ocirc ograve ordf ordm oslash otilde ouml para plusmn pound quot raquo reg sect shy sup1 sup2 sup3 szlig thorn times uacute ucirc ugrave uml uuml yacute yen yuml ";
    let name = if let Some(name) = body.strip_suffix(';') {
        name
    } else if LEGACY.split_ascii_whitespace().any(|name| name == body) {
        body
    } else {
        return None;
    };
    let table = &html_escape::NAMED_ENTITIES;
    let i = table
        .binary_search_by(|&(key, _)| key.cmp(name.as_bytes()))
        .ok()?;
    Some(table[i].1)
}

fn attribute_value(value: &str, legacy_attributes: bool) -> Result<String, String> {
    let refs = pattern!(
        Regex,
        r"&(?:#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]*)[;=]?"
    );
    let mut output = String::with_capacity(value.len());
    let mut cursor = 0;
    for reference in refs.find_iter(value) {
        output.push_str(&value[cursor..reference.start()]);
        cursor = reference.end();
        let body = &reference.as_str()[1..];
        if let Some(numeric) = body.strip_prefix('#') {
            let bare = numeric.trim_end_matches([';', '=']);
            let (digits, radix) = bare
                .strip_prefix(['x', 'X'])
                .map_or((bare, 10), |hex| (hex, 16));
            output.extend(numeric_reference(digits, radix)?);
            if body.ends_with('=') {
                output.push('=');
            }
        } else if let Some(decoded) = named_reference(body) {
            output.push_str(decoded);
        } else if legacy_attributes {
            // Earlier supported Python interpreters use html.unescape here,
            // which also accepts the longest legacy name prefix before '=' or
            // alphanumeric suffixes. New HTMLParser versions preserve those.
            if let Some((prefix, decoded)) = (2..body.len())
                .rev()
                .find_map(|length| named_reference(&body[..length]).map(|value| (length, value)))
            {
                output.push_str(decoded);
                output.push_str(&body[prefix..]);
            } else {
                output.push_str(reference.as_str());
            }
        } else {
            output.push_str(reference.as_str());
        }
    }
    output.push_str(&value[cursor..]);
    Ok(output)
}

fn char_ref(input: &str) -> Option<usize> {
    let numeric = pattern!(Regex, r"\A&#(?:[0-9]+[^0-9]|[xX][0-9a-fA-F]+[^0-9a-fA-F])");
    let named = pattern!(Regex, r"\A&[a-zA-Z][-.a-zA-Z0-9]*[^a-zA-Z0-9]");
    if let Some(m) = numeric.find(input).or_else(|| named.find(input)) {
        return Some(if m.as_str().ends_with(';') {
            m.end()
        } else {
            m.end() - m.as_str().chars().next_back()?.len_utf8()
        });
    }
    let incomplete = pattern!(Regex, r"\A&(?:[a-zA-Z]|#(?:[0-9]|[xX][0-9a-fA-F]))");
    if incomplete.is_match(input)
        || input.chars().take(4).count() <= if input.starts_with("&#") { 3 } else { 1 }
    {
        None
    } else {
        Some(if input.starts_with("&#") { 2 } else { 1 })
    }
}

pub(super) fn names(mut input: &str, legacy_attributes: bool) -> Result<BTreeSet<String>, String> {
    let comment_close = pattern!(Regex, "--!?>");
    let mut names = BTreeSet::new();
    let mut raw = None::<String>;
    while !input.is_empty() {
        let interesting = |other: &str| {
            if let Some(raw) = &raw {
                if other.starts_with('&') {
                    return matches!(raw.as_str(), "textarea" | "title");
                }
                other.strip_prefix("</").is_some_and(|tail| {
                    tail.get(..raw.len())
                        .is_some_and(|n| n.eq_ignore_ascii_case(raw))
                        && tail
                            .as_bytes()
                            .get(raw.len())
                            .is_some_and(|b| b"\t\n\r\x0c />".contains(b))
                })
            } else {
                true
            }
        };
        let Some(start) = input
            .match_indices(['<', '&'])
            .map(|(i, _)| i)
            .find(|&i| interesting(&input[i..]))
        else {
            break;
        };
        input = &input[start..];
        let skip = if input.starts_with('&') {
            char_ref(input)
        } else if let Some(comment) = input.strip_prefix("<!--") {
            if comment.starts_with('>') {
                Some(5)
            } else if comment.starts_with("->") {
                Some(6)
            } else {
                comment_close.find(comment).map(|m| m.end() + 4)
            }
        } else if let Some(cdata) = input.strip_prefix("<![CDATA[") {
            cdata.find("]]>").map(|i| i + 12)
        } else if input.starts_with("<!") || input.starts_with("<?") {
            input.find('>').map(|i| i + 1)
        } else if let Some(tail) = input.strip_prefix("</") {
            if tail.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
                scan_start_tag(tail).map(|tag| {
                    raw = None;
                    tag.end + 2
                })
            } else {
                tail.find('>').map(|i| i + 3)
            }
        } else if input.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic) {
            let Some(tag) = scan_start_tag(&input[1..]) else {
                break;
            };
            for (key, raw_value) in tag.values {
                let decoded = attribute_value(raw_value, legacy_attributes)?;
                if tag.name.eq_ignore_ascii_case("font") && key.eq_ignore_ascii_case("face") {
                    let face = decoded.trim_matches(python_space);
                    if !face.is_empty() {
                        names.insert(face.to_owned());
                    }
                }
            }
            if !tag.self_closing {
                let name = tag.name.to_ascii_lowercase();
                match name.as_str() {
                    "plaintext" => break,
                    "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "textarea"
                    | "title" => raw = Some(name),
                    _ => (),
                }
            }
            Some(tag.end + 1)
        } else {
            Some(1)
        };
        let Some(skip) = skip else {
            break;
        };
        input = &input[skip..];
    }
    Ok(names)
}
