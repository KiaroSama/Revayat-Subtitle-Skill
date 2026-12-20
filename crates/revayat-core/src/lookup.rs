//! Matches terminology from the bundled English and Persian banks.

#![forbid(unsafe_code)]

use crate::workflow::contract::lookup_python_type as py_type;
use fancy_regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
    sync::{LazyLock, Mutex},
};

const DATA: &str = "voice/persian/scripts/data";
const SUFFIX: &str = "(?:es|s|ed|ing|d)?";
// Python's word characters are Unicode letters, numbers, and underscore.
const BOUNDARY: &str = r"(?:(?<![\pL\pN_])(?=[\pL\pN_])|(?<=[\pL\pN_])(?![\pL\pN_]))";

fn space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

fn trim(text: &str) -> &str {
    text.trim_matches(space)
}

fn marker<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().filter(|map| map.len() == 1)?.get(key)
}

fn items(value: &Value) -> Option<Vec<Value>> {
    match py_type(value) {
        "str" => Some(value.as_str()?.chars().map(|c| json!(c)).collect()),
        "list" => value.as_array().cloned(),
        "dict" => match marker(value, "$dict") {
            Some(pairs) => Some(
                pairs
                    .as_array()?
                    .iter()
                    .map(|pair| pair[0].clone())
                    .collect(),
            ),
            None => Some(value.as_object()?.keys().map(|key| json!(key)).collect()),
        },
        "tuple" => marker(value, "$tuple")?.as_array().cloned(),
        "bytes" => marker(value, "$bytes")?.as_array().cloned(),
        "set" => marker(value, "$set")?.as_array().cloned(),
        _ => None,
    }
}

fn iterable(value: &Value) -> Result<Vec<Value>, String> {
    items(value).ok_or_else(|| format!("TypeError: '{}' object is not iterable", py_type(value)))
}

fn triple(row: &Value) -> Result<[Value; 3], String> {
    let row = items(row).ok_or_else(|| {
        format!(
            "TypeError: cannot unpack non-iterable {} object",
            py_type(row)
        )
    })?;
    row.try_into().map_err(|row: Vec<Value>| match row.len() {
        count if count < 3 => {
            format!("ValueError: not enough values to unpack (expected 3, got {count})")
        }
        _ => "ValueError: too many values to unpack (expected 3)".into(),
    })
}

fn truthy(value: &Value) -> bool {
    match py_type(value) {
        "NoneType" => false,
        "bool" | "int" | "float" => number_key(value) != "0",
        _ => items(value).is_none_or(|items| !items.is_empty()),
    }
}

pub fn load(fname: serde_json::Value) -> Result<serde_json::Value, String> {
    let fname = fname.as_str().ok_or_else(|| match py_type(&fname) {
        "bytes" => "TypeError: Can't mix strings and bytes in path components".into(),
        kind => format!(
            "TypeError: join() argument must be str, bytes, or os.PathLike object, not '{kind}'"
        ),
    })?;
    load_bank(fname).map(|entries| Value::Array(entries.iter().map(LookupEntry::marked).collect()))
}

fn load_bank(fname: &str) -> Result<Vec<LookupEntry>, String> {
    let path = if Path::new(fname).is_absolute() {
        Some(Path::new(fname).to_path_buf())
    } else {
        crate::runtime::assets::find_file(&Path::new(DATA).join(fname))
    };
    if let Some(path) = path.filter(|path| path.exists()) {
        const MAX_BANK_BYTES: u64 = 16 * 1024 * 1024;
        let read = || {
            let mut options = fs::OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
            }
            let file = options.open(&path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::PermissionDenied && path.is_dir() {
                    std::io::Error::from(std::io::ErrorKind::IsADirectory)
                } else {
                    error
                }
            })?;
            let meta = file.metadata()?;
            if meta.is_dir() {
                return Err(std::io::Error::from(std::io::ErrorKind::IsADirectory));
            }
            if !meta.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Terminology bank must be a regular file",
                ));
            }
            let mut bytes = Vec::new();
            file.take(MAX_BANK_BYTES + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_BANK_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::FileTooLarge,
                    "Terminology bank exceeds the 16 MiB limit",
                ));
            }
            String::from_utf8(bytes).map_err(std::io::Error::other)
        };
        return read().map(|text| bank_rows(&text)).map_err(|error| {
            let (kind, errno, detail) = match error.kind() {
                std::io::ErrorKind::PermissionDenied => {
                    ("PermissionError", 13, "Permission denied")
                }
                std::io::ErrorKind::IsADirectory => ("IsADirectoryError", 21, "Is a directory"),
                std::io::ErrorKind::NotFound => {
                    ("FileNotFoundError", 2, "No such file or directory")
                }
                std::io::ErrorKind::FileTooLarge => return format!("ValueError: {error}"),
                _ => return format!("OSError: {error}"),
            };
            let path = path.to_string_lossy();
            let quote = if path.contains('\'') && !path.contains('"') {
                '"'
            } else {
                '\''
            };
            let escaped = path
                .replace('\\', "\\\\")
                .replace(quote, &format!("\\{quote}"));
            format!("{kind}: [Errno {errno}] {detail}: {quote}{escaped}{quote}")
        });
    }
    let built_in = match fname {
        "idioms.tsv" => {
            include_str!("../../../skills/revayat-subtitle/voice/persian/scripts/data/idioms.tsv")
        }
        "glossary.tsv" => {
            include_str!("../../../skills/revayat-subtitle/voice/persian/scripts/data/glossary.tsv")
        }
        _ => "",
    };
    Ok(bank_rows(built_in))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupEntry {
    pub en: String,
    pub fa: String,
    pub note: String,
}

impl LookupEntry {
    fn marked(&self) -> Value {
        json!({"$tuple": [&self.en, &self.fa, &self.note]})
    }
}

fn bank_rows(content: &str) -> Vec<LookupEntry> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    content
        .split(['\r', '\n'])
        .filter(|line| !line.trim_start_matches(space).starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split('\t').map(trim);
            let (en, fa) = (parts.next()?, parts.next()?);
            (!en.is_empty() && !fa.is_empty()).then(|| LookupEntry {
                en: en.to_owned(),
                fa: fa.to_owned(),
                note: parts.next().unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

fn phrase_str(phrase: &Value) -> Result<&str, String> {
    phrase.as_str().ok_or_else(|| {
        format!(
            "AttributeError: '{}' object has no attribute 'strip'",
            py_type(phrase)
        )
    })
}

fn pattern_parts(text: &str) -> (Vec<&str>, bool, bool) {
    let words: Vec<_> = text.split(space).filter(|s| !s.is_empty()).collect();
    let last = words.last().copied().unwrap_or_default();
    let case_sensitive = last.chars().any(char::is_uppercase)
        && last
            .chars()
            .all(|c| c.is_uppercase() || (!c.is_lowercase() && c.to_lowercase().eq([c])));
    (
        words,
        case_sensitive,
        !case_sensitive && last.chars().count() > 2,
    )
}

pub fn en_pattern(phrase: serde_json::Value) -> Result<serde_json::Value, String> {
    let (words, exact, inflect) = pattern_parts(phrase_str(&phrase)?);
    // Python re.escape and Rust regex::escape differ for this public pattern.
    let words: Vec<String> = words
        .into_iter()
        .map(|word| {
            let mut escaped = String::new();
            for c in word.chars() {
                if "()[]{}?*+-|^$\\.&~#".contains(c) {
                    escaped.push('\\');
                }
                escaped.push(c);
            }
            escaped
        })
        .collect();
    let suffix = if inflect { SUFFIX } else { "" };
    let pattern = format!(r"\b{}{suffix}\b", words.join(r"\s+"));
    Ok(json!({"$pattern": [pattern, if exact { 0 } else { 2 }]}))
}

fn compile_matcher(phrase: &str) -> Result<Regex, String> {
    static CACHE: LazyLock<Mutex<HashMap<String, Regex>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = CACHE.lock()
        && let Some(regex) = cache.get(phrase)
    {
        return Ok(regex.clone());
    }
    let (words, exact, inflect) = pattern_parts(phrase);
    let words: Vec<_> = words
        .into_iter()
        .map(|word| {
            if exact {
                return regex::escape(word);
            }
            word.chars()
                .map(|c| match c {
                    'I' | 'i' | 'İ' | 'ı' => "[Iiİı]".into(),
                    _ => regex::escape(c.encode_utf8(&mut [0; 4])),
                })
                .collect::<String>()
        })
        .collect();
    let suffix = if inflect {
        SUFFIX.replace('i', "[Iiİı]")
    } else {
        String::new()
    };
    let flags = if exact { "" } else { "(?i)" };
    let regex = Regex::new(&format!(
        "{flags}{BOUNDARY}{}{suffix}{BOUNDARY}",
        words.join(" +")
    ))
    .map_err(|error| format!("RuntimeError: {error}"))?;
    if phrase.len() <= 1024
        && let Ok(mut cache) = CACHE.lock()
        && cache.len() < 1024
    {
        cache.insert(phrase.to_owned(), regex.clone());
    }
    Ok(regex)
}

fn english_input(text: &str) -> (String, Option<String>) {
    let normalized = text
        .split(space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // Include the folds that can match ASCII letters in the regex.
    let folded = (normalized.len() <= 64 * 1024).then(|| {
        normalized
            .chars()
            .map(|c| match c {
                'İ' | 'ı' => 'i',
                'K' => 'k',
                'ſ' => 's',
                _ => c.to_ascii_lowercase(),
            })
            .collect::<String>()
    });
    (normalized, folded)
}

fn matches_english(phrase: &str, normalized: &str, folded: Option<&str>) -> Result<bool, String> {
    if let Some(folded) = folded
        && phrase.len() <= 128
        && phrase
            .trim_matches(space)
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte.is_ascii_whitespace())
    {
        let mut words = phrase.split(space).filter(|word| !word.is_empty());
        if words.clone().count() <= 6
            && words.any(|word| !folded.contains(&word.to_ascii_lowercase()))
        {
            return Ok(false);
        }
    }
    compile_matcher(phrase)?
        .is_match(normalized)
        .map_err(|error| format!("RuntimeError: {error}"))
}

pub fn find_en(
    rows: serde_json::Value,
    text: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let text = text.as_str().ok_or_else(|| match py_type(&text) {
        "bytes" => "TypeError: cannot use a string pattern on a bytes-like object".into(),
        kind => format!("TypeError: expected string or bytes-like object, got '{kind}'"),
    })?;
    let (normalized, folded) = english_input(text);
    let mut hits = Vec::new();
    for row in iterable(&rows)? {
        let [en, fa, note] = triple(&row)?;
        if matches_english(phrase_str(&en)?, &normalized, folded.as_deref())? {
            hits.push(json!({"$tuple": [en, fa, note]}));
        }
    }
    Ok(json!(hits))
}

pub fn find_fa(
    rows: serde_json::Value,
    text: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut hits = Vec::new();
    for row in iterable(&rows)? {
        let [en, fa, note] = triple(&row)?;
        if !truthy(&fa) {
            continue;
        }
        let translation = fa.as_str().ok_or_else(|| match py_type(&fa) {
            "bytes" => "TypeError: a bytes-like object is required, not 'str'".into(),
            kind => format!("AttributeError: '{kind}' object has no attribute 'split'"),
        })?;
        let phrase = trim(
            translation
                .split_once('/')
                .map_or(translation, |(first, _)| first),
        );
        if phrase.is_empty() {
            continue;
        }
        let found = match py_type(&text) {
            "str" => text.as_str().is_some_and(|s| s.contains(phrase)),
            "bytes" => return Err("TypeError: a bytes-like object is required, not 'str'".into()),
            kind => items(&text)
                .ok_or_else(|| format!("TypeError: argument of type '{kind}' is not iterable"))?
                .iter()
                .any(|item| item.as_str() == Some(phrase)),
        };
        if found {
            hits.push(json!({"$tuple": [en, fa, note]}));
        }
    }
    Ok(json!(hits))
}

fn number_key(value: &Value) -> String {
    if let Some(b) = value.as_bool() {
        return u8::from(b).to_string();
    }
    if let Some(i) = marker(value, "$int").and_then(Value::as_str) {
        return i.into();
    }
    if let Some(n) = value.as_number().filter(|n| !n.is_f64()) {
        return n.to_string();
    }
    let float = value.as_f64().or_else(|| {
        marker(value, "$float")
            .or_else(|| marker(value, "$num"))?
            .as_str()?
            .parse()
            .ok()
    });
    match float {
        Some(0.0) => "0".into(),
        Some(x) if x.is_finite() && x.fract() == 0.0 => format!("{x:.0}"),
        Some(x) => x.to_string(),
        None => value.to_string(),
    }
}

fn hashable(value: &Value) -> Result<Value, String> {
    match py_type(value) {
        "list" | "set" | "dict" => Err(format!("TypeError: unhashable type: '{}'", py_type(value))),
        "bool" | "float" | "int" => Ok(json!({"$number": number_key(value)})),
        "tuple" => {
            let values = value["$tuple"]
                .as_array()
                .into_iter()
                .flatten()
                .map(hashable)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(json!({"$tuple": values}))
        }
        _ => Ok(value.clone()),
    }
}

pub fn dedup(hits: serde_json::Value) -> Result<serde_json::Value, String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for hit in iterable(&hits)? {
        let key = match py_type(&hit) {
            "dict" => marker(&hit, "$dict")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|pair| {
                    matches!(py_type(&pair[0]), "bool" | "float" | "int")
                        && number_key(&pair[0]) == "0"
                })
                .map(|pair| pair[1].clone())
                .ok_or("KeyError: 0")?,
            kind @ ("str" | "list" | "tuple" | "bytes") => items(&hit)
                .and_then(|items| items.into_iter().next())
                .ok_or_else(|| {
                    let kind = if kind == "str" { "string" } else { kind };
                    format!("IndexError: {kind} index out of range")
                })?,
            kind => return Err(format!("TypeError: '{kind}' object is not subscriptable")),
        };
        if seen.insert(hashable(&key)?.to_string()) {
            out.push(hit);
        }
    }
    Ok(json!(out))
}

/// Search a bundled terminology bank or an absolute UTF-8 TSV path.
pub fn lookup_str(text: &str, reverse: bool, bank: &str) -> Result<Vec<LookupEntry>, String> {
    let english = (!reverse).then(|| english_input(text));
    let mut hits = Vec::new();
    let mut seen = HashSet::new();
    for row in load_bank(bank)? {
        let found = if let Some((normalized, folded)) = &english {
            matches_english(&row.en, normalized, folded.as_deref())?
        } else {
            let phrase = trim(
                row.fa
                    .split_once('/')
                    .map_or(row.fa.as_str(), |(first, _)| first),
            );
            !phrase.is_empty() && text.contains(phrase)
        };
        if found && seen.insert(row.en.clone()) {
            hits.push(row);
        }
    }
    Ok(hits)
}

/// Return both bundled terminology banks in the CLI's JSON shape.
pub fn lookup_text(text: &str, reverse: bool) -> Result<Value, String> {
    let mut result = serde_json::Map::new();
    for (label, filename) in [("idioms", "idioms.tsv"), ("glossary", "glossary.tsv")] {
        let entries = lookup_str(text, reverse, filename)?;
        result.insert(
            label.into(),
            Value::Array(
                entries
                    .into_iter()
                    .map(|row| json!({"en":row.en,"fa":row.fa,"note":row.note}))
                    .collect(),
            ),
        );
    }
    Ok(Value::Object(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn custom_bank_read_has_a_fixed_byte_budget() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("bank.tsv");
        fs::File::create(&path)?.set_len(16 * 1024 * 1024 + 1)?;
        let path = path.to_str().ok_or("UTF-8 fixture path")?;
        assert!(
            lookup_str("terms", false, path)
                .unwrap_err()
                .contains("16 MiB")
        );
        Ok(())
    }

    #[test]
    fn finds_inflected_phrases_without_matching_inside_words() -> Result<(), String> {
        let rows = json!([["business partner", "شریک", ""], ["AI", "هوش", ""]]);
        let result = find_en(
            rows,
            json!("xAI ai Business\u{1c}Partners; xbusiness partner"),
        )?;
        assert_eq!(
            result,
            json!([{"$tuple": ["business partner", "شریک", ""]}])
        );
        Ok(())
    }

    #[test]
    fn english_lookup_preserves_exact_regex_matches_and_errors() -> Result<(), String> {
        let phrases = [
            "business partner",
            "office",
            "keep silent",
            "AI",
            "a+b (ok)",
            "Straße",
            "İstanbul",
            "\u{1c}",
            "foo bar",
        ];
        let rows = json!(phrases.map(|phrase| [phrase, "translation", "note"]));
        for text in [
            "Business\u{1c}Partners; offıce, OFFİCE; Keep ſilent; AI ai; a+b (ok)z STRAẞE İstanbul",
            "xoffice keep; silent; business; partner; \u{a0}foo\u{ad}bar\u{202f}",
            "",
        ] {
            let normalized = text
                .split(space)
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let mut expected = Vec::new();
            for phrase in phrases {
                if compile_matcher(phrase)?
                    .is_match(&normalized)
                    .map_err(|e| e.to_string())?
                {
                    expected.push(json!({"$tuple": [phrase, "translation", "note"]}));
                }
            }
            assert_eq!(find_en(rows.clone(), json!(text))?, json!(expected));
        }
        assert!(
            find_en(json!([[null, "translation", "note"]]), json!(""))
                .is_err_and(|error| error.contains("has no attribute 'strip'"))
        );
        let text = "x".repeat(1_000_001);
        assert!(
            find_en(json!([["absent", "translation", "note"]]), json!(text))
                .is_err_and(|error| error.contains("backtracking"))
        );
        Ok(())
    }

    #[test]
    fn reverse_matches_first_translation_and_dedup_keeps_first_hit() -> Result<(), String> {
        let rows = json!([["a", "سلام / درود", 1], ["a", "سلام", 2]]);
        let hits = find_fa(rows.clone(), json!("درود سلام"))?;
        assert_eq!(dedup(hits)?, json!([{"$tuple": ["a", "سلام / درود", 1]}]));
        assert_eq!(find_fa(rows, json!("درود"))?, json!([]));
        Ok(())
    }

    #[test]
    fn loads_the_bundled_bank() -> Result<(), String> {
        let rows = load(json!("idioms.tsv"))?;
        assert!(rows.as_array().is_some_and(|rows| !rows.is_empty()));
        assert_eq!(load(json!("not-a-term-bank.tsv"))?, json!([]));
        Ok(())
    }
}
