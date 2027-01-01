//! Media-aware Persian lint: only inspect and rewrite readable prose outside ASS/SRT syntax.

use anyhow::Result;
use revayat_core::{
    persian_lint::{self, NormalizeOptions, NormalizedText, SuggestionOptions, rtl_punct},
    subtitle_formats::document,
};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Plain,
    Ass,
    Srt,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct MediaLintOptions<'a> {
    pub digits: &'a str,
    pub strip_kashida: bool,
    pub keep_kashida: bool,
    pub unicode_ellipsis: bool,
    pub keep_ellipsis: bool,
}

impl<'a> MediaLintOptions<'a> {
    fn resolve(self, kind: Kind, preserve_layout: bool) -> NormalizeOptions<'a> {
        let (keep_kashida, keep_ellipsis) = if preserve_layout {
            (true, true)
        } else {
            match kind {
                Kind::Plain => (self.keep_kashida, self.keep_ellipsis),
                Kind::Ass | Kind::Srt => (!self.strip_kashida, !self.unicode_ellipsis),
            }
        };
        NormalizeOptions {
            digits: self.digits,
            keep_kashida,
            keep_ellipsis,
            preserve_layout,
            // Subtitle cues run whole-cue reversed-punctuation repair across `\N` breaks.
            repair_reversed_punct: kind == Kind::Plain && !preserve_layout,
            subtitle_spoken: matches!(kind, Kind::Ass | Kind::Srt) && !preserve_layout,
        }
    }
}

#[derive(Clone, Copy)]
struct AssColumns {
    count: usize,
    style_col: Option<usize>,
    text_col: usize,
}

impl Default for AssColumns {
    fn default() -> Self {
        Self {
            count: 10,
            style_col: Some(3),
            text_col: 9,
        }
    }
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

pub(super) fn normalize(
    path: &Path,
    text: &str,
    options: &MediaLintOptions<'_>,
) -> Result<NormalizedText, String> {
    match detect(path, text) {
        Kind::Plain => {
            persian_lint::normalize_str_with_options(text, &options.resolve(Kind::Plain, false))
        }
        Kind::Ass => transform_ass(text, *options),
        Kind::Srt => transform_srt(text, *options),
    }
}

pub(super) fn suggestions(path: &Path, text: &str, style: bool) -> Result<Vec<Value>, String> {
    match detect(path, text) {
        Kind::Plain => persian_lint::suggestions_str(text, style),
        Kind::Ass => {
            let mut out = Vec::new();
            let mut cue_proses = Vec::new();
            let mut events = false;
            let mut columns = AssColumns::default();
            let opts = SuggestionOptions {
                style,
                subtitle_spoken: true,
            };
            for line in split_lines(text) {
                let body = line.trim_end_matches(['\r', '\n']);
                let trimmed = body.trim();
                if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    events = trimmed.eq_ignore_ascii_case("[Events]");
                    columns = AssColumns::default();
                    continue;
                }
                if !events {
                    continue;
                }
                if let Some((prefix, data)) = body.split_once(':') {
                    if prefix.trim().eq_ignore_ascii_case("Format") {
                        columns = parse_ass_format(data, columns);
                    } else if prefix.trim().eq_ignore_ascii_case("Dialogue")
                        && let Some((_, prose, _)) = split_ass_text(data, columns)
                    {
                        let style_name = ass_style_field(data, columns);
                        if ass_is_typeset_or_sign(style_name, prose) {
                            continue;
                        }
                        let segs = prose_segments(prose, true);
                        let mut cue_text = String::new();
                        for (idx, seg) in segs.iter().enumerate() {
                            if let Segment::Prose(p) = seg {
                                let part = if has_inline_continuation(&segs[idx + 1..]) {
                                    p.trim_end_matches([' ', '\t'])
                                } else {
                                    p
                                };
                                if !part.trim().is_empty() {
                                    out.extend(persian_lint::suggestions_str_with_options(
                                        part, opts,
                                    )?);
                                    if !cue_text.is_empty() {
                                        cue_text.push(' ');
                                    }
                                    cue_text.push_str(part.trim());
                                }
                            }
                        }
                        if !cue_text.is_empty() {
                            cue_proses.push(cue_text);
                        }
                    }
                }
            }
            collect_guillemet_suggestions(&cue_proses, &mut out);
            Ok(out)
        }
        Kind::Srt => {
            let mut out = Vec::new();
            let mut cue_proses = Vec::new();
            let mut current_cue = String::new();
            let opts = SuggestionOptions {
                style,
                subtitle_spoken: true,
            };
            for (line, metadata) in srt_metadata_lines(text) {
                let body = line.trim_end_matches(['\r', '\n']);
                if metadata {
                    if body.trim().is_empty() && !current_cue.is_empty() {
                        cue_proses.push(std::mem::take(&mut current_cue));
                    }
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
                            out.extend(persian_lint::suggestions_str_with_options(part, opts)?);
                            if !current_cue.is_empty() {
                                current_cue.push(' ');
                            }
                            current_cue.push_str(part.trim());
                        }
                    }
                }
            }
            if !current_cue.is_empty() {
                cue_proses.push(current_cue);
            }
            collect_guillemet_suggestions(&cue_proses, &mut out);
            Ok(out)
        }
    }
}

fn collect_guillemet_suggestions(cue_proses: &[String], out: &mut Vec<Value>) {
    let mut open_from_prev = false;
    for (idx, cue) in cue_proses.iter().enumerate() {
        let next_closes = cue_proses
            .get(idx + 1)
            .is_some_and(|next| rtl_punct::cue_starts_as_closing_quote(next));
        let (finding, carry) = rtl_punct::check_cue_guillemets(cue, open_from_prev, next_closes);
        if let Some(item) = finding {
            out.push(item);
        }
        open_from_prev = carry;
    }
}

fn parse_ass_format(data: &str, fallback: AssColumns) -> AssColumns {
    let names: Vec<_> = data.split(',').map(str::trim).collect();
    let Some(text_col) = names.iter().position(|n| n.eq_ignore_ascii_case("Text")) else {
        return fallback;
    };
    let style_col = names
        .iter()
        .position(|n| n.eq_ignore_ascii_case("Style"))
        .filter(|&i| i < text_col);
    AssColumns {
        count: names.len(),
        style_col,
        text_col,
    }
}

fn ass_style_field(data: &str, columns: AssColumns) -> Option<&str> {
    let style_col = columns.style_col?;
    data.split(',').nth(style_col).map(str::trim)
}

fn ass_is_typeset_or_sign(style_name: Option<&str>, prose: &str) -> bool {
    if style_name.is_some_and(|s| !document::is_persian_dialogue_style(s, "Default")) {
        return true;
    }
    let Ok(commands) = document::ass_commands(prose) else {
        return false;
    };
    commands.iter().any(|(tag, arg)| {
        matches!(
            tag.as_str(),
            "pos" | "move" | "org" | "clip" | "iclip" | "fad" | "fade" | "t" | "q"
        ) || (tag == "p" && arg.trim() != "0")
    })
}

fn transform_ass(text: &str, options: MediaLintOptions<'_>) -> Result<NormalizedText, String> {
    let mut out = String::with_capacity(text.len());
    let mut stats: BTreeMap<String, usize> = BTreeMap::new();
    let mut events = false;
    let mut columns = AssColumns::default();
    for line in split_lines(text) {
        let nl_len = line.len() - line.trim_end_matches(['\r', '\n']).len();
        let body = &line[..line.len() - nl_len];
        let nl = &line[line.len() - nl_len..];
        let trimmed = body.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            events = trimmed.eq_ignore_ascii_case("[Events]");
            columns = AssColumns::default();
            out.push_str(line);
            continue;
        }
        if events && let Some((prefix, data)) = body.split_once(':') {
            if prefix.trim().eq_ignore_ascii_case("Format") {
                columns = parse_ass_format(data, columns);
                out.push_str(line);
                continue;
            }
            if prefix.trim().eq_ignore_ascii_case("Dialogue")
                && let Some((head, prose, tail)) = split_ass_text(data, columns)
            {
                let style_name = ass_style_field(data, columns);
                let preserve_layout = ass_is_typeset_or_sign(style_name, prose);
                let norm_opts = options.resolve(Kind::Ass, preserve_layout);
                out.push_str(prefix);
                out.push(':');
                out.push_str(head);
                lint_segments(prose, true, &norm_opts, &mut out, &mut stats)?;
                out.push_str(tail);
                out.push_str(nl);
                continue;
            }
        }
        out.push_str(line);
    }
    Ok(NormalizedText { text: out, stats })
}

fn transform_srt(text: &str, options: MediaLintOptions<'_>) -> Result<NormalizedText, String> {
    let mut out = String::with_capacity(text.len());
    let mut stats: BTreeMap<String, usize> = BTreeMap::new();
    let norm_opts = options.resolve(Kind::Srt, false);
    for (line, metadata) in srt_metadata_lines(text) {
        let nl_len = line.len() - line.trim_end_matches(['\r', '\n']).len();
        let body = &line[..line.len() - nl_len];
        let nl = &line[line.len() - nl_len..];
        if metadata {
            out.push_str(line);
        } else {
            lint_segments(body, false, &norm_opts, &mut out, &mut stats)?;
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

fn is_persian_letter(ch: char) -> bool {
    matches!(ch, 'ء'..='ي' | 'ٮ'..='ە' | 'ۺ'..='ۼ' | 'ۿ')
}

fn is_raw_override(seg: Option<&Segment<'_>>) -> bool {
    matches!(seg, Some(Segment::Raw(raw)) if raw.starts_with('{'))
}

fn pair_cross_break_quotes(
    pieces: &mut [String],
    is_prose: &[bool],
    stats: &mut BTreeMap<String, usize>,
) {
    // Only pair quotes that remain unmatched after per-segment normalization.
    let mut straight_positions = Vec::new();
    let mut open_curly = Vec::new();
    let mut close_curly = Vec::new();
    for (idx, piece) in pieces.iter().enumerate() {
        if !is_prose[idx] {
            continue;
        }
        for (byte_pos, ch) in piece.char_indices() {
            match ch {
                '"' => straight_positions.push((idx, byte_pos)),
                '“' => open_curly.push((idx, byte_pos)),
                '”' => close_curly.push((idx, byte_pos)),
                _ => {}
            }
        }
    }
    let pair = if straight_positions.len() == 2 && straight_positions[0].0 < straight_positions[1].0
    {
        Some((straight_positions[0], straight_positions[1]))
    } else if open_curly.len() == 1 && close_curly.len() == 1 && open_curly[0].0 < close_curly[0].0
    {
        Some((open_curly[0], close_curly[0]))
    } else {
        None
    };
    let Some(((s1, p1), (s2, p2))) = pair else {
        return;
    };
    let mut inner = String::new();
    for (idx, piece) in pieces.iter().enumerate().take(s2 + 1).skip(s1) {
        if !is_prose[idx] {
            continue;
        }
        let start = if idx == s1 {
            p1 + piece[p1..].chars().next().map_or(0, char::len_utf8)
        } else {
            0
        };
        let end = if idx == s2 { p2 } else { piece.len() };
        inner.push_str(&piece[start..end]);
    }
    let fa = inner.chars().filter(|&c| is_persian_letter(c)).count();
    let en = inner.bytes().filter(u8::is_ascii_alphabetic).count();
    if fa <= en {
        return;
    }
    let open_len = pieces[s1][p1..].chars().next().map_or(1, char::len_utf8);
    pieces[s1].replace_range(p1..p1 + open_len, "«");
    let close_len = pieces[s2][p2..].chars().next().map_or(1, char::len_utf8);
    pieces[s2].replace_range(p2..p2 + close_len, "»");
    *stats.entry("quotes_to_guillemets".into()).or_default() += 1;
}

fn lint_segments(
    input: &str,
    ass_escapes: bool,
    options: &NormalizeOptions<'_>,
    out: &mut String,
    stats: &mut BTreeMap<String, usize>,
) -> Result<(), String> {
    let segs = prose_segments(input, ass_escapes);
    let mut pieces = Vec::with_capacity(segs.len());
    let mut is_prose = Vec::with_capacity(segs.len());
    let mut starts_line = Vec::with_capacity(segs.len());
    let mut at_line_start = true;
    for (idx, seg) in segs.iter().enumerate() {
        match seg {
            Segment::LineBreak(raw) => {
                pieces.push((*raw).to_owned());
                is_prose.push(false);
                starts_line.push(false);
                at_line_start = true;
            }
            Segment::Raw(raw) => {
                pieces.push((*raw).to_owned());
                is_prose.push(false);
                starts_line.push(false);
                if *raw == r"\h" {
                    at_line_start = false;
                }
            }
            Segment::Prose(p) => {
                let mut current = *p;
                let after_break = idx > 0 && matches!(segs[idx - 1], Segment::LineBreak(_));
                if !options.preserve_layout && after_break {
                    let trimmed = current.trim_start_matches([' ', '\t']);
                    if trimmed.len() != current.len() {
                        *stats.entry("leading_space_after_break".into()).or_default() += 1;
                        current = trimmed;
                    }
                }
                // PT-09: Keep word spaces immediately before inline ASS/SRT formatting tags.
                let (core, trailing) =
                    if !options.preserve_layout && has_inline_continuation(&segs[idx + 1..]) {
                        let end = current.trim_end_matches([' ', '\t']).len();
                        (&current[..end], &current[end..])
                    } else {
                        (current, "")
                    };
                let mut rendered = String::new();
                if core.trim().is_empty() {
                    rendered.push_str(core);
                } else {
                    // Protect inline ASS color-tag ligature joiners (`ـ`) even when stripping kashida.
                    let lead_k = if ass_escapes
                        && !options.keep_kashida
                        && idx > 0
                        && is_raw_override(segs.get(idx - 1))
                    {
                        let t = core.trim_start_matches('ـ');
                        (&core[..core.len() - t.len()], t)
                    } else {
                        ("", core)
                    };
                    let (mid, trail_k) = if ass_escapes
                        && !options.keep_kashida
                        && is_raw_override(segs.get(idx + 1))
                    {
                        let t = lead_k.1.trim_end_matches('ـ');
                        (t, &lead_k.1[t.len()..])
                    } else {
                        (lead_k.1, "")
                    };
                    rendered.push_str(lead_k.0);
                    if !mid.is_empty() {
                        let norm = persian_lint::normalize_str_with_options(mid, options)?;
                        for (k, v) in norm.stats {
                            *stats.entry(k).or_default() += v;
                        }
                        rendered.push_str(&norm.text);
                    }
                    rendered.push_str(trail_k);
                }
                if !trailing.is_empty() {
                    rendered.push(' ');
                    if trailing.len() > 1 || trailing.contains('\t') {
                        *stats.entry("collapsed_spaces".into()).or_default() += 1;
                    }
                }
                pieces.push(rendered);
                is_prose.push(true);
                starts_line.push(at_line_start);
                if !core.trim().is_empty() {
                    at_line_start = false;
                }
            }
        }
    }
    if !options.preserve_layout {
        pair_cross_break_quotes(&mut pieces, &is_prose, stats);
        let punct_fixes =
            rtl_punct::repair_cue_reversed_punct(&mut pieces, &is_prose, &starts_line);
        if punct_fixes > 0 {
            *stats.entry("reversed_rtl_punct".into()).or_default() += punct_fixes;
        }
    }
    for piece in pieces {
        out.push_str(&piece);
    }
    Ok(())
}

fn srt_metadata_lines(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut in_cue = false;
    split_lines(text).map(move |line| {
        let body = line.trim();
        let metadata = if body.is_empty() {
            in_cue = false;
            true
        } else if let Some((start, end)) = body.split_once("-->") {
            // A literal arrow inside cue text is not a timestamp. Keep the
            // conservative metadata behavior before a recognised timing row,
            // and preserve stray timing-like rows even without a separator.
            let timestamp_like = |part: &str| {
                let part = part.trim();
                part.matches(':').count() == 2
                    && part.contains(',')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b':' || b == b',')
            };
            let start_like = timestamp_like(start);
            let end_like = timestamp_like(end);
            if start_like && end_like {
                in_cue = true;
            }
            start_like || end_like || !in_cue
        } else {
            body.chars().all(|c| c.is_ascii_digit())
        };
        (line, metadata)
    })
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

fn split_ass_text(data: &str, columns: AssColumns) -> Option<(&str, &str, &str)> {
    if columns.text_col >= columns.count {
        return None;
    }
    let mut start = 0;
    for _ in 0..columns.text_col {
        let rel = data[start..].find(',')?;
        start += rel + 1;
    }
    let mut end = data.len();
    for _ in columns.text_col + 1..columns.count {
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
