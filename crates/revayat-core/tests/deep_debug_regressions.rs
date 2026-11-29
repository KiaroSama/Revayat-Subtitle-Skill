#![forbid(unsafe_code)]

use revayat_core::{markup, runtime::files};
use serde_json::json;
use std::{fs, path::Path};

#[cfg(unix)]
fn create_file_symlink(target: &Path, link: &Path) -> Result<bool, String> {
    std::os::unix::fs::symlink(target, link)
        .map(|()| true)
        .map_err(|error| error.to_string())
}

#[cfg(windows)]
fn create_file_symlink(target: &Path, link: &Path) -> Result<bool, String> {
    match std::os::windows::fs::symlink_file(target, link) {
        Ok(()) => Ok(true),
        // ERROR_PRIVILEGE_NOT_HELD (1314) when Developer Mode / SeCreateSymbolicLinkPrivilege is off.
        Err(error) if error.raw_os_error() == Some(1314) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

#[test]
fn read_json_rejects_symlinks_and_dangling_links_verbatim() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let target = dir.path().join("target.json");
    fs::write(&target, br#"{"ok":true}"#).map_err(|error| error.to_string())?;

    let valid_link = dir.path().join("valid-link.json");
    if !create_file_symlink(&target, &valid_link)? {
        return Ok(());
    }
    let valid_err = files::read_json(&valid_link, 1024).unwrap_err();
    assert!(
        valid_err.contains("symbolic links and reparse points"),
        "expected symlink rejection, got: {valid_err}"
    );

    let dangling_link = dir.path().join("dangling-link.json");
    let missing = dir.path().join("does-not-exist.json");
    if !create_file_symlink(&missing, &dangling_link)? {
        return Ok(());
    }
    let dangling_err = files::read_json(&dangling_link, 1024).unwrap_err();
    assert!(
        dangling_err.contains("symbolic links and reparse points"),
        "expected dangling symlink rejection, got: {dangling_err}"
    );
    Ok(())
}

#[test]
fn html_font_scanner_recovers_after_decimal_ref_followed_by_hex_letter() -> Result<(), String> {
    let first = markup::srt_font_names(r#"&#123a<font face="Vazir">hi</font>"#.into())?;
    assert_eq!(first, json!({"$set": ["Vazir"]}));

    let second =
        markup::srt_font_names(r#"<font face="A">x</font>&#10f<font face="B">y</font>"#.into())?;
    assert_eq!(second, json!({"$set": ["A", "B"]}));

    let third =
        markup::srt_font_names(r#"<title>&#10a</title><font face="Vazir">hi</font>"#.into())?;
    assert_eq!(third, json!({"$set": ["Vazir"]}));
    Ok(())
}
