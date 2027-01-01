//! Global Persian spoken-orthography, clitic, indefinite `-ی`, trailing-damma, and honorific rules.
#![forbid(unsafe_code)]

use super::rtl_punct::is_persian_letter;

const ZWNJ: char = '\u{200c}';
const DAMMA: char = '\u{064f}';

/// Returns true for Arabic combining diacritics used in Persian prose.
fn is_diacritic(ch: char) -> bool {
    matches!(ch, '\u{064b}'..='\u{0652}' | '\u{0670}')
}

fn is_word_char(ch: char) -> bool {
    is_persian_letter(ch) || is_diacritic(ch)
}

fn strip_diacritics(s: &str) -> String {
    s.chars().filter(|&c| !is_diacritic(c)).collect()
}

fn last_base_letter(s: &str) -> Option<char> {
    s.chars().rev().find(|&c| !is_diacritic(c))
}

fn base_len(s: &str) -> usize {
    s.chars().filter(|&c| !is_diacritic(c)).count()
}

/// Returns true when a Persian word ends in voiced `/h/` (`ه`), not silent `/e/`.
///
/// Examples: `همراه`, `نگاه`, `راه`, `گناه`, `پادشاه`, `کوتاه`, `ته`, `کوه`, `گروه`, `شبیه`, `زره`.
/// Silent-`ه` words (`خانه`, `همه`, `خانواده`, `دیگه`, `ماریه`, `بچه`, `میوه`, `نوه`, `قهوه`) return false.
pub fn is_voiced_heh_stem(word: &str) -> bool {
    let base = strip_diacritics(word);
    if base.ends_with("اه") {
        return true;
    }
    matches!(
        base.as_str(),
        "ته" | "کوه"
            | "گروه"
            | "انبوه"
            | "شکوه"
            | "اندوه"
            | "ستوه"
            | "مکروه"
            | "زره"
            | "شبیه"
            | "تنبیه"
            | "توجیه"
            | "تشبیه"
            | "وجه"
            | "توجه"
            | "فقیه"
            | "فراه"
    )
}

/// PT-31 + PT-32a + PT-32b:
/// - PT-31: Consonant or voiced-`ه` + ZWNJ + `ای` -> `<stem>ی` (`پشتیبان‌ای` -> `پشتیبانی`, `جیش‌ای` -> `جیشی`, `راه‌‌ای` -> `راهی`).
///   Preserves silent-`ه` (`خانه‌ای`, `دیگه‌ای`) and vowel-final stems (`بازی‌ای`, `عوضی‌ای`).
/// - PT-32a: Non-silent-`ه` / voiced-`ه` + ZWNJ + clitic (`ممنون‌اَم` -> `ممنونم`, `بودم‌اش` -> `بودمش`,
///   `همراه‌اش` -> `همراهش`, `تَه‌اش` -> `تَهش`, `دوغ‌شون` -> `دوغشون`).
///   Strips redundant fatha on silent-`ه` (`خانه‌اَم` -> `خانه‌ام`).
///   Preserves silent-`ه` ZWNJ (`خانه‌ام`, `همه‌شون`, `خانواده‌ام`) and `ی` + `‌ام`/`‌ات`/`‌اش`/`‌ان` (`سی‌ام`, `کی‌ام`, `قبلی‌ام`).
/// - PT-32b: Space-separated clitics `بودم اش` -> `بودمش`, `همراه اش` -> `همراهش`, `ممنون ام` -> `ممنونم`.
pub fn normalize_clitics_and_indefinite(text: &str) -> (String, usize) {
    if !text.contains(ZWNJ) && !text.contains(" ا") {
        return (text.to_owned(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut fixes = 0_usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let (_, ch) = chars[i];
        if !is_persian_letter(ch) {
            out.push(ch);
            i += 1;
            continue;
        }
        // Check word boundary before stem.
        let prev_is_word = i > 0 && is_word_char(chars[i - 1].1);
        let stem_start_idx = i;
        while i < len && is_word_char(chars[i].1) {
            i += 1;
        }
        let stem_end_idx = i;
        let stem =
            &text[chars[stem_start_idx].0..chars.get(stem_end_idx).map_or(text.len(), |p| p.0)];

        if prev_is_word || stem_end_idx >= len {
            out.push_str(stem);
            continue;
        }

        let sep = chars[stem_end_idx].1;
        if sep == ZWNJ {
            // Read consecutive ZWNJ (handles rare double ZWNJ like `راه‌‌ای`).
            let mut after_sep = stem_end_idx;
            while after_sep < len && chars[after_sep].1 == ZWNJ {
                after_sep += 1;
            }
            let clitic_start = after_sep;
            let mut clitic_end = clitic_start;
            while clitic_end < len && is_word_char(chars[clitic_end].1) {
                clitic_end += 1;
            }
            let clitic = if clitic_start < clitic_end {
                &text[chars[clitic_start].0..chars.get(clitic_end).map_or(text.len(), |p| p.0)]
            } else {
                ""
            };
            let clitic_base = strip_diacritics(clitic);
            let stem_last = last_base_letter(stem);
            let stem_chars = base_len(stem);

            // Preserve silent-`ه` and `ی` ZWNJ (only clean redundant fatha on `اَ`).
            if (stem_last == Some('ه') && !is_voiced_heh_stem(stem)) || stem_last == Some('ی') {
                if clitic.starts_with("ا\u{064e}")
                    && matches!(clitic_base.as_str(), "ام" | "ات" | "اش")
                {
                    out.push_str(stem);
                    out.push(ZWNJ);
                    out.push('ا');
                    out.push_str(&clitic["ا\u{064e}".len()..]);
                    fixes += 1;
                    i = clitic_end;
                    continue;
                }
                out.push_str(stem);
                i = stem_end_idx;
                continue;
            }

            // PT-31: consonant or voiced-`ه` + ZWNJ + `ای` -> `<stem>ی`.
            if clitic_base == "ای"
                && stem_chars >= 2
                && let Some(last) = stem_last
                && !matches!(last, 'ی' | 'ا' | 'و' | 'ة' | 'ۀ')
            {
                out.push_str(stem);
                out.push('ی');
                fixes += 1;
                i = clitic_end;
                continue;
            }

            // PT-32a: non-silent-`ه` / voiced-`ه` + ZWNJ + short alef clitic (`ام`/`ات`/`اش`).
            if matches!(clitic_base.as_str(), "ام" | "ات" | "اش")
                && stem_chars >= 2
                && let Some(last) = stem_last
                && !matches!(last, 'ی' | 'ا' | 'و' | 'ة' | 'ۀ')
            {
                let suffix_letter = match clitic_base.as_str() {
                    "ام" => 'م',
                    "ات" => 'ت',
                    _ => 'ش',
                };
                out.push_str(stem);
                out.push(suffix_letter);
                // Preserve any trailing diacritic (e.g. damma `ُ` on `دوغ‌شونُ`).
                if let Some(last_c) = clitic.chars().last().filter(|&c| is_diacritic(c)) {
                    out.push(last_c);
                }
                fixes += 1;
                i = clitic_end;
                continue;
            }

            // PT-32a: non-silent-`ه` / voiced-`ه` + ZWNJ + possessive plural (`شون`/`تون`/`مون`/`شان`/`تان`/`مان`).
            if matches!(
                clitic_base.as_str(),
                "شون" | "تون" | "مون" | "شان" | "تان" | "مان"
            ) && stem_chars >= 2
                && let Some(last) = stem_last
                && !matches!(last, 'ی' | 'ة' | 'ۀ')
            {
                out.push_str(stem);
                out.push_str(clitic);
                fixes += 1;
                i = clitic_end;
                continue;
            }

            out.push_str(stem);
            i = stem_end_idx;
            continue;
        }

        // PT-32b: space-separated clitic (`بودم اش`, `همراه اش`, `ممنون ام`).
        if matches!(sep, ' ' | '\t') {
            let mut after_sep = stem_end_idx;
            while after_sep < len && matches!(chars[after_sep].1, ' ' | '\t') {
                after_sep += 1;
            }
            let clitic_start = after_sep;
            let mut clitic_end = clitic_start;
            while clitic_end < len && is_word_char(chars[clitic_end].1) {
                clitic_end += 1;
            }
            let clitic = if clitic_start < clitic_end {
                &text[chars[clitic_start].0..chars.get(clitic_end).map_or(text.len(), |p| p.0)]
            } else {
                ""
            };
            let clitic_base = strip_diacritics(clitic);
            let stem_base = strip_diacritics(stem);
            let stem_last = last_base_letter(stem);
            if matches!(clitic_base.as_str(), "ام" | "ات" | "اش")
                && base_len(stem) >= 2
                && let Some(last) = stem_last
                && !matches!(last, 'ا' | 'و' | 'ی' | 'ة' | 'ۀ')
                && (last != 'ه' || is_voiced_heh_stem(stem))
                && !is_space_clitic_excluded(&stem_base)
            {
                let suffix_letter = match clitic_base.as_str() {
                    "ام" => 'م',
                    "ات" => 'ت',
                    _ => 'ش',
                };
                out.push_str(stem);
                out.push(suffix_letter);
                if let Some(last_c) = clitic.chars().last().filter(|&c| is_diacritic(c)) {
                    out.push(last_c);
                }
                fixes += 1;
                i = clitic_end;
                continue;
            }
        }

        out.push_str(stem);
        i = stem_end_idx;
    }

    (out, fixes)
}

fn is_space_clitic_excluded(base: &str) -> bool {
    matches!(
        base,
        "از" | "با"
            | "در"
            | "بر"
            | "تا"
            | "یا"
            | "که"
            | "چه"
            | "نه"
            | "به"
            | "سه"
            | "بی"
            | "می"
            | "نمی"
            | "تو"
            | "او"
            | "ما"
            | "این"
            | "آن"
            | "اون"
            | "هر"
            | "هیچ"
            | "یه"
            | "یک"
            | "دو"
            | "همه"
            | "کی"
            | "چی"
            | "بله"
            | "آره"
            | "اگر"
            | "اگه"
            | "مگر"
            | "مگه"
            | "پس"
            | "فقط"
            | "حتی"
            | "خیلی"
            | "چرا"
            | "کجا"
            | "چند"
            | "دیگه"
            | "والا"
            | "یعنی"
            | "اصلا"
            | "واقعا"
            | "حتما"
    )
}

/// PT-33 + PT-34 + PT-35 (active in spoken subtitles when `subtitle_spoken` is true):
/// - PT-33: Trailing damma `ُ` -> ` و ` for fixed binomes & conjugated verbs, ` رو` for silent-`ه`/`ا`/`ی`, attached `و` otherwise.
/// - PT-34: Japanese honorifics hyphenated (`ساتو سان` -> `ساتو-سان`, `آنجی ساما` -> `آنجی-ساما`, `اونی‌چان` -> `اونی-چان`).
/// - PT-35: Spoken `انقدر`/`اِنقدر`/`این‌قدر`/`اینقدر` -> `انقد`, `اونقدر`/`اون‌قدر` -> `اونقد`.
pub fn normalize_subtitle_spoken(text: &str) -> (String, usize) {
    let mut total = 0_usize;
    let (s1, f1) = normalize_trailing_damma(text);
    total += f1;
    let (s2, f2) = normalize_jp_honorifics(&s1);
    total += f2;
    let (s3, f3) = normalize_enghadr(&s2);
    total += f3;
    (s3, total)
}

fn is_fixed_binome_base(base: &str) -> bool {
    matches!(
        base,
        "چرت" | "حل" | "زرت" | "قرض" | "خرت" | "دخل" | "گشت" | "پیت" | "جفت"
    )
}

fn is_conjugated_verb_base(base: &str) -> bool {
    let stripped = base.replace(ZWNJ, "");
    if (stripped.starts_with("می") || stripped.starts_with("نمی"))
        && ["م", "یم", "ید", "ند", "ن", "د", "ی"]
            .iter()
            .any(|end| stripped.ends_with(end))
        && stripped.chars().count() >= 4
    {
        return true;
    }
    matches!(
        stripped.as_str(),
        "کردم"
            | "دادم"
            | "رفتم"
            | "دیدم"
            | "گفتم"
            | "زدم"
            | "شدم"
            | "بودم"
            | "اومدم"
            | "آمدم"
            | "نشستم"
            | "گذاشتم"
            | "بردم"
            | "گرفتم"
            | "داشتم"
            | "خوردم"
            | "موندم"
            | "ماندم"
            | "شنیدم"
            | "پرسیدم"
            | "رسیدم"
            | "نرسیدم"
            | "کشیدم"
            | "نوشتم"
            | "خوندم"
            | "خواندم"
            | "ساختم"
            | "بستم"
            | "شستم"
            | "افتادم"
            | "ایستادم"
            | "فرستادم"
            | "فهمیدم"
            | "ترسیدم"
            | "خندیدم"
            | "برگشتم"
            | "بکنم"
            | "کنم"
            | "ندادم"
            | "هستم"
            | "هستیم"
            | "هستین"
            | "کردین"
            | "شدین"
            | "رفتین"
            | "بودین"
            | "گفتین"
            | "دیدین"
            | "دادین"
            | "زدین"
            | "گرفتین"
            | "داشتین"
            | "اومدین"
            | "خوردین"
            | "بشم"
            | "برم"
            | "بگم"
            | "بدم"
            | "بزنم"
            | "بگیرم"
            | "ببینم"
            | "شدن"
            | "کردن"
            | "رفتن"
            | "دادن"
            | "گفتن"
            | "دیدن"
            | "زدن"
            | "بودن"
            | "اومدن"
            | "آمدن"
            | "گرفتن"
            | "داشتن"
            | "بردن"
            | "خوردن"
            | "کشیدن"
            | "رسیدن"
            | "نرسیدن"
            | "افتادن"
            | "فهمیدن"
            | "ساختن"
            | "بستن"
            | "شستن"
            | "برگشتن"
    )
}

fn next_word_starts_with(chars: &[(usize, char)], mut idx: usize, prefix: &str) -> bool {
    while idx < chars.len() && (chars[idx].1.is_whitespace() || chars[idx].1 == ZWNJ) {
        idx += 1;
    }
    let rest: String = chars[idx..]
        .iter()
        .take(prefix.chars().count() + 4)
        .map(|&(_, c)| c)
        .filter(|&c| !is_diacritic(c))
        .collect();
    rest.starts_with(prefix)
}

fn normalize_trailing_damma(text: &str) -> (String, usize) {
    if !text.contains(DAMMA) {
        return (text.to_owned(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut fixes = 0_usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let (_, ch) = chars[i];
        if !is_persian_letter(ch) {
            out.push(ch);
            i += 1;
            continue;
        }
        let start = i;
        while i < len && (is_word_char(chars[i].1) || chars[i].1 == ZWNJ) {
            let cur = chars[i].1;
            i += 1;
            // Stop right after damma when followed by ZWNJ so binomes like `قرضُ‌قوله` split cleanly.
            if cur == DAMMA && i < len && chars[i].1 == ZWNJ {
                break;
            }
        }
        let word = &text[chars[start].0..chars.get(i).map_or(text.len(), |p| p.0)];
        if !word.ends_with(DAMMA) || (i < len && is_persian_letter(chars[i].1)) {
            out.push_str(word);
            continue;
        }
        let without_damma = &word[..word.len() - DAMMA.len_utf8()];
        let trimmed_zwnj = without_damma.trim_end_matches(ZWNJ);
        let base = strip_diacritics(trimmed_zwnj);
        let last = last_base_letter(&base);
        let is_dast_bal = base == "دست" && next_word_starts_with(&chars, i, "بال");
        if is_fixed_binome_base(&base) || is_dast_bal || is_conjugated_verb_base(&base) {
            // Consume any immediate ZWNJ after damma (e.g. `قرضُ‌قوله`, `زرتُ‌پرت`, `جفتُ‌جور`).
            while i < len && chars[i].1 == ZWNJ {
                i += 1;
            }
            out.push_str(trimmed_zwnj);
            out.push_str(" و");
            // Only insert trailing space when the next character is a Persian letter (never before `...` / `،` / `؟`).
            if i < len && is_persian_letter(chars[i].1) {
                out.push(' ');
            }
            fixes += 1;
        } else if (last == Some('ه') && !is_voiced_heh_stem(&base))
            || matches!(last, Some('ا' | 'ی'))
        {
            out.push_str(trimmed_zwnj);
            out.push_str(" رو");
            fixes += 1;
        } else if last == Some('و') {
            out.push_str(trimmed_zwnj);
            fixes += 1;
        } else {
            out.push_str(trimmed_zwnj);
            out.push('و');
            fixes += 1;
        }
    }

    (out, fixes)
}

fn is_jp_honorific(word: &str) -> bool {
    matches!(
        word,
        "ساما"
            | "سان"
            | "کون"
            | "تچان"
            | "چان"
            | "دونو"
            | "سنپای"
            | "سمپای"
            | "سنسی"
            | "سنسه"
    )
}

fn is_honorific_stop_name(base: &str) -> bool {
    matches!(
        base,
        "و" | "یا"
            | "که"
            | "تا"
            | "از"
            | "در"
            | "بر"
            | "به"
            | "با"
            | "را"
            | "هم"
            | "نه"
            | "اما"
            | "ولی"
            | "من"
            | "تو"
            | "او"
            | "ما"
            | "شما"
            | "این"
            | "آن"
            | "اون"
            | "یه"
            | "یک"
            | "دو"
            | "سه"
            | "چهار"
            | "پنج"
            | "بسیار"
            | "خیلی"
            | "همه"
            | "هیچ"
            | "هر"
            | "خود"
            | "بود"
            | "شد"
            | "گفت"
            | "کرد"
            | "داد"
            | "دارم"
            | "است"
            | "نیست"
            | "هست"
            | "برای"
            | "چون"
            | "اگر"
            | "اگه"
            | "مگر"
            | "مگه"
            | "فقط"
            | "حتی"
            | "مثل"
            | "پیش"
            | "پس"
            | "بین"
            | "روی"
            | "زیر"
            | "کنار"
            | "داخل"
            | "بیرون"
            | "درباره"
            | "راجع"
            | "ممنون"
            | "سلام"
            | "ببخشید"
            | "لطفا"
            | "چرا"
            | "کجا"
            | "چطور"
            | "چه"
            | "کی"
            | "چی"
            | "بله"
            | "خیر"
            | "بیا"
            | "برو"
            | "صبر"
            | "بگو"
            | "ببین"
            | "آقای"
            | "خانم"
    )
}

fn normalize_jp_honorifics(text: &str) -> (String, usize) {
    let candidates = [
        "ساما",
        "سان",
        "کون",
        "تچان",
        "چان",
        "دونو",
        "سنپای",
        "سمپای",
        "سنسی",
        "سنسه",
    ];
    if !candidates.iter().any(|h| text.contains(h)) {
        return (text.to_owned(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut fixes = 0_usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let (_, ch) = chars[i];
        if !is_persian_letter(ch) {
            out.push(ch);
            i += 1;
            continue;
        }
        let prev_is_word = i > 0 && is_word_char(chars[i - 1].1);
        let start = i;
        while i < len && is_word_char(chars[i].1) {
            i += 1;
        }
        let name = &text[chars[start].0..chars.get(i).map_or(text.len(), |p| p.0)];
        if prev_is_word {
            out.push_str(name);
            continue;
        }
        let mut sep_end = i;
        while sep_end < len && matches!(chars[sep_end].1, ' ' | '\t' | ZWNJ) {
            sep_end += 1;
        }
        if sep_end == i || sep_end >= len {
            out.push_str(name);
            continue;
        }
        let hon_start = sep_end;
        let mut hon_end = hon_start;
        while hon_end < len && is_word_char(chars[hon_end].1) {
            hon_end += 1;
        }
        let hon = &text[chars[hon_start].0..chars.get(hon_end).map_or(text.len(), |p| p.0)];
        let name_base = strip_diacritics(name);
        let hon_base = strip_diacritics(hon);
        if is_jp_honorific(&hon_base) && base_len(name) >= 2 && !is_honorific_stop_name(&name_base)
        {
            out.push_str(name);
            out.push('-');
            out.push_str(hon);
            fixes += 1;
            i = hon_end;
            continue;
        }
        out.push_str(name);
    }

    (out, fixes)
}

fn normalize_enghadr(text: &str) -> (String, usize) {
    if !text.contains("قدر") {
        return (text.to_owned(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut fixes = 0_usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let (_, ch) = chars[i];
        if !is_persian_letter(ch) {
            out.push(ch);
            i += 1;
            continue;
        }
        let prev_is_word = i > 0 && (is_word_char(chars[i - 1].1) || chars[i - 1].1 == ZWNJ);
        let start = i;
        while i < len && (is_word_char(chars[i].1) || chars[i].1 == ZWNJ) {
            i += 1;
        }
        let word = &text[chars[start].0..chars.get(i).map_or(text.len(), |p| p.0)];
        if prev_is_word {
            out.push_str(word);
            continue;
        }
        let base = strip_diacritics(word).replace(ZWNJ, "");
        match base.as_str() {
            "انقدر" | "اینقدر" => {
                out.push_str("انقد");
                fixes += 1;
            }
            "اونقدر" => {
                out.push_str("اونقد");
                fixes += 1;
            }
            _ => out.push_str(word),
        }
    }

    (out, fixes)
}
