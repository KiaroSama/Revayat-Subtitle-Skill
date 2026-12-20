use revayat_core::subtitle_formats::document::{self, Cue, Document};
use revayat_core::{
    runtime::{self, files},
    subtitle_formats::visible,
    workflow::{
        import::{self, ImportOptions},
        review, workspace,
    },
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::{fs, io::Write};
type Check = Result<(), String>;
const SRT: &str = "1\n00:00:01,000 --> 00:00:02,000\ninput\n";

fn ass(text: &str, headers: &str) -> Result<Document, String> {
    document::parse(
        &format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: 320\nPlayResY: 180\n{headers}\n[V4+ Styles]\nFormat: {}\nStyle: {}\n[Events]\nFormat: {}\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{text}\n",
            document::STYLE_FIELDS,
            document::DEFAULT_STYLE,
            document::ASS_FIELDS
        ),
        "ass",
    )
}

fn err<T: std::fmt::Debug>(result: Result<T, String>, expected: &str) {
    let error = result.expect_err(expected);
    assert!(
        error.contains(expected),
        "{error:?} must contain {expected:?}"
    );
}

#[test]
fn noncanonical_global_shadows_refuse_before_mutation() -> Check {
    for (base_header, donor_header) in [
        ("Kerning: yes\nkerning: no", "Kerning: no"),
        ("Kerning: yes\nKerning : no", "Kerning: no"),
        ("Kerning: yes\nKERNING: no", "Kerning: no"),
        ("Kerning: yes", "kerning: yes"),
    ] {
        let mut base = ass("Base", base_header)?;
        let donor = ass("Donor", donor_header)?;
        let before = (base.clone(), donor.clone());
        err(
            review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true),
            "settings",
        );
        assert_eq!((base, donor), before);
    }
    Ok(())
}

#[test]
fn matching_globals_and_empty_donor_are_accepted() -> Check {
    let headers = "Kerning: yes\nLayoutResX: 320\nLayoutResY: 180\nLanguage: fa";
    let mut base = ass("Base", headers)?;
    let donor = ass("Donor", headers)?;
    let merged = review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true)?;
    assert_eq!(merged[0].fields["style"], "s0002__Default");
    let incompatible = ass("Donor", "Kerning: no")?;
    let before = base.clone();
    assert!(review::donor(&mut base, &incompatible, vec![], "s0003", true)?.is_empty());
    assert_eq!(base, before);
    Ok(())
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Check {
    fs::write(path, bytes).map_err(|e| e.to_string())
}
fn prepare(inputs: &[PathBuf], work: &Path, encoding: &str) -> Result<Value, String> {
    import::prepare(
        inputs,
        work,
        &ImportOptions {
            series: "Authored audit",
            season: 1,
            encoding,
            glossary: None,
            language: "en",
            output_format: "ass",
        },
    )
}

#[test]
fn later_parent_excludes_its_own_generated_stage() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = root.path().join("input.srt");
    let work = root.path().join("work");
    write(&source, SRT)?;
    let project = prepare(&[source.clone(), root.path().into()], &work, "utf-8")?;
    let sources = project["sources"].as_array().ok_or("sources")?;
    assert_eq!(sources.len(), 2);
    assert!(
        sources
            .iter()
            .all(|s| s["origin"]["relative_path"] == "input.srt")
    );
    assert_eq!(
        fs::read(&source).map_err(|e| e.to_string())?,
        SRT.as_bytes()
    );
    assert_eq!(workspace::load(&work)?.documents.len(), 2);
    Ok(())
}

#[test]
fn repeated_directory_keeps_declared_root_ids() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    write(&root.path().join("input.srt"), SRT)?;
    let project = prepare(
        &vec![root.path().to_owned(); 3],
        &root.path().join("work"),
        "utf-8",
    )?;
    let ids: Vec<_> = project["sources"]
        .as_array()
        .ok_or("sources")?
        .iter()
        .map(|s| &s["origin"]["root_id"])
        .collect();
    assert_eq!(ids, ["input001", "input002", "input003"]);
    Ok(())
}

#[test]
fn zip_then_parent_keeps_member_provenance() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let archive = root.path().join("input.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&archive).map_err(|e| e.to_string())?);
    writer
        .start_file("nested/input.srt", zip::write::SimpleFileOptions::default())
        .map_err(|e| e.to_string())?;
    writer
        .write_all(SRT.as_bytes())
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    let project = prepare(
        &[archive, root.path().into()],
        &root.path().join("work"),
        "utf-8",
    )?;
    let sources = project["sources"].as_array().ok_or("sources")?;
    assert_eq!(sources.len(), 2);
    for s in sources {
        assert_eq!(s["origin"]["member"], "nested/input.srt");
        assert!(
            !s["name"]
                .as_str()
                .ok_or("name")?
                .contains(".subtitle-import-")
        );
    }
    Ok(())
}

#[test]
fn authored_stage_lookalike_is_not_excluded_by_name() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let authored = root.path().join(".subtitle-import-authored");
    fs::create_dir(&authored).map_err(|e| e.to_string())?;
    let source = authored.join("keep.srt");
    write(&source, SRT)?;
    let project = prepare(
        &[source, root.path().into()],
        &root.path().join("work"),
        "utf-8",
    )?;
    assert_eq!(project["sources"].as_array().ok_or("sources")?.len(), 2);
    assert!(
        project["sources"][1]["name"]
            .as_str()
            .ok_or("name")?
            .contains(".subtitle-import-authored/keep.srt")
    );
    Ok(())
}

#[test]
fn owned_stage_exclusion_is_a_path_boundary_and_handles_parent_segments() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let (owned, neighbor) = (
        root.path().join("stage"),
        root.path().join("stage-original"),
    );
    for dir in [&owned, &neighbor] {
        fs::create_dir(dir).map_err(|e| e.to_string())?;
        write(&dir.join("keep.srt"), SRT)?;
    }
    assert_eq!(
        import::input_candidates(&neighbor.join(".."), Some(&owned))?
            .iter()
            .map(|p| p.canonicalize())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
        [neighbor
            .join("keep.srt")
            .canonicalize()
            .map_err(|e| e.to_string())?]
    );
    assert!(import::input_candidates(&owned, Some(&owned))?.is_empty());
    Ok(())
}

#[test]
fn late_source_failure_preserves_originals_and_retry_inventory() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let (good, bad, work) = (
        root.path().join("good.srt"),
        root.path().join("invalid.srt"),
        root.path().join("work"),
    );
    write(&good, SRT)?;
    write(&bad, "not a subtitle")?;
    assert!(prepare(&[good.clone(), root.path().into()], &work, "utf-8").is_err());
    assert!(!work.exists());
    assert_eq!(fs::read(&good).map_err(|e| e.to_string())?, SRT.as_bytes());
    write(&bad, SRT)?;
    let project = prepare(&[good, root.path().into()], &work, "utf-8")?;
    assert_eq!(project["sources"].as_array().ok_or("sources")?.len(), 3);
    for entry in fs::read_dir(root.path()).map_err(|e| e.to_string())? {
        assert!(
            !entry
                .map_err(|e| e.to_string())?
                .file_name()
                .to_string_lossy()
                .starts_with(".subtitle-import-")
        );
    }
    Ok(())
}

#[test]
fn bounded_staging_lifetime_cleans_owned_directory() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let stage = workspace::stage(root.path(), ".owned-")?;
    let path = stage.path().to_owned();
    write(&path.join("data"), "Authored payload")?;
    drop(stage);
    assert!(!path.exists());
    Ok(())
}

macro_rules! breaks {
    ($($name:ident: ($tag:literal,$expected:literal)),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let text=format!("A{}B",$tag);
            assert_eq!(visible(text.clone(),"srt".into())?,$expected);
            let cue=document::srt_to_ass(Cue { text,start:1000,end:2000,..Cue::default() })?;
            assert_eq!(visible(cue.text,"ass".into())?,$expected);
            Ok(())
        }
    )+};
}
breaks! {
    plain_br: ("<br>","A\nB"),
    compact_self_closing_br: ("<br/>","A\nB"),
    spaced_self_closing_br: ("<br />","A\nB"),
    uppercase_br: ("<BR>","A\nB"),
    mixed_case_multi_space_br: ("<Br  />","A\nB"),
    trailing_space_br: ("<br/ >","A\nB"),
    attribute_br: ("<br class='line'>","A\nB"),
    tab_br_is_literal: ("<br\t>","A<br\t>B"),
    nbsp_br_is_literal: ("<br\u{a0}>","A<br\u{a0}>B"),
}

#[test]
fn text_encodings_import_without_losing_persian() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = SRT.replace("input", "سلام");
    let utf16 = source
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let mut cp1256 = SRT.as_bytes().to_vec();
    cp1256.splice(cp1256.len() - 6..cp1256.len() - 1, [0xd3, 0xe1, 0xc7, 0xe3]);
    for (encoding, raw) in [
        ("utf-8", source.into_bytes()),
        ("utf-16", [&[0xff, 0xfe][..], &utf16].concat()),
        ("utf-16-le", utf16),
        ("cp1256", cp1256),
    ] {
        let input = root.path().join(format!("{encoding}.srt"));
        let work = root.path().join(encoding);
        write(&input, &raw)?;
        prepare(&[input], &work, encoding)?;
        assert_eq!(
            workspace::load(&work)?.documents["s0001"].cues[0].text,
            "سلام"
        );
        assert_eq!(
            fs::read(work.join("sources/s0001.srt")).map_err(|e| e.to_string())?,
            raw
        );
    }
    Ok(())
}

macro_rules! text_only {
    ($($name:ident: $encoding:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let root=tempfile::tempdir().map_err(|e|e.to_string())?;
            let file=root.path().join("input.srt");
            let work=root.path().join("work");
            write(&file,SRT)?;
            err(prepare(&[file],&work,$encoding),"encoding");
            assert!(!work.exists());
            Ok(())
        }
    )+};
}
text_only! {
    base64_is_not_a_subtitle_codec: "base64",
    rot13_is_not_a_subtitle_codec: "rot13",
    hex_is_not_a_subtitle_codec: "hex",
    bz2_is_not_a_subtitle_codec: "bz2",
    zlib_is_not_a_subtitle_codec: "zlib",
}

#[test]
fn bounded_read_checks_numeric_limit_before_touching_missing_path() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = root.path().join("missing.json");
    err(
        runtime::read_limited(revayat_core::workflow::contract::path_marker(&path)?, -1),
        "limit",
    );
    write(&path, b"123")?;
    err(files::read_limited(&path, 2), "limit");
    assert_eq!(files::read_limited(&path, 3)?, b"123");
    Ok(())
}

#[test]
fn many_ass_sections_keep_order_and_reject_casefolded_duplicate() -> Check {
    let doc = ass("Visible", "")?;
    let mut source = document::serialize(&doc, &doc.cues, false)?;
    for i in 0..6000 {
        use std::fmt::Write;
        writeln!(source, "[Custom {i}]\nkey: value").map_err(|e| e.to_string())?;
    }
    let parsed = document::parse(&source, "ass")?;
    assert_eq!(parsed.sections.len(), 6003);
    assert_eq!(
        parsed.sections.last().ok_or("last section")?.0,
        "[Custom 5999]"
    );
    assert!(document::serialize(&parsed, &parsed.cues, false)?.contains("[Custom 5999]"));
    err(
        document::parse(&(source + "\n[CUSTOM 0]\n"), "ass"),
        "Repeated",
    );
    Ok(())
}

#[test]
fn p095_borrow_style_map() -> Check {
    let mut base = ass("base", "")?;
    let mut donor = ass(r"{\rDefault\rLonger}one{\rDefault} two", "")?;
    let mut style = donor.styles["Default"].clone();
    style[0] = "Longer".into();
    donor.styles.insert("Longer".into(), style);
    let before = donor.clone();
    let merged = review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true)?;
    assert_eq!(
        merged[0].text,
        r"{\rs0002__Default\rs0002__Longer}one{\rs0002__Default} two"
    );
    assert_eq!(donor, before);
    let mut broken = donor.cues.clone();
    broken[0].text = r"{\rMissing}text".into();
    let mut fresh = ass("base", "")?;
    err(
        review::donor(&mut fresh, &donor, broken, "s0002", true),
        "undefined style",
    );
    Ok(())
}
