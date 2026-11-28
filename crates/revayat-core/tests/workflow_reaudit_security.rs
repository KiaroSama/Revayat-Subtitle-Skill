use revayat_core::{
    publication::publish_bytes,
    render::delivery,
    runtime::files,
    subtitle_formats::{document, visible},
    workflow::workspace,
};
use serde_json::json;
use std::{
    fs,
    io::{Cursor, Write},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
#[path = "support/reaudit_fixture.rs"]
mod fixture;
use fixture::{Check, SRT, built_dir, err, prepare, reviewed, write};

#[test]
fn defaults_to_ass_and_explicit_srt_remains_loadable() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path())?;
    let ass = workspace::build(&work, None)?;
    assert_eq!(ass["episodes"][0]["file"], "Sub/S01E01.ass");
    assert_eq!(
        ass["episodes"][0]["provenance"][0]["timing"]["conversion"],
        "floor-centisecond"
    );
    let doc = delivery::load_build(&built_dir(&ass)?)?.1;
    assert_eq!(doc["S01E01"].cues.len(), 1);
    assert_eq!(
        visible(doc["S01E01"].cues[0].text.clone(), "ass".into())?,
        "می‌روم."
    );
    let srt = workspace::build(&work, Some("srt"))?;
    assert_ne!(ass["identity"], srt["identity"]);
    assert_eq!(srt["episodes"][0]["file"], "Sub/S01E01.srt");
    assert_eq!(
        delivery::load_build(&built_dir(&srt)?)?.1["S01E01"].kind,
        "srt"
    );
    assert_eq!(
        workspace::read_record(&work, "project.json")?["output_format"],
        "ass"
    );
    Ok(())
}

#[test]
fn out_of_range_srt_refuses_without_publishing_work() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = root.path().join("large.srt");
    let work = root.path().join("work");
    let body = "1\n300000:00:00,000 --> 300000:00:01,000\nHello.\n";
    write(&input, body)?;
    err(prepare(&input, &work), "timestamp");
    assert!(!work.exists());
    assert_eq!(fs::read(input).map_err(|e| e.to_string())?, body.as_bytes());
    Ok(())
}

#[test]
fn changed_source_and_noncanonical_episode_are_refused() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path())?;
    let old = workspace::read_record(&work, "project.json")?;
    let mut invalid = old.clone();
    invalid["episodes"][0]["id"] = json!("S01E001");
    files::write_json(&work.join("project.json"), &invalid)?;
    err(workspace::build(&work, None), "canonical");
    files::write_json(&work.join("project.json"), &old)?;
    write(&work.join("sources/s0001.srt"), format!("{SRT}changed"))?;
    err(workspace::build(&work, None), "Source changed");
    assert!(!work.join("builds").exists());
    Ok(())
}

#[test]
fn modified_existing_glossary_is_not_silently_replaced() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let work = reviewed(root.path())?;
    let path = built_dir(&workspace::build(&work, None)?)?.join("glossary.json");
    let changed = json!({"series":"Not the reviewed glossary"});
    files::write_json(&path, &changed)?;
    err(workspace::build(&work, None), "glossary");
    assert_eq!(files::read_json(&path, 8192)?, changed);
    Ok(())
}

fn archived(method: CompressionMethod) -> Result<Vec<u8>, String> {
    if method == CompressionMethod::Lzma {
        // ZIP method 14 is decoded by zip, but its writer cannot produce it.
        return b"504b03043f0002000e00000021004ccc2adc59000000640000000b000000657069736f64652e737274090405005d00008000001882825c0c662cddc06df6d685aabae45913fcabbbbc374ce8fdf42f7bdad0ca2897c44c1717ca647dcb3027f5012b72f1935083a96796633351dc034ae8a1650256b1439d25b484ab8fff6570c000504b01023f003f0002000e00000021004ccc2adc59000000640000000b0000000000000000000000800100000000657069736f64652e737274504b0506000000000100010039000000820000000000"
            .as_chunks::<2>().0.iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).map_err(|e| e.to_string())?, 16).map_err(|e| e.to_string()))
            .collect();
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "episode.srt",
        SimpleFileOptions::default().compression_method(method),
    )
    .map_err(|e| e.to_string())?;
    zip.write_all(SRT.as_bytes()).map_err(|e| e.to_string())?;
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

macro_rules! zip_methods {
    ($($name:ident: $method:ident),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let root=tempfile::tempdir().map_err(|e|e.to_string())?;
            let archive=root.path().join("subtitle.zip");
            let work=root.path().join("work");
            let raw=archived(CompressionMethod::$method)?;
            write(&archive,&raw)?;
            let result=prepare(&archive,&work)?;
            assert_eq!(result["sources"][0]["origin"]["member"],"episode.srt");
            assert_eq!(fs::read(work.join("sources/s0001.srt")).map_err(|e|e.to_string())?,SRT.as_bytes());
            assert_eq!(fs::read(&archive).map_err(|e|e.to_string())?,raw);
            Ok(())
        }
    )+};
}
zip_methods! { stored_zip_imports: Stored, deflate_zip_imports: Deflated, bzip2_zip_imports: Bzip2, lzma_zip_imports: Lzma }

macro_rules! invalid_streams {
    ($($name:ident: ($method:ident, $offset:literal, $byte:literal)),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let root = tempfile::tempdir().map_err(|e| e.to_string())?;
            let mut bytes = archived(CompressionMethod::$method)?;
            let data = 30
                + usize::from(u16::from_le_bytes([bytes[26], bytes[27]]))
                + usize::from(u16::from_le_bytes([bytes[28], bytes[29]]));
            bytes[data + $offset] = $byte;
            let archive = root.path().join("corrupt.zip");
            let work = root.path().join("work");
            write(&archive, &bytes)?;
            let error = prepare(&archive,&work).expect_err("corrupt compressed stream");
            assert!(error.contains("compressed stream") && !error.contains("Traceback"),"{error}");
            assert!(!work.exists());
            assert_eq!(fs::read(archive).map_err(|e| e.to_string())?, bytes);
            Ok(())
        }
    )+};
}
invalid_streams! {
    corrupt_deflate_member_leaves_no_workspace: (Deflated, 0, 7),
    corrupt_bzip2_member_leaves_no_workspace: (Bzip2, 0, 0),
    corrupt_lzma_member_leaves_no_workspace: (Lzma, 4, 255),
}

#[test]
fn unsupported_zip_compression_is_reported_before_publication() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = root.path().join("unsupported.zip");
    let work = root.path().join("work");
    let mut bytes = archived(CompressionMethod::Stored)?;
    let central = bytes
        .windows(4)
        .position(|s| s == b"PK\x01\x02")
        .ok_or("central directory")?;
    bytes[8..10].copy_from_slice(&98_u16.to_le_bytes());
    bytes[central + 10..central + 12].copy_from_slice(&98_u16.to_le_bytes());
    write(&path, &bytes)?;
    err(prepare(&path, &work), "Unsupported ZIP compression");
    assert!(!work.exists());
    Ok(())
}

#[test]
fn no_clobber_publication_is_retryable_after_destination_is_free() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = root.path().join("archive.zip");
    write(&path, b"owned by caller")?;
    assert!(publish_bytes(&path, b"complete").is_err());
    assert_eq!(
        fs::read(&path).map_err(|e| e.to_string())?,
        b"owned by caller"
    );
    fs::remove_file(&path).map_err(|e| e.to_string())?;
    publish_bytes(&path, b"complete").map_err(|e| e.to_string())?;
    assert_eq!(fs::read(&path).map_err(|e| e.to_string())?, b"complete");
    Ok(())
}

#[test]
fn out_of_range_ass_refuses_without_publishing_work() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = root.path().join("large.ass");
    let work = root.path().join("work");
    let body = format!(
        "[Script Info]\nScriptType: v4.00+\n[V4+ Styles]\nFormat: {}\nStyle: {}\n[Events]\nFormat: {}\nDialogue: 0,300000:00:00.00,300000:00:01.00,Default,,0,0,0,,Hello.\n",
        document::STYLE_FIELDS,
        document::DEFAULT_STYLE,
        document::ASS_FIELDS
    );
    write(&input, &body)?;
    err(prepare(&input, &work), "timestamp");
    assert!(!work.exists());
    assert_eq!(fs::read(input).map_err(|e| e.to_string())?, body.as_bytes());
    Ok(())
}
