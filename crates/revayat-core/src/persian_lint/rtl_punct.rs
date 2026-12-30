//! Reversed-RTL punctuation repair, spoken glued-verb allowlist, and guillemet audit helpers.

use serde_json::{Value, json};

/// Returns true for Arabic-script letters used in Persian prose.
pub fn is_persian_letter(ch: char) -> bool {
    matches!(ch, 'ء'..='ي' | 'ٮ'..='ە' | 'ۺ'..='ۼ' | 'ۿ')
}

fn has_persian_letter(text: &str) -> bool {
    text.chars().any(is_persian_letter)
}

fn is_ascii_ws(ch: char) -> bool {
    matches!(ch, ' ' | '\t')
}

fn is_terminal_punct(ch: char) -> bool {
    matches!(ch, '.' | '؟' | '!' | '…' | ':')
}

/// True when `!` or `؟` at `idx` in `text` acts as a sentence terminator (not reversed before a letter).
fn is_real_sentence_end_char(text: &str, idx: usize, ch: char) -> bool {
    if !matches!(ch, '؟' | '!') {
        return false;
    }
    let next = text[idx + ch.len_utf8()..].chars().next();
    !next.is_some_and(is_persian_letter)
}

fn trim_end_ws_len(text: &str) -> usize {
    text.trim_end_matches(is_ascii_ws).len()
}

fn insert_end_mark_on_last_prose(pieces: &mut [String], last_idx: usize, mark: &str) {
    let end = trim_end_ws_len(&pieces[last_idx]);
    pieces[last_idx].insert_str(end, mark);
}

fn last_nonempty_prose_index(pieces: &[String], is_prose: &[bool]) -> Option<usize> {
    (0..pieces.len())
        .rev()
        .find(|&i| is_prose[i] && !pieces[i].trim_matches(is_ascii_ws).is_empty())
}

fn first_nonempty_prose_index(pieces: &[String], is_prose: &[bool]) -> Option<usize> {
    (0..pieces.len()).find(|&i| is_prose[i] && !pieces[i].trim_matches(is_ascii_ws).is_empty())
}

/// Move leading `!`/`؟` inside balanced Persian guillemets to the closing side:
/// `«!متن»` -> `«متن!»`, `«!متن؟»` -> `«متن؟!»`.
pub fn repair_guillemet_leading_punct(line: &mut String) -> usize {
    if !line.contains('«') || !line.contains('»') || !has_persian_letter(line) {
        return 0;
    }
    let mut out = String::with_capacity(line.len());
    let mut fixes = 0;
    let mut rest = line.as_str();
    while let Some(open_pos) = rest.find('«') {
        let after_open = open_pos + '«'.len_utf8();
        out.push_str(&rest[..after_open]);
        let tail = &rest[after_open..];
        let Some(close_rel) = tail.find('»') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let next_open_rel = tail.find('«');
        if next_open_rel.is_some_and(|no| no < close_rel) {
            // Nested/unbalanced opening guillemet before the next closing guillemet; leave verbatim.
            let next_open = next_open_rel.unwrap_or(0);
            out.push_str(&tail[..next_open]);
            rest = &tail[next_open..];
            continue;
        }
        let span = &tail[..close_rel];
        let lead_len = span
            .chars()
            .take(2)
            .take_while(|&c| matches!(c, '!' | '؟'))
            .map(char::len_utf8)
            .sum::<usize>();
        if lead_len > 0 {
            let lead = &span[..lead_len];
            let inner = &span[lead_len..];
            if has_persian_letter(inner) {
                let inner_trimmed = inner.trim_end_matches(is_ascii_ws);
                let trailing_ws = &inner[inner_trimmed.len()..];
                let rebuilt = merge_guillemet_punct(inner_trimmed, lead);
                out.push_str(&rebuilt);
                out.push_str(trailing_ws);
                out.push('»');
                fixes += 1;
                rest = &tail[close_rel + '»'.len_utf8()..];
                continue;
            }
        }
        out.push_str(span);
        out.push('»');
        rest = &tail[close_rel + '»'.len_utf8()..];
    }
    out.push_str(rest);
    if fixes > 0 {
        *line = out;
    }
    fixes
}

fn merge_guillemet_punct(inner: &str, lead: &str) -> String {
    let mut result = inner.to_owned();
    let ends_q = inner.ends_with('؟');
    let ends_bang = inner.ends_with('!');
    match lead {
        "!" if ends_q => result.push('!'),
        "!" if ends_bang => {}
        "!" => result.push('!'),
        "؟" if ends_bang => {
            result.pop();
            result.push_str("؟!");
        }
        "؟" if ends_q => {}
        "؟" => result.push('؟'),
        "!؟" | "؟!" => {
            while result.ends_with(['!', '؟']) {
                result.pop();
            }
            result.push_str("؟!");
        }
        _ => {
            if !ends_q && !ends_bang {
                result.push_str(lead);
            }
        }
    }
    result
}

/// Find the end of the sentence starting after `(start_piece, start_byte)` across prose pieces.
/// Returns `Some((piece_idx, byte_after_mark, existing_mark))` if a real `؟` or `!` terminator is found.
fn find_sentence_end(
    pieces: &[String],
    is_prose: &[bool],
    start_piece: usize,
    start_byte: usize,
) -> Option<(usize, usize, char)> {
    for (p_idx, piece) in pieces.iter().enumerate().skip(start_piece) {
        if !is_prose[p_idx] {
            continue;
        }
        let from = if p_idx == start_piece { start_byte } else { 0 };
        let slice = &piece[from..];
        for (rel, ch) in slice.char_indices() {
            let abs = from + rel;
            if is_real_sentence_end_char(piece, abs, ch) {
                return Some((p_idx, abs + ch.len_utf8(), ch));
            }
        }
    }
    None
}

fn place_bang_at_sentence_end(
    pieces: &mut [String],
    is_prose: &[bool],
    start_piece: usize,
    start_byte: usize,
    append_if_plain: bool,
) {
    if let Some((end_p, after_pos, mark)) =
        find_sentence_end(pieces, is_prose, start_piece, start_byte)
    {
        if mark == '؟' {
            let next_ch = pieces[end_p][after_pos..].chars().next();
            if next_ch != Some('!') {
                pieces[end_p].insert(after_pos, '!');
            }
        }
        // If `mark == '!'`, keep single `!`.
        return;
    }
    if append_if_plain && let Some(last) = last_nonempty_prose_index(pieces, is_prose) {
        let trimmed_end = pieces[last].trim_end_matches(is_ascii_ws);
        if !trimmed_end.ends_with(is_terminal_punct) {
            insert_end_mark_on_last_prose(pieces, last, "!");
        }
    }
}

/// Repair reversed-RTL punctuation across a full cue (spanning `\N` breaks while skipping tags).
pub fn repair_cue_reversed_punct(
    pieces: &mut [String],
    is_prose: &[bool],
    starts_line: &[bool],
) -> usize {
    if !pieces
        .iter()
        .enumerate()
        .any(|(i, p)| is_prose[i] && has_persian_letter(p))
    {
        return 0;
    }
    let mut fixes = 0;

    // Rule A: balanced guillemet leading `!`/`؟`.
    for (i, piece) in pieces.iter_mut().enumerate() {
        if is_prose[i] {
            fixes += repair_guillemet_leading_punct(piece);
        }
    }

    // Rule B: cue-start leading `:` before a Persian letter.
    if let Some(first) = first_nonempty_prose_index(pieces, is_prose) {
        let leading_ws = pieces[first].len() - pieces[first].trim_start_matches(is_ascii_ws).len();
        let after_ws = &pieces[first][leading_ws..];
        if let Some(rest) = after_ws.strip_prefix(':')
            && rest.chars().next().is_some_and(is_persian_letter)
        {
            pieces[first].drain(leading_ws..leading_ws + ':'.len_utf8());
            if let Some(last) = last_nonempty_prose_index(pieces, is_prose) {
                let trimmed = pieces[last].trim_end_matches(is_ascii_ws);
                if !trimmed.ends_with(is_terminal_punct) {
                    insert_end_mark_on_last_prose(pieces, last, ":");
                }
            }
            fixes += 1;
        }
    }

    // Rule C: segment-start leading `!` before a Persian letter (cue start or right after `\N`).
    let len = pieces.len();
    for idx in 0..len {
        if !is_prose[idx] || !starts_line.get(idx).copied().unwrap_or(false) {
            continue;
        }
        let leading_ws = pieces[idx].len() - pieces[idx].trim_start_matches(is_ascii_ws).len();
        let after_ws = &pieces[idx][leading_ws..];
        if let Some(rest) = after_ws.strip_prefix('!')
            && rest.chars().next().is_some_and(is_persian_letter)
        {
            pieces[idx].drain(leading_ws..leading_ws + '!'.len_utf8());
            place_bang_at_sentence_end(pieces, is_prose, idx, leading_ws, true);
            fixes += 1;
        }
    }

    // Rule D: mid-line reversed `!` after sentence terminator + whitespace + `!` + Persian letter.
    for idx in 0..len {
        if !is_prose[idx] {
            continue;
        }
        loop {
            let found = find_midline_reversed_bang(&pieces[idx]);
            let Some(bang_pos) = found else { break };
            pieces[idx].drain(bang_pos..bang_pos + '!'.len_utf8());
            place_bang_at_sentence_end(pieces, is_prose, idx, bang_pos, false);
            fixes += 1;
        }
    }

    // Rule E: stray single `.` (not `..`/`...`) glued before a Persian letter.
    let cue_first = first_nonempty_prose_index(pieces, is_prose);
    for idx in 0..len {
        if !is_prose[idx] {
            continue;
        }
        loop {
            let is_cue_first = cue_first == Some(idx);
            let is_line_start = starts_line.get(idx).copied().unwrap_or(false);
            let Some((dot_pos, at_cue_start)) =
                find_stray_single_dot(&pieces[idx], is_cue_first, is_line_start)
            else {
                break;
            };
            pieces[idx].drain(dot_pos..dot_pos + '.'.len_utf8());
            if at_cue_start && let Some(last) = last_nonempty_prose_index(pieces, is_prose) {
                let trimmed = pieces[last].trim_end_matches(is_ascii_ws);
                if !trimmed.ends_with(is_terminal_punct) {
                    insert_end_mark_on_last_prose(pieces, last, ".");
                }
            }
            fixes += 1;
        }
    }

    // Rule F: cue-start or line-start interrupted-speech cutoff dash (`__`, `_`, `--`, `—`, `–`)
    // glued directly before a Persian letter (never touches spaced speaker dashes or mid-line dashes).
    for idx in 0..len {
        if !is_prose[idx] || !starts_line.get(idx).copied().unwrap_or(false) {
            continue;
        }
        let leading_ws = pieces[idx].len() - pieces[idx].trim_start_matches(is_ascii_ws).len();
        let after_ws = &pieces[idx][leading_ws..];
        let dash = ["__", "--", "_", "—", "–"].into_iter().find(|d| {
            after_ws
                .strip_prefix(d)
                .is_some_and(|rest| rest.chars().next().is_some_and(is_persian_letter))
        });
        if let Some(d) = dash
            && let Some(last) = last_nonempty_prose_index(pieces, is_prose)
        {
            let trimmed_end = pieces[last].trim_end_matches(is_ascii_ws);
            if !trimmed_end.ends_with(is_terminal_punct)
                && !trimmed_end.ends_with(['_', '—', '–', '-'])
            {
                pieces[idx].drain(leading_ws..leading_ws + d.len());
                insert_end_mark_on_last_prose(pieces, last, d);
                fixes += 1;
            }
        }
    }

    fixes
}

/// Find byte position of `!` in `<؟|!|single-.><spaces>!<persian-letter>`.
fn find_midline_reversed_bang(text: &str) -> Option<usize> {
    let mut prev_non_ws: Option<char> = None;
    let mut prev_prev_non_ws: Option<char> = None;
    let mut saw_ws_after_term = false;
    let mut term_ok = false;
    for (i, ch) in text.char_indices() {
        if is_ascii_ws(ch) {
            if term_ok {
                saw_ws_after_term = true;
            }
            continue;
        }
        if saw_ws_after_term && ch == '!' {
            let next = text[i + '!'.len_utf8()..].chars().next();
            if next.is_some_and(is_persian_letter) {
                return Some(i);
            }
        }
        saw_ws_after_term = false;
        term_ok = matches!(ch, '؟' | '!') || (ch == '.' && prev_non_ws != Some('.'));
        if ch == '.' && prev_non_ws == Some('.') {
            term_ok = false;
        }
        if prev_non_ws == Some('.') && prev_prev_non_ws == Some('.') && matches!(ch, '؟' | '!') {
            term_ok = true;
        }
        prev_prev_non_ws = prev_non_ws;
        prev_non_ws = Some(ch);
    }
    None
}

/// Find byte position of a stray single `.` immediately before a Persian letter.
/// Returns `(byte_pos, at_cue_start)`.
fn find_stray_single_dot(
    text: &str,
    is_cue_first: bool,
    is_line_start: bool,
) -> Option<(usize, bool)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (pos, &(byte_idx, ch)) in chars.iter().enumerate() {
        if ch != '.' {
            continue;
        }
        let next = chars.get(pos + 1).map(|&(_, c)| c);
        if !next.is_some_and(is_persian_letter) {
            continue;
        }
        let prev = pos
            .checked_sub(1)
            .and_then(|p| chars.get(p).map(|&(_, c)| c));
        if prev == Some('.') {
            // Part of `..` or `...` ellipsis.
            continue;
        }
        let only_ws_before = chars[..pos].iter().all(|&(_, c)| is_ascii_ws(c));
        if prev.is_none_or(is_ascii_ws) && (prev.is_some_and(is_ascii_ws) || is_line_start) {
            return Some((byte_idx, is_cue_first && only_ws_before));
        }
    }
    None
}

/// Repair reversed-RTL punctuation on a single plain-text line.
pub fn repair_single_line_reversed_punct(line: &mut String) -> usize {
    let mut pieces = [std::mem::take(line)];
    let fixes = repair_cue_reversed_punct(&mut pieces, &[true], &[true]);
    *line = std::mem::take(&mut pieces[0]);
    fixes
}

/// Conversational spoken Persian glued verbs that must NOT receive ZWNJ in subtitles.
/// `stem` must already have any optional leading negation `ن` stripped.
/// Formal literary glued verbs (e.g. `میرود`, `میشود`, `میدهد`, `میگوید`, `میکند`) are intentionally excluded.
const SPOKEN_GLUED_MI_VERBS: &[&str] = &[
    // شدن
    "میشم",
    "میشی",
    "میشه",
    "میشیم",
    "میشین",
    "میشن",
    // دادن
    "میدم",
    "میدی",
    "میده",
    "میدیم",
    "میدین",
    "میدن",
    // گفتن
    "میگم",
    "میگی",
    "میگه",
    "میگیم",
    "میگین",
    "میگن",
    // خواستن
    "میخوام",
    "میخوای",
    "میخواد",
    "میخوایم",
    "میخواین",
    "میخوان",
    // توانستن
    "میتونم",
    "میتونی",
    "میتونه",
    "میتونیم",
    "میتونین",
    "میتونن",
    // کردن
    "میکنم",
    "میکنی",
    "میکنه",
    "میکنیم",
    "میکنین",
    "میکنن",
    // رفتن
    "میرم",
    "میری",
    "میره",
    "میریم",
    "میرین",
    "میرن",
    // رسیدن
    "میرسم",
    "میرسی",
    "میرسه",
    "میرسیم",
    "میرسین",
    "میرسن",
    // افتادن
    "میوفتم",
    "میوفتی",
    "میوفته",
    "میوفتیم",
    "میوفتین",
    "میوفتن",
    "میوفتادم",
    "میوفتادی",
    "میوفتاد",
    "میوفتادیم",
    "میوفتادین",
    "میوفتادن",
    "میفتم",
    "میفتی",
    "میفته",
    "میفتیم",
    "میفتین",
    "میفتن",
    "میفتاد",
    // انداختن
    "میندازم",
    "میندازی",
    "میندازه",
    "میندازیم",
    "میندازین",
    "میندازن",
    "مینداختم",
    "مینداختی",
    "مینداخت",
    "مینداختیم",
    "مینداختین",
    "مینداختن",
    // آمدن (spoken)
    "میومدم",
    "میومدی",
    "میومد",
    "میومدیم",
    "میومدین",
    "میومدن",
    // لنگیدن
    "میلنگم",
    "میلنگی",
    "میلنگه",
    "میلنگیم",
    "میلنگین",
    "میلنگن",
    // گرفتن
    "میگیرم",
    "میگیری",
    "میگیره",
    "میگیریم",
    "میگیرین",
    "میگیرن",
    // گذاشتن
    "میذارم",
    "میذاری",
    "میذاره",
    "میذاریم",
    "میذارین",
    "میذارن",
    // بردن
    "میبرم",
    "میبری",
    "میبره",
    "میبریم",
    "میبرین",
    "میبرن",
    // خوردن
    "میخورم",
    "میخوری",
    "میخوره",
    "میخوریم",
    "میخورین",
    "میخورن",
    // دیدن
    "میبینم",
    "میبینی",
    "میبینه",
    "میبینیم",
    "میبینین",
    "میبینن",
    // دانستن
    "میدونم",
    "میدونی",
    "میدونه",
    "میدونیم",
    "میدونین",
    "میدونن",
    // زدن
    "میزنم",
    "میزنی",
    "میزنه",
    "میزنیم",
    "میزنن",
    "میزدم",
    "میزدی",
    "میزد",
    "میزدن",
    // ماندن
    "میمونم",
    "میمونی",
    "میمونه",
    "میمونیم",
    "میمونین",
    "میمونن",
    // کشیدن
    "میکشم",
    "میکشی",
    "میکشه",
    "میکشیم",
    "میکشین",
    "میکشن",
    // فهمیدن
    "میفهمم",
    "میفهمی",
    "میفهمه",
    "میفهمیم",
    "میفهمین",
    "میفهمن",
    // خواندن
    "میخونم",
    "میخونی",
    "میخونه",
    "میخونیم",
    "میخونین",
    "میخونن",
    // نشستن
    "میشینم",
    "میشینی",
    "میشینه",
    "میشینیم",
    "میشینین",
    "میشینن",
    // شناختن
    "میشناسم",
    "میشناسی",
    "میشناسه",
    "میشناسیم",
    "میشناسین",
    "میشناسن",
    // ترسیدن
    "میترسم",
    "میترسی",
    "میترسه",
    "میترسیم",
    "میترسین",
    "میترسن",
    // پریدن
    "میپرم",
    "میپری",
    "میپره",
    "میپریم",
    "میپرین",
    "میپرن",
    // سوختن
    "میسوزم",
    "میسوزی",
    "میسوزه",
    "میسوزیم",
    "میسوزین",
    "میسوزن",
    // ارزیدن
    "میارزه",
    "میارزن",
];

/// Returns true when `stem` (without leading `ن`) is a spoken Persian glued verb.
pub fn is_spoken_glued_mi_verb(stem: &str) -> bool {
    SPOKEN_GLUED_MI_VERBS.contains(&stem)
}

/// Returns true when a cue's prose likely closes a quote opened in the previous cue.
pub fn cue_starts_as_closing_quote(cue_prose: &str) -> bool {
    let open = cue_prose.matches('«').count();
    let close = cue_prose.matches('»').count();
    close > open
        && cue_prose
            .find('»')
            .is_some_and(|c| cue_prose.find('«').is_none_or(|o| c < o))
}

/// Audit a single dialogue cue for malformed or unbalanced Persian guillemets.
/// Returns `(optional_suggestion, carries_open_quote_to_next_cue)`.
pub fn check_cue_guillemets(
    cue_prose: &str,
    open_from_prev: bool,
    next_closes: bool,
) -> (Option<Value>, bool) {
    let has_open_punct = ["«.", "«!", "«؟", "«:"]
        .iter()
        .any(|pat| cue_prose.contains(pat));
    let open = cue_prose.matches('«').count();
    let close = cue_prose.matches('»').count();
    let reversed = !open_from_prev
        && cue_prose
            .find('»')
            .zip(cue_prose.find('«'))
            .is_some_and(|(c, o)| c < o);
    let context = cue_prose.chars().take(60).collect::<String>();

    let emit = |hint: &str| {
        json!({
            "type": "unbalanced_guillemets",
            "hint": hint,
            "context": context,
        })
    };

    if has_open_punct {
        return (
            Some(emit(
                "Malformed punctuation right after «: move punctuation inside the closing » or remove the stray mark.",
            )),
            false,
        );
    }
    if reversed {
        return (
            Some(emit(
                "Closing » appears before opening « in the same cue; check quotation boundaries.",
            )),
            false,
        );
    }
    if open == close {
        return (None, false);
    }
    if open == close + 1 {
        if next_closes {
            return (None, true);
        }
        return (
            Some(emit(
                "Unclosed « in dialogue cue with no matching » in the next cue.",
            )),
            false,
        );
    }
    if close == open + 1 {
        if open_from_prev {
            return (None, false);
        }
        return (
            Some(emit(
                "Unmatched » in dialogue cue with no opening « in this or the previous cue.",
            )),
            false,
        );
    }
    (
        Some(emit(
            "Severely unbalanced «/» guillemets in dialogue cue; verify quotation pairs manually.",
        )),
        false,
    )
}
