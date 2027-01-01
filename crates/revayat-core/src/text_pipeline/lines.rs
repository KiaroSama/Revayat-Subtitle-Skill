use crate::markup::bidi::{PDI, RTL_ISOLATE, has_outer_rtl_isolate, wrapper_fits};
use crate::markup::bidi_prose::{AssContext, project};
use std::collections::HashSet;
use unicode_bidi::{BidiClass, bidi_class};

use super::drawing_mode;
use super::tokens;
use super::{BIDI, PDF, RLE, Regex, WORD, ZWNJ, py_space, srt_break, srt_tag_fits};

const WRAP_PUNCT: &str = "،.؟?!؛:…";
const EDGE_MARKS: &str = "\u{200f}\u{200e}\u{061c}";

fn trim_edge_marks(head: &mut String, leading: bool) {
    if leading {
        let end = head.len() - head.trim_start_matches(|c| EDGE_MARKS.contains(c)).len();
        head.drain(..end);
    } else {
        let end = head.trim_end_matches(py_space).len();
        let start = head[..end]
            .trim_end_matches(|c| EDGE_MARKS.contains(c))
            .len();
        head.drain(start..end);
    }
}

fn repair_leading_punctuation(
    parts: &mut [String],
    first: usize,
    last: usize,
    move_ellipses: bool,
) {
    let start = parts[first].trim_start_matches(|c| py_space(c) || BIDI.contains(c));
    let prefix = [
        "...", "?!", "!?", "؟!", "!؟", "!!", "؟؟", "__", "--", "_", "—", "–", ".", "،", "؛", ":",
        "!", "؟", "?", "…",
    ]
    .into_iter()
    .find(|prefix| {
        start
            .strip_prefix(prefix)
            .is_some_and(|body| body.chars().next().is_some_and(super::prose::arabic_letter))
    });
    let Some(prefix) = prefix else { return };
    let is_cutoff_dash = matches!(prefix, "__" | "--" | "_" | "—" | "–");
    if !move_ellipses && (matches!(prefix, "..." | "…") || is_cutoff_dash) {
        return;
    }
    let tail = parts[last].trim_end_matches(|c| py_space(c) || BIDI.contains(c));
    if matches!(prefix, "..." | "…") && (tail.ends_with("...") || tail.ends_with('…')) {
        return;
    }
    if is_cutoff_dash && tail.ends_with(['_', '—', '–', '-']) {
        return;
    }
    let offset = parts[first].len() - start.len();
    if prefix == "!" && tail.ends_with('؟') {
        let end = tail.len() - if first == last { prefix.len() } else { 0 };
        parts[first].drain(offset..offset + prefix.len());
        parts[last].insert(end, '!');
        return;
    }
    if prefix == "؟" && tail.ends_with('!') {
        let bang_len = '!'.len_utf8();
        let end = tail.len() - bang_len - if first == last { prefix.len() } else { 0 };
        parts[first].drain(offset..offset + prefix.len());
        parts[last].insert(end, '؟');
        return;
    }
    if prefix == "." && tail.ends_with(['.', '؟', '!']) {
        parts[first].drain(offset..offset + prefix.len());
        return;
    }
    if tail.ends_with(|c| WRAP_PUNCT.contains(c)) {
        return;
    }
    let end = tail.len() - if first == last { prefix.len() } else { 0 };
    parts[first].drain(offset..offset + prefix.len());
    parts[last].insert_str(end, prefix);
}

type Token<'a> = (&'a str, bool);
type Line<'a> = Vec<Token<'a>>;

fn lines<'a>(
    text: &'a str,
    kind: &str,
    mut context: AssContext,
) -> Result<(Vec<Line<'a>>, Vec<&'a str>), String> {
    let mut lines = Vec::new();
    let mut line = Vec::new();
    let mut breaks = Vec::new();
    let mut drawing = false;
    let newlines = if kind == "ass" {
        pattern!(Regex, r"\\[Nn]|\r\n|\n|\r")
    } else {
        pattern!(Regex, r"\r\n|\n|\r")
    };
    for (prose, tag) in tokens::segments(text, kind)? {
        let mut start = 0;
        for m in newlines.find_iter(prose) {
            if m.as_str() == r"\n" && (drawing || !context.soft_break_is_newline()) {
                continue;
            }
            if m.start() > start {
                line.push((&prose[start..m.start()], !drawing));
            }
            lines.push(std::mem::take(&mut line));
            breaks.push(m.as_str());
            start = m.end();
        }
        if start < prose.len() {
            line.push((&prose[start..], !drawing));
        }
        if tag.is_empty() {
            continue;
        }
        if kind == "ass" && tag.starts_with('{') {
            context.tag(tag)?;
            drawing = drawing_mode(tag, drawing)?;
        }
        if kind == "srt" && srt_break(tag) && srt_tag_fits(tag) {
            breaks.push(tag);
            lines.push(std::mem::take(&mut line));
        } else {
            line.push((tag, false));
        }
    }
    lines.push(line);
    Ok((lines, breaks))
}

fn visible(line: &[Token<'_>], kind: &str) -> String {
    let text: String = line
        .iter()
        .filter(|(_, show)| *show)
        .flat_map(|(part, _)| part.chars())
        .filter(|&c| c != ZWNJ && !BIDI.contains(c))
        .collect();
    if kind == "ass" {
        text.replace(r"\n", " ")
            .replace(r"\h", " ")
            .replace(r"\{", "{")
            .replace(r"\}", "}")
    } else {
        text
    }
}

fn original(line: &[Token<'_>]) -> String {
    line.iter().map(|(part, _)| *part).collect()
}

fn speaker_dash(c: char) -> bool {
    matches!(c, '-' | '\u{2013}' | '\u{2014}')
}

fn trailing_speaker_dash(parts: &[String], line: &[Token<'_>]) -> Option<(usize, char)> {
    let mut prose = parts
        .iter()
        .zip(line)
        .enumerate()
        .filter(|&(_, (part, (_, show)))| *show && !part.trim_matches(py_space).is_empty());
    let (index, (body, _)) = prose.next()?;
    // Keep a dash in its original style run when a line switches styling.
    if prose.next().is_some() {
        return None;
    }
    let body = body.trim_matches(py_space);
    let dash = body.chars().next_back()?;
    if !speaker_dash(dash)
        || body.starts_with(speaker_dash)
        || !body.strip_suffix(dash)?.ends_with(' ')
        || !body
            .chars()
            .find(|c| c.is_alphabetic())
            .is_some_and(super::prose::arabic_letter)
    {
        return None;
    }
    Some((index, dash))
}

fn repair_ltr_continuation_ellipses(parts: &mut [String], first: usize, last: usize) -> bool {
    let start = parts[first].trim_start_matches(|c| py_space(c) || BIDI.contains(c));
    let tail = parts[last].trim_end_matches(|c| py_space(c) || BIDI.contains(c));
    if start.starts_with("...") || start.starts_with('…') {
        return false;
    }
    let ell = if tail.ends_with("...") {
        "..."
    } else if tail.ends_with('…') {
        "…"
    } else {
        return false;
    };
    let start_offset = parts[first].len() - start.len();
    let tail_before_ell = &tail[..tail.len() - ell.len()];
    // Case 1: `.جمله...`, `!جمله...`, `؟جمله...`, `،جمله...`, `؛جمله...`, `:جمله...` -> `...جمله.`
    let lead_punct = ["؟!", "!؟", "!!", "؟؟", ".", "!", "؟", "?", "،", "؛", ":"]
        .into_iter()
        .find(|prefix| {
            start
                .strip_prefix(prefix)
                .is_some_and(|body| body.chars().next().is_some_and(super::prose::arabic_letter))
        });
    if let Some(punct) = lead_punct {
        let ell_owned = ell.to_owned();
        if first == last {
            let body = &tail_before_ell[start_offset + punct.len()..];
            let rebuilt = format!("{ell_owned}{body}{punct}");
            let tail_len = tail.len();
            parts[first].replace_range(start_offset..tail_len, &rebuilt);
        } else {
            parts[last].drain(tail_before_ell.len()..tail.len());
            parts[first].drain(start_offset..start_offset + punct.len());
            parts[first].insert_str(start_offset, &ell_owned);
            let insert_at = parts[last].trim_end_matches(py_space).len();
            parts[last].insert_str(insert_at, punct);
        }
        return true;
    }
    // Case 2: `جمله؟...` or `جمله!...` -> `...جمله؟` or `...جمله!`
    if tail_before_ell.ends_with(['؟', '!'])
        && tail_before_ell.chars().any(super::prose::arabic_letter)
    {
        let ell_owned = ell.to_owned();
        parts[last].drain(tail_before_ell.len()..tail.len());
        parts[first].insert_str(start_offset, &ell_owned);
        return true;
    }
    false
}

fn line_has_rtl_marker(line: &Line<'_>) -> bool {
    line.iter()
        .any(|(part, show)| *show && part.contains(['\u{202b}', '\u{2067}', '\u{200f}']))
}

pub(super) fn editor_safe(
    text: String,
    kind: &str,
    direction: &str,
    context: AssContext,
    repair_persian: bool,
) -> Result<String, String> {
    if !matches!(direction, "rtl" | "ltr") {
        return Err("ValueError: Paragraph direction must be ltr or rtl".into());
    }
    let (original_lines, breaks) = lines(&text, kind, context)?;
    let cue_already_rtl = kind == "ass" && text.contains(r"\fe-1");
    let line_rtl_authored: Vec<bool> = original_lines
        .iter()
        .map(|line| cue_already_rtl || line_has_rtl_marker(line))
        .collect();
    let mut prepared: Vec<Vec<String>> = original_lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|(part, show)| {
                    if !show {
                        return Ok((*part).into());
                    }
                    let part = if repair_persian {
                        super::prose::repair_persian_prose(part)?
                    } else {
                        std::borrow::Cow::Borrowed(*part)
                    };
                    let part = if direction == "rtl" {
                        let (c, _) =
                            crate::persian_lint::spoken::normalize_clitics_and_indefinite(&part);
                        let (s, _) = crate::persian_lint::spoken::normalize_subtitle_spoken(&c);
                        std::borrow::Cow::Owned(s)
                    } else {
                        part
                    };
                    Ok(part.chars().filter(|&c| !BIDI.contains(c)).collect())
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .collect::<Result<_, _>>()?;
    let speaker_dashes = match (direction, prepared.as_slice(), original_lines.as_slice()) {
        ("rtl", [left, right], [left_line, right_line]) => {
            trailing_speaker_dash(left, left_line).zip(trailing_speaker_dash(right, right_line))
        }
        _ => None,
    };
    let mut output = String::with_capacity(text.len());
    for (i, (line, parts)) in original_lines.iter().zip(&mut prepared).enumerate() {
        let speaker_dash = speaker_dashes.map(|(left, right)| if i == 0 { left } else { right });
        if let Some((index, dash)) = speaker_dash {
            let body = &mut parts[index];
            let end = body.trim_end_matches(py_space).len();
            let begin = body[..end - dash.len_utf8()].trim_end_matches(' ').len();
            body.drain(begin..end);
        }
        if direction == "rtl" {
            for (j, (_, show)) in line.iter().enumerate() {
                if *show {
                    crate::persian_lint::rtl_punct::repair_guillemet_leading_punct(&mut parts[j]);
                }
            }
            let mut indices = line.iter().enumerate().filter_map(|(j, (_, show))| {
                (*show && !parts[j].trim_matches(py_space).is_empty()).then_some(j)
            });
            if let Some(first) = indices.next() {
                let last = indices.next_back().unwrap_or(first);
                if line_rtl_authored.get(i).copied().unwrap_or(false) {
                    repair_leading_punctuation(parts, first, last, false);
                } else if !repair_ltr_continuation_ellipses(parts, first, last) {
                    repair_leading_punctuation(parts, first, last, true);
                }
            }
        }
        if let Some((index, dash)) = speaker_dash {
            let body = &mut parts[index];
            let at = body.len() - body.trim_start_matches(py_space).len();
            body.insert(at, ' ');
            body.insert(at, dash);
        }
        for part in parts {
            output.push_str(part);
        }
        if let Some(delimiter) = breaks.get(i) {
            output.push_str(delimiter);
        }
    }
    if text != output {
        let (cleaned_lines, cleaned_breaks) = lines(&output, kind, context)?;
        let opaque = |all: Vec<Line<'_>>| {
            all.into_iter()
                .flatten()
                .filter(|&(_, show)| !show)
                .map(|(part, _)| part.to_owned())
                .collect::<Vec<_>>()
        };
        let escapes = pattern!(Regex, r"\\[Nnh{}]");
        let changed_escapes = kind == "ass"
            && !escapes
                .find_iter(&text)
                .map(|m| m.as_str())
                .eq(escapes.find_iter(&output).map(|m| m.as_str()));
        // Deleting a control must not make formerly literal syntax executable.
        if breaks != cleaned_breaks
            || opaque(original_lines) != opaque(cleaned_lines)
            || changed_escapes
        {
            return Err(
                "ValueError: Removing directional controls would change subtitle markup".into(),
            );
        }
    }
    Ok(output)
}

fn wrap_group(lines: &[Line<'_>], width: usize, limit: usize, kind: &str) -> String {
    let mut merged = Vec::new();
    for line in lines {
        if !line.is_empty() && !merged.is_empty() {
            merged.push((" ", true));
        }
        merged.extend_from_slice(line);
    }
    let raw = original(&merged);
    let visible_chars: Vec<_> = visible(&merged, kind).chars().collect();
    let total = visible_chars.len();
    if total <= width || limit <= 1 {
        return raw;
    }
    let spaces = pattern!(Regex, r" +");
    let boundary = pattern!(Regex, format!(r"(?:،|(?:\A|[^{WORD}])(?:و|که|اما|ولی))\z"));
    let (mut offset, mut before, mut tail) = (0, 0, String::new());
    let mut candidates = Vec::new();
    let extend = |chunk: &str, tail: &mut String| {
        let chunk = visible(&[(chunk, true)], kind);
        tail.push_str(&chunk);
        if let Some((start, _)) = tail.char_indices().rev().nth(4) {
            tail.drain(..start);
        }
        chunk.chars().count()
    };
    for (part, show) in merged {
        if show {
            let mut cursor = 0;
            for space in spaces.find_iter(part) {
                before += extend(&part[cursor..space.start()], &mut tail);
                let space_len = space.len();
                if before > 0
                    && before < total.saturating_sub(space_len)
                    && !visible_chars
                        .get(before + space_len)
                        .is_some_and(|c| WRAP_PUNCT.contains(*c))
                {
                    candidates.push((
                        offset + space.start(),
                        offset + space.end(),
                        before,
                        boundary.is_match(&tail),
                    ));
                }
                before += space_len;
                tail.clear();
                tail.push(' ');
                cursor = space.end();
            }
            before += extend(&part[cursor..], &mut tail);
        }
        offset += part.len();
    }
    let mut count = limit.min((total / (width + 1) + 1).max(2));
    let (mut start, mut consumed) = (0, 0);
    let mut output = String::new();
    let delimiter = if kind == "ass" { r"\N" } else { "\n" };
    while count > 1 {
        let remaining = (total as i128) - (consumed as i128);
        let target = (remaining - 1) as f64 / count as f64;
        let score = |(left, right, at, pause): (usize, usize, usize, bool)| {
            let size = (at as i128) - (consumed as i128);
            let overflow = (size - width as i128)
                .max(
                    remaining
                        - size
                        - (right - left) as i128
                        - (width as i128) * ((count - 1) as i128)
                        - (count - 2) as i128,
                )
                .max(0);
            (
                overflow,
                (size as f64 - target).abs() - if pause { 2.0 } else { 0.0 },
                left,
            )
        };
        let Some(&(left, right, at, _)) = candidates.iter().min_by(|&&a, &&b| {
            let (overflow_a, delta_a, left_a) = score(a);
            let (overflow_b, delta_b, left_b) = score(b);
            overflow_a
                .cmp(&overflow_b)
                .then_with(|| delta_a.total_cmp(&delta_b))
                .then(left_a.cmp(&left_b))
        }) else {
            break;
        };
        output.push_str(&raw[start..left]);
        output.push_str(delimiter);
        start = right;
        consumed = at + right - left;
        candidates.retain(|candidate| candidate.0 > right);
        count -= 1;
    }
    output.push_str(&raw[start..]);
    output
}

pub(super) fn wrap(text: String, width: i64, limit: i64, kind: &str) -> Result<String, String> {
    wrap_with_context(text, width, limit, kind, AssContext::default())
}

pub(super) fn wrap_with_context(
    text: String,
    width: i64,
    limit: i64,
    kind: &str,
    context: AssContext,
) -> Result<String, String> {
    if width < 1 || limit < 1 {
        return Err("ValueError: Line wrapping requires positive max_chars and max_lines".into());
    }
    let width = usize::try_from(width).unwrap_or(usize::MAX);
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if kind == "ass" {
        let mut drawing = false;
        for (prose, tag) in tokens::segments(&text, kind)? {
            if drawing && !prose.is_empty() {
                return Ok(text);
            }
            drawing = drawing_mode(tag, drawing)?;
        }
    }
    let (lines, breaks) = lines(&text, kind, context)?;
    let visible: Vec<_> = lines
        .iter()
        .map(|line| visible(line, kind).trim_matches(py_space).to_owned())
        .collect();
    let lengths: Vec<_> = visible.iter().map(|line| line.chars().count()).collect();
    if lengths.iter().all(|&len| len <= width) {
        return Ok(text);
    }
    let starts: Vec<_> = std::iter::once(0)
        .chain(visible.iter().enumerate().skip(1).filter_map(|(i, line)| {
            (breaks[i - 1] == r"\n"
                || line
                    .strip_prefix(speaker_dash)
                    .is_some_and(|rest| rest.starts_with(' ')))
            .then_some(i)
        }))
        .chain(std::iter::once(lines.len()))
        .collect();
    let group_limit = limit.saturating_sub(starts.len() - 2).max(1);
    let mut output = String::with_capacity(text.len());
    for start in starts.windows(2) {
        let (begin, end) = (start[0], start[1]);
        if begin > 0 {
            output.push_str(breaks[begin - 1]);
        }
        if lengths[begin..end].iter().all(|&len| len <= width) {
            for i in begin..end {
                output.push_str(&original(&lines[i]));
                if i + 1 < end {
                    output.push_str(breaks[i]);
                }
            }
        } else {
            output.push_str(&wrap_group(&lines[begin..end], width, group_limit, kind));
        }
    }
    Ok(output)
}

fn balanced(text: &str, kind: &str) -> bool {
    crate::markup::bidi::validate(text, kind).is_ok()
}

fn repair_unbalanced_scopes(mut text: String, kind: &str) -> Result<String, String> {
    let mut stack = Vec::new();
    let mut isolates = Vec::new();
    let mut removed = HashSet::new();
    let (mut offset, mut drawing) = (0, false);
    for (prose, tag) in tokens::segments(&text, kind)? {
        if !drawing {
            for (at, c) in prose.char_indices() {
                let at = offset + at;
                match c {
                    '\u{202a}' | '\u{202b}' | '\u{202d}' | '\u{202e}' => {
                        stack.push((at, false));
                    }
                    '\u{2066}'..='\u{2068}' => {
                        isolates.push(stack.len());
                        stack.push((at, true));
                    }
                    PDF => {
                        if stack.last().is_some_and(|&(_, isolate)| !isolate) {
                            stack.pop();
                        } else {
                            removed.insert(at);
                        }
                    }
                    PDI => {
                        if let Some(open) = isolates.pop() {
                            // A matching PDI also closes embeddings within its isolate.
                            stack.truncate(open);
                        } else {
                            removed.insert(at);
                        }
                    }
                    _ => {}
                }
            }
        }
        offset += prose.len() + tag.len();
        if kind == "ass" {
            drawing = drawing_mode(tag, drawing)?;
        }
    }
    removed.extend(stack.into_iter().map(|(at, _)| at));
    if !removed.is_empty() {
        let mut at = 0;
        text.retain(|c| {
            let keep = !removed.contains(&at);
            at += c.len_utf8();
            keep
        });
    }
    Ok(text)
}

pub(super) fn anchor(
    text: String,
    kind: &str,
    runtime_rtl_letters: Option<&HashSet<char>>,
) -> Result<String, String> {
    anchor_with_context(text, kind, runtime_rtl_letters, AssContext::default())
}

pub(super) fn anchor_with_context(
    text: String,
    kind: &str,
    runtime_rtl_letters: Option<&HashSet<char>>,
    mut context: AssContext,
) -> Result<String, String> {
    // Repair the whole cue so scopes crossing lines or tags keep their matching controls.
    let text = if balanced(&text, kind) {
        text
    } else {
        repair_unbalanced_scopes(text, kind)?
    };
    let (lines, breaks) = lines(&text, kind, context)?;
    let whole_balanced = balanced(&text, kind);
    let alpha = pattern!(Regex, r"\A\p{L}\z");
    let mut output = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        let mut raw = original(line);
        let line_context = context;
        project(&raw, kind, &mut context)?;
        let prose = visible(line, kind);
        let has_rtl = prose.chars().any(|c| {
            if let Some(letters) = runtime_rtl_letters {
                return letters.contains(&c);
            }
            matches!(bidi_class(c), BidiClass::R | BidiClass::AL)
                && alpha.is_match(c.encode_utf8(&mut [0; 4]))
        });
        let spans = line
            .iter()
            .filter(|(part, show)| *show && !part.trim_matches(py_space).is_empty());
        let already_isolated = has_outer_rtl_isolate(spans.flat_map(|(part, _)| part.chars()));
        if has_rtl {
            let line_balanced = balanced(&raw, kind);
            if already_isolated && line_balanced {
                output.push_str(&raw);
                if let Some(delimiter) = breaks.get(i) {
                    output.push_str(delimiter);
                }
                continue;
            }
            if line_balanced || !whole_balanced {
                let mut indices = line
                    .iter()
                    .enumerate()
                    .filter(|(_, token)| token.1 && !token.0.trim_matches(py_space).is_empty());
                if let Some((first, _)) = indices.next() {
                    let last = indices.next_back().map_or(first, |(last, _)| last);
                    let mut parts: Vec<_> =
                        line.iter().map(|(part, _)| (*part).to_owned()).collect();
                    trim_edge_marks(&mut parts[first], true);
                    trim_edge_marks(&mut parts[last], false);
                    if line_balanced
                        && parts[first].starts_with(RLE)
                        && parts[last].trim_end_matches(py_space).ends_with(PDF)
                    {
                        let (a, b) = (parts[first].clone(), parts[last].clone());
                        parts[first].drain(..RLE.len_utf8());
                        let end = parts[last].trim_end_matches(py_space).len();
                        parts[last].drain(end - PDF.len_utf8()..end);
                        if balanced(&parts.concat(), kind) {
                            trim_edge_marks(&mut parts[first], true);
                            trim_edge_marks(&mut parts[last], false);
                        } else {
                            parts[first] = a;
                            parts[last] = b;
                        }
                    }
                    repair_leading_punctuation(&mut parts, first, last, true);
                    parts[first].insert_str(0, RTL_ISOLATE);
                    parts[last].push(PDI);
                    let candidate = parts.concat();
                    let mut candidate_context = line_context;
                    let readable = project(&candidate, kind, &mut candidate_context)?;
                    if wrapper_fits(&readable, true) && balanced(&candidate, kind) {
                        raw = candidate;
                    }
                }
            }
        }
        output.push_str(&raw);
        if let Some(delimiter) = breaks.get(i) {
            output.push_str(delimiter);
        }
    }
    Ok(output)
}
