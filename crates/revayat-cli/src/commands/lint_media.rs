//! Media-aware Persian lint: only inspect and rewrite readable prose outside ASS/SRT syntax.

use anyhow::Result;
use revayat_core::persian_lint::{self, NormalizedText};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Plain,
    Ass,
    Srt,
}

fn detect(path: &Path, text: &str) -> Kind {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("ass" | "ssa") => Kind::Ass,
        Some("srt") => Kind::Srt,
        _ => {
            let trimmed = text.trim_start_matches('\u{feff}');
            let head = trimmed.lines().take(20);
            if head
                .clone()
                .any(|l| l.trim().eq_ignore_ascii_case("[Script Info]"))
                || head
                    .into_iter()
                    .any(|l| l.trim().eq_ignore_ascii_case("[Events]"))
            {
                Kind::Ass
            } else {
                Kind::Plain
            }
        }
    }
}

pub(super) fn normalize(path: &Path, text: &str, digits: &str) -> Result<NormalizedText, String> {
    match detect(path, text) {
        Kind::Plain => persian_lint::normalize_str(text, digits),
        Kind::Ass => transform_ass(text, digits),
        Kind::Srt => transform_srt(text, digits),
    }
}

pub(super) fn suggestions(path: &Path, text: &str, style: bool) -> Result<Vec<Value>, String> {
    match detect(path, text) {
        Kind::Plain => persian_lint::suggestions_str(text, style),
        Kind::Ass => {
            let mut out = Vec::new();
            let mut events = false;
            let mut columns = (10usize, 9usize);
            for line in split_lines(text) {
                let body = line.trim_end_matches(['\r', '\n']);
                let trimmed = body.trim();
                if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    events = trimmed.eq_ignore_ascii_case("[Events]");
                    columns = (10, 9);
                    continue;
                }
                if !events {
                    continue;
                }
                if let Some((prefix, data)) = body.split_once(':') {
                    if prefix.trim().eq_ignore_ascii_case("Format") {
                        let names: Vec<_> = data.split(',').map(str::trim).collect();
                        if let Some(ti) = names.iter().position(|n| n.eq_ignore_ascii_case("Text"))
                        {
                            columns = (names.len(), ti);
                        }
                    } else if prefix.trim().eq_ignore_ascii_case("Dialogue")
                        && let Some((_, prose, _)) = split_ass_text(data, columns)
                    {
                        let segs = prose_segments(prose, true);
                        for (idx, seg) in segs.iter().enumerate() {
                            if let Segment::Prose(p) = seg {
                                let part = if has_inline_continuation(&segs[idx + 1..]) {
                                    p.trim_end_matches([' ', '\t'])
                                } else {
                                    p
                                };
                                if !part.trim().is_empty() {
                                    out.extend(persian_lint::suggestions_str(part, style)?);
                                }
                            }
                        }
                    }
                }
            }
            Ok(out)
        }
        Kind::Srt => {
            let mut out = Vec::new();
            for line in split_lines(text) {
                let body = line.trim_end_matches(['\r', '\n']);
                if is_srt_metadata(body) {
                    continue;
                }
                let segs = prose_segments(body, false);
                for (idx, seg) in segs.iter().enumerate() {
                    if let Segment::Prose(p) = seg {
                        let part = if has_inline_continuation(&segs[idx + 1..]) {
                            p.trim_end_matches([' ', '\t'])
                        } else {
                            p
                        };
                        if !part.trim().is_empty() {
                            out.extend(persian_lint::suggestions_str(part, style)?);
                        }
                    }
                }
            }
            Ok(out)
        }
    }
}

fn transform_ass(text: &str, digits: &str) -> Result<NormalizedText, String> {
    let mut out = String::with_capacity(text.len());
    let mut stats: BTreeMap<String, usize> = BTreeMap::new();
    let mut events = false;
    let mut columns = (10usize, 9usize);
    for line in split_lines(text) {
        let nl_len = line.len() - line.trim_end_matches(['\r', '\n']).len();
        let body = &line[..line.len() - nl_len];
        let nl = &line[line.len() - nl_len..];
        let trimmed = body.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            events = trimmed.eq_ignore_ascii_case("[Events]");
            columns = (10, 9);
            out.push_str(line);
            continue;
        }
        if events && let Some((prefix, data)) = body.split_once(':') {
            if prefix.trim().eq_ignore_ascii_case("Format") {
                let names: Vec<_> = data.split(',').map(str::trim).collect();
                if let Some(ti) = names.iter().position(|n| n.eq_ignore_ascii_case("Text")) {
                    columns = (names.len(), ti);
                }
                out.push_str(line);
                continue;
            }
            if prefix.trim().eq_ignore_ascii_case("Dialogue")
                && let Some((head, prose, tail)) = split_ass_text(data, columns)
            {
                out.push_str(prefix);
                out.push(':');
                out.push_str(head);
                lint_segments(prose, true, digits, &mut out, &mut stats)?;
                out.push_str(tail);
                out.push_str(nl);
                continue;
            }
        }
        out.push_str(line);
    }
    Ok(NormalizedText { text: out, stats })
}

fn transform_srt(text: &str, digits: &str) -> Result<NormalizedText, String> {
    let mut out = String::with_capacity(text.len());
    let mut stats: BTreeMap<String, usize> = BTreeMap::new();
    for line in split_lines(text) {
        let nl_len = line.len() - line.trim_end_matches(['\r', '\n']).len();
        let body = &line[..line.len() - nl_len];
        let nl = &line[line.len() - nl_len..];
        if is_srt_metadata(body) {
            out.push_str(line);
        } else {
            lint_segments(body, false, digits, &mut out, &mut stats)?;
            out.push_str(nl);
        }
    }
    Ok(NormalizedText { text: out, stats })
}

fn has_inline_continuation(rest: &[Segment<'_>]) -> bool {
    for seg in rest {
        match seg {
            Segment::LineBreak(_) => return false,
            Segment::Prose(p) if !p.is_empty() => return true,
            Segment::Raw(r) if *r == r"\h" => return true,
            _ => {}
        }
    }
    false
}

fn lint_segments(
    input: &str,
    ass_escapes: bool,
    digits: &str,
    out: &mut String,
    stats: &mut BTreeMap<String, usize>,
) -> Result<(), String> {
    let segs = prose_segments(input, ass_escapes);
    for (idx, seg) in segs.iter().enumerate() {
        match seg {
            Segment::Raw(raw) | Segment::LineBreak(raw) => out.push_str(raw),
            Segment::Prose(p) => {
                // PT-09: Keep word spaces immediately before inline ASS/SRT formatting tags.
                let (core, trailing) = if has_inline_continuation(&segs[idx + 1..]) {
                    let end = p.trim_end_matches([' ', '\t']).len();
                    (&p[..end], &p[end..])
                } else {
                    (*p, "")
                };
                if core.trim().is_empty() {
                    out.push_str(core);
                } else {
                    let norm = persian_lint::normalize_str(core, digits)?;
                    for (k, v) in norm.stats {
                        *stats.entry(k).or_default() += v;
                    }
                    out.push_str(&norm.text);
                }
                if !trailing.is_empty() {
                    out.push(' ');
                    if trailing.len() > 1 || trailing.contains('\t') {
                        *stats.entry("collapsed_spaces".into()).or_default() += 1;
                    }
                }
            }
        }
    }
    Ok(())
}

fn is_srt_metadata(body: &str) -> bool {
    let t = body.trim();
    t.is_empty() || t.chars().all(|c| c.is_ascii_digit()) || t.contains("-->")
}

fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        if offset >= text.len() {
            return None;
        }
        let rest = &text[offset..];
        let len = rest.find('\n').map_or(rest.len(), |i| i + 1);
        let slice = &rest[..len];
        offset += len;
        Some(slice)
    })
}

fn split_ass_text(data: &str, (count, text_col): (usize, usize)) -> Option<(&str, &str, &str)> {
    if text_col >= count {
        return None;
    }
    let mut start = 0;
    for _ in 0..text_col {
        let rel = data[start..].find(',')?;
        start += rel + 1;
    }
    let mut end = data.len();
    for _ in text_col + 1..count {
        let rel = data[start..end].rfind(',')?;
        end = start + rel;
    }
    Some((&data[..start], &data[start..end], &data[end..]))
}

enum Segment<'a> {
    Raw(&'a str),
    LineBreak(&'a str),
    Prose(&'a str),
}

fn prose_segments(input: &str, ass_escapes: bool) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut prose_start = 0;
    while i < bytes.len() {
        let mut is_break = false;
        let tag_end = if bytes[i] == b'{' {
            input[i + 1..].find('}').map(|rel| i + 1 + rel + 1)
        } else if !ass_escapes && bytes[i] == b'<' {
            input[i + 1..].find('>').map(|rel| i + 1 + rel + 1)
        } else if ass_escapes
            && bytes[i] == b'\\'
            && matches!(bytes.get(i + 1), Some(b'N' | b'n' | b'h'))
        {
            is_break = matches!(bytes.get(i + 1), Some(b'N' | b'n'));
            Some(i + 2)
        } else {
            None
        };
        if let Some(end) = tag_end {
            if prose_start < i {
                out.push(Segment::Prose(&input[prose_start..i]));
            }
            if is_break {
                out.push(Segment::LineBreak(&input[i..end]));
            } else {
                out.push(Segment::Raw(&input[i..end]));
            }
            i = end;
            prose_start = end;
        } else {
            let ch = input[i..].chars().next().expect("valid char boundary");
            i += ch.len_utf8();
        }
    }
    if prose_start < input.len() {
        out.push(Segment::Prose(&input[prose_start..]));
    }
    out
}
