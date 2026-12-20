//! Coverage for terminology file boundaries and the compatibility wire format.

use revayat_core::lookup;
use serde_json::json;
use std::fs;

#[test]
fn custom_bank_preserves_utf8_terms_and_reports_invalid_file_types() -> Result<(), String> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = root.path().join("editor's bank.tsv");
    fs::write(
        &path,
        "  # Authored glossary\r\n keep pace \t هم‌قدم باش / برس \t use for a person \r\nno-tab\r\nmissing\t\tbad\r\n",
    ).map_err(|e| e.to_string())?;
    assert_eq!(
        lookup::load(json!(path))?,
        json!([{"$tuple":["keep pace","هم‌قدم باش / برس","use for a person"]}])
    );
    let directory = root.path().join("editor's picks");
    fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let error = lookup::load(json!(directory)).unwrap_err();
    assert!(error.starts_with("IsADirectoryError: [Errno 21] Is a directory: \""));
    assert!(error.ends_with("editor's picks\""));
    fs::write(&path, b"invalid\t\xff").map_err(|e| e.to_string())?;
    assert!(
        lookup::load(json!(path))
            .unwrap_err()
            .starts_with("OSError:")
    );
    assert_eq!(
        lookup::load(json!({"$bytes":[65]})),
        Err("TypeError: Can't mix strings and bytes in path components".into())
    );
    assert!(lookup::load(json!(12)).unwrap_err().contains("not 'int'"));
    Ok(())
}

#[test]
fn english_pattern_keeps_acronym_case_and_escapes_editor_punctuation() -> Result<(), String> {
    assert_eq!(
        lookup::en_pattern(json!("  C++ \t API  "))?,
        json!({"$pattern":[r"\bC\+\+\s+API\b",0]})
    );
    assert_eq!(
        lookup::en_pattern(json!("red-flag"))?,
        json!({"$pattern":[r"\bred\-flag(?:es|s|ed|ing|d)?\b",2]})
    );
    assert!(
        lookup::en_pattern(json!(null))
            .unwrap_err()
            .contains("'NoneType' object")
    );
    assert!(
        lookup::find_en(json!([]), json!({"$bytes":[65]}))
            .unwrap_err()
            .contains("bytes-like object")
    );
    assert!(
        lookup::find_en(json!([]), json!(42))
            .unwrap_err()
            .contains("'int'")
    );
    Ok(())
}

#[test]
fn reverse_lookup_uses_membership_for_collections_and_only_the_first_translation()
-> Result<(), String> {
    let rows = json!({"$tuple":[{"$tuple":["greeting","سلام / درود","note"]}]});
    let result = json!([{"$tuple":["greeting","سلام / درود","note"]}]);
    assert_eq!(
        lookup::find_fa(rows.clone(), json!({"سلام":"key match"}))?,
        result
    );
    assert_eq!(
        lookup::find_fa(rows.clone(), json!({"$dict":[["سلام","key match"]]}))?,
        result
    );
    assert_eq!(
        lookup::find_fa(rows.clone(), json!({"$set":["سلام","درود"]}))?,
        result
    );
    assert_eq!(
        lookup::find_fa(rows.clone(), json!(["یک سلام", "درود"]))?,
        json!([])
    );
    assert!(
        lookup::find_fa(rows, json!(9))
            .unwrap_err()
            .contains("argument of type 'int' is not iterable")
    );
    assert!(
        lookup::find_fa(json!([["greeting",{"$bytes":[1]},"note"]]), json!("سلام"))
            .unwrap_err()
            .contains("bytes-like object is required")
    );
    assert!(
        lookup::find_fa(json!([["greeting", 8, "note"]]), json!("سلام"))
            .unwrap_err()
            .contains("attribute 'split'")
    );
    Ok(())
}

#[test]
fn malformed_lookup_rows_fail_before_any_partial_result() {
    assert!(
        lookup::find_en(json!([["term", "واژه", "first"], 9]), json!("term"))
            .unwrap_err()
            .contains("cannot unpack non-iterable int")
    );
    assert!(
        lookup::find_en(json!([["term", "واژه"]]), json!("term"))
            .unwrap_err()
            .contains("expected 3, got 2")
    );
    assert!(
        lookup::find_en(json!([["term", "واژه", "note", 4]]), json!("term"))
            .unwrap_err()
            .contains("too many values")
    );
    assert!(
        lookup::find_fa(json!(null), json!("واژه"))
            .unwrap_err()
            .contains("'NoneType' object is not iterable")
    );
}

#[test]
fn dedup_uses_compatibility_numeric_equality_and_keeps_the_first_record() -> Result<(), String> {
    let first = json!({"$dict":[[{"$num":"-0"},42],["annotation","first record"]]});
    let compound = json!([{"$tuple":[true,{"$int":"9007199254740993"}]},"first tuple"]);
    let hits = json!([
        first,
        [{"$float":"42.0"},"duplicate"],
        [42,"integer duplicate"],
        compound,
        [{"$tuple":[1.0,{"$int":"9007199254740993"}]},"tuple duplicate"],
        [{"$tuple":[1,{"$int":"9007199254740992"}]},"different exact integer"]
    ]);
    assert_eq!(
        lookup::dedup(hits)?,
        json!([first,compound,[{"$tuple":[1,{"$int":"9007199254740992"}]},"different exact integer"]])
    );
    assert_eq!(
        lookup::dedup(json!([[]])),
        Err("IndexError: list index out of range".into())
    );
    assert_eq!(
        lookup::dedup(json!([{"annotation":"invalid index"}])),
        Err("KeyError: 0".into())
    );
    assert_eq!(
        lookup::dedup(json!([[[1], "unhashable first column"]])),
        Err("TypeError: unhashable type: 'list'".into())
    );
    Ok(())
}

#[test]
fn bundled_banks_return_useful_glossary_and_idiom_context() -> Result<(), String> {
    let hits = lookup::lookup_text("Let's break the ice with my business partner.", false)?;
    let glossary = hits["glossary"].as_array().ok_or("glossary array")?;
    assert!(glossary.iter().any(|row| row["en"] == "business partner"
        && row["fa"] == "شریک تجاری"
        && row["note"].as_str().is_some_and(|note| !note.is_empty())));
    let idioms = hits["idioms"].as_array().ok_or("idiom array")?;
    assert!(
        idioms.iter().any(|row| row["en"] == "break the ice"
            && row["fa"] == "یخ مجلس را شکستن / سر صحبت را باز کردن")
    );
    let reverse = lookup::lookup_text("این کار مثل آب خوردن بود.", true)?;
    let idioms = reverse["idioms"].as_array().ok_or("idiom array")?;
    assert!(
        idioms
            .iter()
            .any(|row| row["en"] == "piece of cake" && row["fa"] == "مثل آب خوردن")
    );
    Ok(())
}

#[test]
fn p129_tsv_byte_order_mark() -> Result<(), String> {
    for bank in [
        "keep pace\t\u{0647}\u{0645}\u{06af}\u{0627}\u{0645}\r\nlater\u{feff}\tvalue\r\n",
        "# author\tnot a row\r\nkeep pace\t\u{0647}\u{0645}\u{06af}\u{0627}\u{0645}\r\n",
    ] {
        let signed = format!("\u{feff}{bank}");
        for (text, reverse) in [
            ("keep pace", false),
            ("\u{0647}\u{0645}\u{06af}\u{0627}\u{0645}", true),
            ("later\u{feff}", false),
        ] {
            assert_eq!(
                lookup::lookup_str(text, reverse, &signed)?,
                lookup::lookup_str(text, reverse, bank)?
            );
        }
    }
    Ok(())
}
