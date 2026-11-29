use flate2::read::DeflateDecoder;
use revayat_core::{
    render::{delivery, renderer, sampling},
    runtime::files::write_json,
    workflow::workspace::{digest, read_record},
};
use serde_json::json;
use std::{
    fs::{self, File},
    io::{self as std_io, Read},
    path::Path,
};
#[path = "support/render_fixture.rs"]
mod fixture;
use fixture::{
    EPISODE, edition, episode, frame_pixels, inspect, io, one_edition, paint, path, receipt,
    refuses,
};

#[test]
fn rejects_invalid_episode_without_publishing_render_evidence() -> Result<(), String> {
    let (_root, _work, output) = one_edition()?;
    for invalid in ["S01E99", "../S01E01", "s01e01"] {
        refuses(
            renderer::render(&output, invalid, None, None, None, false),
            "Episode ID is not in this build",
        );
    }
    assert!(!output.join("renders").exists());
    Ok(())
}

#[test]
fn rejects_legacy_and_modified_builds_before_rendering() -> Result<(), String> {
    let (_root, _work, output) = one_edition()?;
    let manifest_path = output.join("manifest.json");
    let manifest = read_record(&output, "manifest.json")?;
    let mut legacy = manifest.clone();
    legacy["version"] = json!(1);
    write_json(&manifest_path, &legacy)?;
    refuses(paint(&output, false), "Legacy build");
    write_json(&manifest_path, &manifest)?;
    let file = output.join(path(&manifest["episodes"][0]["file"])?);
    fs::write(file, "Changed!").map_err(io)?;
    refuses(paint(&output, false), "Built subtitle changed");
    assert!(!output.join("renders").exists());
    Ok(())
}

#[test]
fn rejects_oversized_fonts_without_replacing_the_review() -> Result<(), String> {
    let (root, _work, output) = one_edition()?;
    paint(&output, false)?;
    inspect(&output)?;
    let review = output.join("renders/S01E01.json");
    let previous = fs::read(&review).map_err(io)?;
    let fonts = root.path().join("fonts");
    fs::create_dir(&fonts).map_err(io)?;
    let font = fonts.join("oversized.ttf");
    let size = delivery::MAX_FONT_BYTES + 1;
    File::create(&font)
        .and_then(|f| f.set_len(size))
        .map_err(io)?;
    refuses(
        renderer::render(&output, EPISODE, None, None, Some(&fonts), false),
        "file-size limit",
    );
    assert_eq!(fs::metadata(font).map_err(io)?.len(), size);
    assert_eq!(fs::read(&review).map_err(io)?, previous);
    assert_eq!(delivery::qa(&output)?["ok"], true);
    Ok(())
}

#[test]
fn failed_render_preserves_review_and_retry_requires_fresh_inspection() -> Result<(), String> {
    let (_root, _work, output) = one_edition()?;
    let initial = paint(&output, false)?;
    let record = inspect(&output)?;
    let frame = path(&initial["frames"][0]["file"])?;
    let before = [
        Path::new("renders/S01E01.json"),
        path(&record["receipt_file"])?,
        frame,
    ]
    .map(|p| (output.join(p), fs::read(output.join(p))));
    let subtitle = output.join(path(&episode(&output)?["file"])?);
    let original = fs::read(&subtitle).map_err(io)?;
    let mut changed = original.clone();
    changed[0] ^= 1;
    fs::write(&subtitle, changed).map_err(io)?;
    refuses(paint(&output, false), "Built subtitle changed");
    for (file, bytes) in before {
        assert_eq!(fs::read(file).map_err(io)?, bytes.map_err(io)?);
    }
    fs::write(subtitle, original).map_err(io)?;
    assert_eq!(delivery::qa(&output)?["ok"], true);
    let fresh = paint(&output, false)?;
    assert_ne!(fresh["frames"][0]["file"], initial["frames"][0]["file"]);
    assert!(
        fresh["frames"]
            .as_array()
            .ok_or("expected frames")?
            .iter()
            .all(|f| f["reviewed"] == false)
    );
    refuses(delivery::qa(&output), "Inspect every");
    Ok(())
}

#[test]
fn old_sampler_requires_rerender_without_editing_sources_or_worksheets() -> Result<(), String> {
    let (_root, work, output) = one_edition()?;
    let files = [
        work.join("sources/s0001.ass"),
        work.join("worksheets/s0001.json"),
    ];
    let before = files.each_ref().map(fs::read);
    let evidence = paint(&output, false)?;
    let mut receipt = receipt(&output, &evidence)?;
    let mut review = inspect(&output)?;
    let receipt_file = output.join(path(&review["receipt_file"])?);
    receipt["recipe"]["sampler"] = json!(sampling::SAMPLER_VERSION - 1);
    write_json(&receipt_file, &receipt)?;
    review["receipt_sha256"] = json!(digest(&fs::read(receipt_file).map_err(io)?));
    write_json(&output.join("renders/S01E01.json"), &review)?;
    refuses(delivery::qa(&output), "recipe changed");
    assert_eq!(edition(&work)?, output);
    paint(&output, false)?;
    inspect(&output)?;
    assert_eq!(delivery::qa(&output)?["ok"], true);
    for (file, bytes) in files.into_iter().zip(before) {
        assert_eq!(fs::read(file).map_err(io)?, bytes.map_err(io)?);
    }
    Ok(())
}

#[test]
fn rejects_corrupted_frame_and_refuses_to_package_tampered_subtitles() -> Result<(), String> {
    let (root, _work, output) = one_edition()?;
    let evidence = paint(&output, false)?;
    let frame = &evidence["frames"][0];
    frame_pixels(&output, frame)?;
    inspect(&output)?;
    let image = output.join(path(&frame["file"])?);
    let mut damaged = fs::read(&image).map_err(io)?;
    damaged[30] ^= 1;
    fs::write(image, damaged).map_err(io)?;
    refuses(delivery::qa(&output), "Rendered image changed");
    paint(&output, false)?;
    inspect(&output)?;
    let zip = root.path().join("verified.zip");
    let episode = episode(&output)?;
    let subtitle = output.join(path(&episode["file"])?);
    let original = delivery::subtitle_snapshot(&output, &episode)?;
    fs::write(&subtitle, b"changed subtitle").map_err(io)?;
    refuses(delivery::package(&output, &zip), "Built subtitle changed");
    assert!(!zip.exists());
    fs::write(subtitle, &original).map_err(io)?;
    let packaged = delivery::package(&output, &zip)?;
    refuses(delivery::package(&output, &zip), "Output already exists");
    assert!(!fs::read_dir(root.path()).map_err(io)?.any(|entry| {
        entry.is_ok_and(|entry| entry.file_name().to_string_lossy().starts_with(".package-"))
    }));
    let archive = fs::read(zip).map_err(io)?;
    assert_eq!(packaged["sha256"], digest(&archive));
    assert_eq!(packaged["episodes"], 1);
    assert_single_zip_entry(
        &archive,
        episode["file"].as_str().ok_or("expected subtitle file")?,
        &original,
    )
    .map_err(io)?;
    Ok(())
}

fn le_u16(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes[..2].try_into().expect("ZIP 16-bit field"))
}

fn le_u32(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[..4].try_into().expect("ZIP 32-bit field")) as usize
}

fn assert_single_zip_entry(archive: &[u8], filename: &str, expected: &[u8]) -> std_io::Result<()> {
    assert_eq!(&archive[..4], b"PK\x03\x04");
    let end = &archive[archive.len() - 22..];
    assert_eq!(
        &end[..4],
        b"PK\x05\x06",
        "fixture archive has no ZIP comment"
    );
    assert_eq!(le_u16(&end[8..]), 1);
    assert_eq!(le_u16(&end[10..]), 1);
    let offset = le_u32(&end[16..]);
    let central = &archive[offset..archive.len() - 22];
    assert_eq!(central.len(), le_u32(&end[12..]));
    assert_eq!(&central[..4], b"PK\x01\x02");
    assert_eq!(le_u32(&central[42..]), 0);
    let central_name = usize::from(le_u16(&central[28..]));
    assert_eq!(&central[46..46 + central_name], filename.as_bytes());
    assert_eq!(le_u32(&central[24..]), expected.len());
    assert_eq!(le_u32(&central[16..]), crc32fast::hash(expected) as usize);
    let local_name = usize::from(le_u16(&archive[26..]));
    assert_eq!(&archive[30..30 + local_name], filename.as_bytes());
    let start = 30 + local_name + usize::from(le_u16(&archive[28..]));
    let payload = &archive[start..start + le_u32(&central[20..])];
    assert_eq!(le_u16(&central[10..]), 8);
    let mut unpacked = Vec::new();
    DeflateDecoder::new(payload)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut unpacked)?;
    assert_eq!(unpacked, expected);
    Ok(())
}

#[test]
fn sync_receipts_are_optional_but_must_match_the_edition() -> Result<(), String> {
    let (root, _work, output) = one_edition()?;
    paint(&output, false)?;
    inspect(&output)?;
    assert_eq!(delivery::qa(&output)?["sync_verified"], false);
    let receipt_path = output.join("sync/S01E01.json");
    let mut receipt =
        json!({"receipt_version": 1, "subtitle_out_sha256": episode(&output)?["sha256"]});
    write_json(&receipt_path, &receipt)?;
    assert_eq!(delivery::qa(&output)?["sync_verified"], true);
    assert_eq!(
        delivery::package(&output, &root.path().join("synced.zip"))?["sync_verified"],
        true
    );
    receipt["subtitle_out_sha256"] = json!("0".repeat(64));
    write_json(&receipt_path, &receipt)?;
    refuses(delivery::qa(&output), "Stale sync receipt for S01E01");
    Ok(())
}

#[test]
fn corrupt_fonts_fail_before_render_evidence_is_written() -> Result<(), String> {
    let (root, _work, output) = one_edition()?;
    let fonts = root.path().join("fonts");
    fs::create_dir(&fonts).map_err(io)?;
    fs::write(fonts.join("broken.ttf"), b"not a font").map_err(io)?;
    refuses(
        renderer::render(&output, EPISODE, None, None, Some(&fonts), false),
        "Invalid font broken.ttf",
    );
    assert!(!output.join("renders/S01E01.json").exists());
    Ok(())
}
