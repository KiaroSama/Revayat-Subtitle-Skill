//! Persian text normalization, style checks, and line-level changes.
#![forbid(unsafe_code)]

use crate::workflow::contract::lint_python_type as type_name;
use fancy_regex::{Captures, Match, Regex, RegexOptionsBuilder};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub mod rtl_punct;
pub mod spoken;
mod style;

const PL: &str = "ء-يٮ-ەۺ-ۼۿ";
const PLD: &str = "ء-يٮ-ەۺ-ۼۿ\u{064b}-\u{0652}\u{0670}";
const AR: &str = "ء-يٮ-ەۺ-ۼۿ۰-۹٠-٩\u{200c}";
const ZWNJ: char = '\u{200c}';
const SENTINEL: char = '\0';

fn compile(pattern: &str) -> fancy_regex::Result<Regex> {
    // Python adds four controls to whitespace and excludes marks and joiners from \w.
    const SPACE: &str = r"\p{White_Space}\x1c-\x1f";
    const WORD: &str = r"[\p{L}\p{N}_]";
    // Skip non-candidates before the VM scans rules that must see the whole document.
    RegexOptionsBuilder::new().seek(true).build(
        pattern
            .replace(r"[^\s", &format!("[^{SPACE}"))
            .replace(r"\s", &format!("[{SPACE}]"))
            .replace(r"\S", &format!("[^{SPACE}]"))
            .replace(
                r"\b",
                &format!("(?:(?<={WORD})(?!{WORD})|(?<!{WORD})(?={WORD}))"),
            ),
    )
}

fn regex_error(error: &fancy_regex::Error) -> String {
    format!("RuntimeError: {error}")
}

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: OnceLock<fancy_regex::Result<Regex>> = OnceLock::new();
        REGEX
            .get_or_init(|| compile($pattern))
            .as_ref()
            .map_err(regex_error)?
    }};
}

fn regex_text(value: &Value) -> Result<&str, String> {
    value.as_str().ok_or_else(|| match type_name(value) {
        "bytes" => "TypeError: cannot use a string pattern on a bytes-like object".into(),
        name => format!("TypeError: expected string or bytes-like object, got '{name}'"),
    })
}

fn mask(text: &str) -> Result<(String, Vec<&str>), String> {
    let protect = regex!(concat!(
        r"(?sm)```.*?```|`[^`\n]*`|^(?: {4,}|\t)\S[^\n]*$|(?:https?://|www\.)\S+",
        r"|[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}|\bv\d+(?:\.\d+)+\b|\b\d+\.\d+\.\d+\b|\x00",
    ));
    let mut spans = Vec::new();
    let mut result = String::with_capacity(text.len());
    let mut end = 0;
    for found in protect.find_iter(text) {
        let found = found.map_err(|e| regex_error(&e))?;
        result.push_str(&text[end..found.start()]);
        result.push(SENTINEL);
        spans.push(found.as_str());
        end = found.end();
    }
    result.push_str(&text[end..]);
    Ok((result, spans))
}

fn unmask(text: &str, spans: Vec<&str>) -> String {
    let mut parts = text.split(SENTINEL);
    let mut spans = spans.into_iter();
    let mut result = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        result.push_str(spans.next().unwrap_or_default());
        result.push_str(part);
    }
    result
}

fn rewrite(
    text: &mut String,
    pattern: &Regex,
    mut append: impl FnMut(&Captures<'_, str>, &mut String) -> bool,
) -> Result<usize, String> {
    let mut count = 0;
    let result = pattern
        .try_replacen(text, 0, |captures: &Captures<'_, str>| {
            let mut replacement = String::new();
            if append(captures, &mut replacement) {
                count += 1;
            } else if let Some(found) = captures.get(0) {
                replacement.push_str(found.as_str());
            }
            replacement
        })
        .map_err(|e| regex_error(&e))?;
    if let std::borrow::Cow::Owned(result) = result {
        *text = result;
    }
    Ok(count)
}

fn translate(text: &mut String, mut translate: impl FnMut(char) -> Option<char>) -> usize {
    let mut count = 0;
    let mut output = None::<String>;
    for (offset, ch) in text.char_indices() {
        if let Some(fixed) = translate(ch) {
            count += 1;
            let output = output.get_or_insert_with(|| {
                let mut output = String::with_capacity(text.len());
                output.push_str(&text[..offset]);
                output
            });
            output.push(fixed);
        } else if let Some(output) = &mut output {
            output.push(ch);
        }
    }
    if let Some(output) = output {
        *text = output;
    }
    count
}

fn persian_letter(ch: char) -> bool {
    matches!(ch, 'ء'..='ي' | 'ٮ'..='ە' | 'ۺ'..='ۼ' | 'ۿ')
}

fn persian_context(ch: char) -> bool {
    persian_letter(ch) || matches!(ch, '۰'..='۹' | '٠'..='٩' | ZWNJ)
}

fn persian_line(line: &str) -> bool {
    line.chars().filter(|ch| persian_letter(*ch)).count()
        > line.bytes().filter(u8::is_ascii_alphabetic).count()
}

fn punctuation(line: &mut String, latin: char, persian: char, is_persian: bool) -> usize {
    let digit = |ch: char| ch.is_ascii_digit() || matches!(ch, '۰'..='۹');
    let mut previous = None;
    let mut count = 0;
    *line = line
        .char_indices()
        .map(|(offset, ch)| {
            let after = &line[offset + ch.len_utf8()..];
            let replace = ch == latin
                && (is_persian
                    || (previous.is_some_and(persian_context)
                        && after
                            .trim_start_matches([' ', '\t'])
                            .starts_with(persian_context)))
                && (latin != ',' || !(previous.is_some_and(digit) && after.starts_with(digit)));
            previous = Some(ch);
            if replace {
                count += 1;
                persian
            } else {
                ch
            }
        })
        .collect();
    count
}

fn persian_digits(line: &mut String) -> Result<usize, String> {
    let head = regex!(r"^\s*\d+[.)]\s")
        .find(line.as_str())
        .map_err(|e| regex_error(&e))?
        .map_or(0, |found| found.end());
    let mut rest = line[head..].to_owned();
    let mut count = 0;
    rewrite(
        &mut rest,
        regex!(r"[A-Za-z0-9]+(?:[-_][A-Za-z0-9]+)*"),
        |captures, result| {
            let token = captures.get(0).map_or("", |found| found.as_str());
            if token.bytes().any(|ch| ch.is_ascii_alphabetic()) {
                return false;
            }
            result.extend(token.chars().map(|ch| {
                if ch.is_ascii_digit() {
                    count += 1;
                    char::from_u32(ch as u32 - '0' as u32 + '۰' as u32).unwrap_or(ch)
                } else {
                    ch
                }
            }));
            true
        },
    )?;
    if count != 0 {
        line.truncate(head);
        line.push_str(&rest);
    }
    Ok(count)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedText {
    pub text: String,
    pub stats: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NormalizeOptions<'a> {
    pub digits: &'a str,
    pub keep_kashida: bool,
    pub keep_ellipsis: bool,
    pub preserve_layout: bool,
    pub repair_reversed_punct: bool,
    pub subtitle_spoken: bool,
}

impl<'a> NormalizeOptions<'a> {
    pub fn plain(digits: &'a str) -> Self {
        Self {
            digits,
            keep_kashida: false,
            keep_ellipsis: false,
            preserve_layout: false,
            repair_reversed_punct: true,
            subtitle_spoken: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SuggestionOptions {
    pub style: bool,
    pub subtitle_spoken: bool,
}

pub fn normalize(text: Value, digits: String) -> Result<Value, String> {
    let result = normalize_str(regex_text(&text)?, &digits)?;
    Ok(json!({"$tuple": [result.text, result.stats]}))
}

pub fn normalize_str(text: &str, digits: &str) -> Result<NormalizedText, String> {
    normalize_str_with_options(text, &NormalizeOptions::plain(digits))
}

pub fn normalize_str_with_options(
    text: &str,
    options: &NormalizeOptions<'_>,
) -> Result<NormalizedText, String> {
    let digits = options.digits;
    let (mut masked, spans) = mask(text)?;
    let mut stats = BTreeMap::new();
    let mut bump = |name: &str, count: usize| {
        if count != 0 {
            *stats.entry(name.to_owned()).or_insert(0) += count;
        }
    };
    macro_rules! sub {
        ($text:expr, $pattern:expr, $replacement:expr, $stat:expr) => {
            bump(
                $stat,
                rewrite(&mut $text, regex!($pattern), |captures, result| {
                    captures.expand($replacement, result);
                    true
                })?,
            );
        };
    }

    bump(
        "arabic_to_persian_letters",
        translate(&mut masked, |ch| match ch {
            'ي' | 'ى' => Some('ی'),
            'ك' => Some('ک'),
            'ة' => Some('ه'),
            _ => None,
        }),
    );
    if !options.keep_kashida && masked.contains('ـ') {
        sub!(
            masked,
            r"(?m)(?:(?<=\s)|^)ـ+(?=\s|$)",
            "–",
            "kashida_dash_to_en_dash"
        );
        sub!(masked, "ـ", "", "kashida_removed");
    }

    let doc_persian = persian_line(&masked);
    match digits {
        "persian" => bump(
            "digits_to_persian",
            translate(&mut masked, |ch| match ch {
                '٠'..='٩' => char::from_u32(ch as u32 - '٠' as u32 + '۰' as u32),
                _ => None,
            }),
        ),
        "latin" => bump(
            "digits_to_latin",
            translate(&mut masked, |ch| match ch {
                '۰'..='۹' => char::from_u32(ch as u32 - '۰' as u32 + '0' as u32),
                '٠'..='٩' => char::from_u32(ch as u32 - '٠' as u32 + '0' as u32),
                _ => None,
            }),
        ),
        _ => {}
    }

    let mut lines = Vec::new();
    for line in masked.split('\n') {
        let mut line = line.to_owned();
        let pl = persian_line(&line);
        if digits == "persian"
            && (pl || (doc_persian && !line.bytes().any(|ch| ch.is_ascii_alphabetic())))
        {
            bump("digits_to_persian", persian_digits(&mut line)?);
        }
        // A digit cannot be another match's trailing percent, so consuming and
        // restoring it preserves adjacent conversions without a lookbehind VM.
        if line.contains('%') {
            sub!(line, r"([۰-۹])%", "${1}٪", "percent_to_persian");
        }
        bump("comma_to_persian", punctuation(&mut line, ',', '،', pl));
        bump("semicolon_to_persian", punctuation(&mut line, ';', '؛', pl));
        bump(
            "question_mark_to_persian",
            punctuation(&mut line, '?', '؟', pl),
        );
        if line.contains('"') || line.contains('“') {
            bump(
                "quotes_to_guillemets",
                rewrite(
                    &mut line,
                    regex!(r#""([^"\n]*)"|“([^“”\n]*)”"#),
                    |captures, result| {
                        let inner = captures
                            .get(1)
                            .or_else(|| captures.get(2))
                            .map_or("", |m| m.as_str());
                        if !pl && !persian_line(inner) {
                            return false;
                        }
                        result.push('«');
                        result.push_str(inner);
                        result.push('»');
                        true
                    },
                )?,
            );
        }
        if pl && !options.preserve_layout && options.repair_reversed_punct {
            bump(
                "reversed_rtl_punct",
                rtl_punct::repair_single_line_reversed_punct(&mut line),
            );
        }
        if pl && !options.preserve_layout {
            sub!(
                line,
                r"(?<=\S)[ \t]+((?:\.(?!\.|\p{L}|\p{N}))|(?:!(?!\p{L}|\p{N}))|[:،؛؟»])",
                "$1",
                "space_before_punct"
            );
            if line.contains('!') {
                sub!(
                    line,
                    r#"(?<=[^\s«(\[{"'“‘])(!)(?=[^\s»)\]}"'”’\x00،؛؟!.…])"#,
                    "$1 ",
                    "space_after_punct"
                );
            }
        }
        if !options.keep_ellipsis && line.contains("...") {
            sub!(
                line,
                &format!(r"(?<=[{PL}\u{{200c}}])\.{{3,}}"),
                "…",
                "ellipsis"
            );
        }
        if line.contains("می") {
            sub!(
                line,
                &format!(r"(?<![{PL}\u{{200c}}])(نمی|می)[ \t]+(?=[{PL}])"),
                "${1}\u{200c}",
                "zwnj_mi_prefix"
            );
        }
        if line.contains("ها") {
            sub!(
                line,
                &format!(
                    r"(?<=[{PLD}])[ \t]+(هایشان|هایتان|هایمان|هایی|هایم|هایت|هایش|های|ها)(?![{PL}])(?! و هوی)"
                ),
                "\u{200c}$1",
                "zwnj_plural_ha"
            );
        }
        if line.contains("ترین") {
            sub!(
                line,
                &format!(r"(?<=[{PLD}])[ \t]+(ترین)(?![{PL}])"),
                "\u{200c}$1",
                "zwnj_superlative"
            );
        }
        // A failed enclitic test cannot succeed again from inside the same Persian word.
        if line.contains('ه') && line.contains('ا') {
            bump(
                "zwnj_heh_enclitic",
                rewrite(
                    &mut line,
                    regex!(&format!(
                        r"(?<![{PL}])([{PL}]*ه)[ \t]+(اند|ایم|اید|ام|ات|اش|ای)(?![{PL}])"
                    )),
                    |captures, result| {
                        let word = captures.get(1).map_or("", |m| m.as_str());
                        if word == "ه"
                            || spoken::is_voiced_heh_stem(word)
                            || matches!(
                                word,
                                "که" | "چه"
                                    | "نه"
                                    | "به"
                                    | "سه"
                                    | "بله"
                                    | "آنچه"
                                    | "چنانچه"
                                    | "اگرچه"
                                    | "گرچه"
                            )
                        {
                            return false;
                        }
                        captures.expand("${1}\u{200c}$2", result);
                        true
                    },
                )?,
            );
        }
        if !options.preserve_layout {
            sub!(
                line,
                &format!(r"(?<=[{AR}])[ \t]+([،؛؟»])"),
                "$1",
                "space_before_punct"
            );
            if line.contains('«') {
                sub!(line, r"«[ \t]+", "«", "space_after_openquote");
            }
            if line.contains('،') || line.contains('؛') || line.contains('؟') {
                sub!(
                    line,
                    r#"(?<=[^\s«(\[{"'“‘])([،؛؟])(?=[^\s»)\]}"'”’\x00،؛؟!.…])"#,
                    "$1 ",
                    "space_after_punct"
                );
            }
            if line.contains(':') {
                sub!(
                    line,
                    &format!(r"(?<=[{PL}]):(?=[{PL}۰-۹0-9])"),
                    ": ",
                    "space_after_punct"
                );
            }
            if line.contains("  ") || line.contains('\t') {
                sub!(line, r"(?<=\S)[ \t]{2,}(?=\S)", " ", "collapsed_spaces");
            }
            if line.ends_with([' ', '\t']) {
                sub!(line, r"[ \t]+\z", "", "trailing_space");
            }
        }
        if pl && !options.preserve_layout {
            let (cleaned, clitic_fixes) = spoken::normalize_clitics_and_indefinite(&line);
            if clitic_fixes != 0 {
                line = cleaned;
                bump("spoken_clitic_or_indefinite", clitic_fixes);
            }
            if options.subtitle_spoken {
                let (spoken_line, spoken_fixes) = spoken::normalize_subtitle_spoken(&line);
                if spoken_fixes != 0 {
                    line = spoken_line;
                    bump("subtitle_spoken_orthography", spoken_fixes);
                }
            }
        }
        lines.push(line);
    }
    let masked = lines.join("\n");

    Ok(NormalizedText {
        text: unmask(&masked, spans),
        stats,
    })
}

const MI_WORDS: &str =
    "میز میزان میزبان میان میانه میانگین میانبر میدان میدون میدونها میون میونه میونی میوه میهن
    میهمان میمون میل میلاد میلادی میلیون میلیارد میله میخ میت
    میثاق میراث میکروب میکرو مینا مینو میش میگو میکده میکس
    میثم میرزا میر میگرن میناکاری میخانه میخک میدانی میلی میکروفون
    میکروسکوپ میکروفر میلیمتر میلی‌متر میانی میدانها میوه‌ها میزها میلها میخها
    میسر میکائیل میناب میامی میگل میلان میکل میکی میترا میثاق‌نامه
    میام میای میاد میایم میاید میاین میان میارم میاری میاره میاریم میارید میارین میارن
    میاوردم میاوردی میاورد میاوردیم میاوردید میاوردین میاوردن";

fn line_matches<'r, 't>(
    pattern: &'r Regex,
    text: &'t str,
) -> impl Iterator<Item = (usize, fancy_regex::Result<Match<'t>>)> + use<'r, 't> {
    text.split('\n')
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len() + 1;
            Some((start, line))
        })
        .flat_map(move |(offset, line)| pattern.find_iter(line).map(move |found| (offset, found)))
}

fn context_at(text: &str, start: usize, end: usize, before: usize, after: usize) -> &str {
    let start = text[..start]
        .char_indices()
        .rev()
        .nth(before - 1)
        .map_or(0, |(i, _)| i);
    let end = text[end..]
        .char_indices()
        .nth(after)
        .map_or(text.len(), |(i, _)| end + i);
    &text[start..end]
}

pub fn suggestions(text: Value, style: bool) -> Result<Value, String> {
    suggestions_str(regex_text(&text)?, style).map(Value::Array)
}

pub fn suggestions_str(text: &str, style: bool) -> Result<Vec<Value>, String> {
    suggestions_str_with_options(
        text,
        SuggestionOptions {
            style,
            subtitle_spoken: false,
        },
    )
}

pub fn suggestions_str_with_options(
    text: &str,
    options: SuggestionOptions,
) -> Result<Vec<Value>, String> {
    let (masked, _) = mask(text)?;
    let mut out = Vec::new();
    let tar = regex!(&format!(r"(?<=[{PLD}])[ \t]+تر(?![{PL}])"));
    for (offset, found) in line_matches(tar, &masked) {
        let found = found.map_err(|e| regex_error(&e))?;
        out.push(json!({
            "type": "maybe_comparative_tar",
            "hint": "space+«تر»: join as «‌تر» if comparative; leave if it means 'wet'.",
            "context": context_at(&masked, offset + found.start(), offset + found.end(), 12, 3)
        }));
    }
    let mi = regex!(&format!(r"(?<![{PL}\u{{200c}}])ن?می[{PL}]+"));
    for (offset, found) in line_matches(mi, &masked) {
        let found = found.map_err(|e| regex_error(&e))?;
        let word = found.as_str();
        let stem = word.strip_prefix('ن').unwrap_or(word);
        let stripped = stem.trim_end_matches('ی');
        if options.subtitle_spoken && rtl_punct::is_spoken_glued_mi_verb(stem) {
            continue;
        }
        if !MI_WORDS
            .split_whitespace()
            .any(|word| word == stem || word == stripped)
        {
            out.push(json!({
                "type": "maybe_glued_mi",
                "hint": "«می» glued to verb: insert ZWNJ (می‌…); not auto-fixed (cf. «میمون», «میز»).",
                "context": context_at(&masked, offset + found.start(), offset + found.end(), 3, 3)
            }));
        }
    }
    for (start, mark) in masked.match_indices('\u{2014}') {
        out.push(json!({
            "type": "em_dash",
            "hint": "em dash: Persian prose rarely uses it; restructure, or use a spaced en dash (–) if a dash is really needed.",
            "context": context_at(&masked, start, start + mark.len(), 12, 12).replace('\n', " ")
        }));
    }
    if options.style {
        out.extend(self::style::suggestions(&masked)?);
    }
    Ok(out)
}

fn split_lines(value: &Value) -> Result<std::str::Split<'_, char>, String> {
    value
        .as_str()
        .map(|text| text.split('\n'))
        .ok_or_else(|| match type_name(value) {
            "bytes" => "TypeError: a bytes-like object is required, not 'str'".into(),
            name => format!("AttributeError: '{name}' object has no attribute 'split'"),
        })
}

pub fn line_changes(original: Value, fixed: Value) -> Result<Value, String> {
    let lines = split_lines(&original)?.zip(split_lines(&fixed)?);
    Ok(Value::Array(
        lines
            .enumerate()
            .filter(|(_, (before, after))| before != after)
            .map(|(i, (before, after))| json!({"line": i + 1, "before": before, "after": after}))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_code_and_list_markers_while_fixing_persian_prose() {
        assert_eq!(
            normalize(json!("1. كتاب ها 50% و `42`,خوب"), "persian".into()),
            Ok(json!({"$tuple": ["1. کتاب‌ها ۵۰٪ و `42`، خوب", {
                "arabic_to_persian_letters": 1,
                "digits_to_persian": 2,
                "percent_to_persian": 1,
                "comma_to_persian": 1,
                "zwnj_plural_ha": 1,
                "space_after_punct": 1
            }]}))
        );
    }

    #[test]
    fn indented_code_does_not_hide_later_persian_paragraphs() {
        assert_eq!(
            normalize(json!("    code = 1\n\nكتاب ها مي رود"), "keep".into()),
            Ok(json!({"$tuple": ["    code = 1\n\nکتاب‌ها می‌رود", {
                "arabic_to_persian_letters": 2,
                "zwnj_mi_prefix": 1,
                "zwnj_plural_ha": 1
            }]}))
        );
    }

    #[test]
    fn literal_sentinel_preserves_every_protected_fragment() {
        let text = "before\0`one` after `two`";
        assert_eq!(
            normalize(json!(text), "keep".into()),
            Ok(json!({"$tuple": [text, {}]}))
        );
    }

    #[test]
    fn suggestion_context_counts_characters_and_excludes_real_words() {
        let source = json!("🐈🐈🐈🐈 میز و زمینِ تر بود و میرود پایان");
        assert_eq!(
            suggestions(source, false).map(|v| json!([
                [&v[0]["type"], &v[0]["context"]],
                [&v[1]["type"], &v[1]["context"]],
                v.as_array().map(Vec::len)
            ])),
            Ok(json!([
                ["maybe_comparative_tar", " میز و زمینِ تر بو"],
                ["maybe_glued_mi", " و میرود پا"],
                2
            ]))
        );
    }

    #[test]
    fn handles_a_long_persian_word_without_exhausting_backtracking() {
        let long_word = "ا".repeat(20_000);
        assert_eq!(
            normalize(json!(format!("خانه ام {long_word}")), "keep".into()),
            Ok(json!({"$tuple": [format!("خانه‌ام {long_word}"), {"zwnj_heh_enclitic": 1}]}))
        );
    }

    #[test]
    fn line_changes_zips_on_lf_without_stripping_cr() {
        assert_eq!(
            line_changes(json!("a\r\nb\nc"), json!("a\nB")),
            Ok(json!([
                {"line": 1, "before": "a\r", "after": "a"},
                {"line": 2, "before": "b", "after": "B"}
            ]))
        );
    }

    fn long_subtitle() -> String {
        let row = "Dialogue: 0,0:00:01.00,0:00:02.00,DefaultSubtitleStyle,,0,0,0,,سلام دوست من حال شما خوب است\n";
        [
            row.repeat(999),
            "خوب تر\nمیرود\n".into(),
            row.repeat(997),
            "این یک\nخانه است\n".into(),
        ]
        .concat()
    }

    #[test]
    fn normalizes_long_subtitles_without_exhausting_backtracking() {
        let input = long_subtitle().replace("خوب تر", "خوب ترین...");
        let expected = input.replace("خوب ترین...", "خوب‌ترین…");
        let normalized = normalize(json!(input), "keep".into()).unwrap();
        assert_eq!(normalized["$tuple"][0], expected);
        assert_eq!(
            normalized["$tuple"][1],
            json!({"ellipsis": 1, "zwnj_superlative": 1})
        );
    }

    #[test]
    fn suggests_on_long_subtitles_with_document_context() {
        let input = long_subtitle();
        assert_eq!(input.lines().count(), 2000);
        let found = suggestions(json!(input), true).unwrap();
        let found = found.as_array().unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(found[0]["type"], "maybe_comparative_tar");
        assert!(
            found[0]["context"]
                .as_str()
                .unwrap()
                .ends_with("خوب تر\nمی")
        );
        assert_eq!(found[1]["context"], "تر\nمیرود\nDi");
        assert_eq!(found[2]["type"], "style");
        assert!(
            found[2]["context"]
                .as_str()
                .unwrap()
                .ends_with("این یک خانه است ")
        );
    }

    #[test]
    fn reports_python_errors_for_non_strings() {
        assert_eq!(
            normalize(json!(false), "keep".into()),
            Err("TypeError: expected string or bytes-like object, got 'bool'".into())
        );
        assert_eq!(
            suggestions(Value::Null, true),
            Err("TypeError: expected string or bytes-like object, got 'NoneType'".into())
        );
        assert_eq!(
            line_changes(json!("a"), json!([])),
            Err("AttributeError: 'list' object has no attribute 'split'".into())
        );
    }
}
