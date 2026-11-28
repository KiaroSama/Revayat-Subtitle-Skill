use flate2::{Compression, write::ZlibEncoder};
use revayat_core::png_validation::{MAX_PNG_BYTES, decode_dimensions};
use std::io::{self, Write};

fn refuses<T>(result: Result<T, String>, reason: &str) -> String {
    let error = result.err().expect("expected refusal");
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    error
}

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend(
        u32::try_from(body.len())
            .expect("small fixture chunk")
            .to_be_bytes(),
    );
    let start = out.len();
    out.extend(kind);
    out.extend(body);
    out.extend(crc32fast::hash(&out[start..]).to_be_bytes());
}

fn header(width: u32, height: u32, profile: [u8; 5]) -> Vec<u8> {
    let mut out = SIGNATURE.to_vec();
    let mut body = width.to_be_bytes().to_vec();
    body.extend(height.to_be_bytes());
    body.extend(profile);
    chunk(&mut out, b"IHDR", &body);
    out
}

fn compress(pixels: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(pixels)?;
    encoder.finish()
}

fn assemble(mut out: Vec<u8>, stream: &[u8]) -> Vec<u8> {
    let (first, second) = stream.split_at(stream.len() / 2);
    chunk(&mut out, b"IDAT", first);
    chunk(&mut out, b"IDAT", second);
    chunk(&mut out, b"IEND", b"");
    out
}

fn image(color: u8, filters: [u8; 2]) -> io::Result<Vec<u8>> {
    let stride = if color == 2 { 9 } else { 12 };
    let raw: Vec<_> = filters
        .into_iter()
        .flat_map(|filter| [filter].into_iter().chain(0..stride))
        .collect();
    Ok(assemble(
        header(3, 2, [8, color, 0, 0, 0]),
        &compress(&raw)?,
    ))
}

fn png_refuses(data: &[u8], reason: &str) {
    let error = decode_dimensions(data).expect_err("invalid PNG was accepted");
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
}

#[test]
fn rgb_accepts_every_filter_on_first_and_following_rows() -> io::Result<()> {
    for filter in 0..=4 {
        assert_eq!(decode_dimensions(&image(2, [filter; 2])?), Ok((3, 2)));
    }
    Ok(())
}

#[test]
fn rgba_accepts_every_filter_on_first_and_following_rows() -> io::Result<()> {
    for filter in 0..=4 {
        assert_eq!(decode_dimensions(&image(6, [filter; 2])?), Ok((3, 2)));
    }
    Ok(())
}

#[test]
fn rejects_invalid_scanline_filter_on_both_rows() -> io::Result<()> {
    for filter in [5, 255] {
        png_refuses(&image(2, [filter, 0])?, "filter");
        png_refuses(&image(6, [0, filter])?, "filter");
    }
    Ok(())
}

#[test]
fn rejects_short_and_oversized_decompressed_streams() -> io::Result<()> {
    for size in [0, 19, 21] {
        let data = assemble(header(3, 2, [8, 2, 0, 0, 0]), &compress(&vec![0; size])?);
        png_refuses(&data, "stream");
    }
    Ok(())
}

#[test]
fn rejects_truncated_trailing_and_concatenated_zlib_members() -> io::Result<()> {
    let valid = compress(&[0; 20])?;
    for stream in [
        &valid[..valid.len() - 1],
        &[valid.as_slice(), b"tail"].concat(),
        &[valid.as_slice(), &compress(b"")?].concat(),
    ] {
        png_refuses(&assemble(header(3, 2, [8, 2, 0, 0, 0]), stream), "stream");
    }
    let mut bad_adler = valid;
    let last = bad_adler.len() - 1;
    bad_adler[last] ^= 1;
    png_refuses(
        &assemble(header(3, 2, [8, 2, 0, 0, 0]), &bad_adler),
        "compressed image data",
    );
    Ok(())
}

#[test]
fn rejects_bad_crc_even_on_empty_or_ancillary_chunks() -> io::Result<()> {
    let mut data = image(2, [0; 2])?;
    *data.last_mut().expect("IEND CRC") ^= 1;
    png_refuses(&data, "CRC");
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut out, b"tEXt", b"author\0fixture");
    *out.last_mut().expect("ancillary CRC") ^= 1;
    png_refuses(&assemble(out, &compress(&[0; 20])?), "CRC");
    Ok(())
}

#[test]
fn rejects_png_profiles_other_than_noninterlaced_eight_bit_rgb_or_rgba() -> io::Result<()> {
    for profile in [
        [16, 2, 0, 0, 0],
        [8, 2, 0, 0, 1],
        [8, 0, 0, 0, 0],
        [8, 3, 0, 0, 0],
        [8, 2, 1, 0, 0],
        [8, 2, 0, 1, 0],
    ] {
        png_refuses(
            &assemble(header(3, 2, profile), &compress(&[0; 20])?),
            "RGB/RGBA",
        );
    }
    Ok(())
}

#[test]
fn enforces_dimension_and_total_pixel_caps() {
    for (width, height) in [(0, 2), (3, 0), (8193, 1), (1, 8193), (8192, 2049)] {
        png_refuses(&header(width, height, [8, 2, 0, 0, 0]), "dimensions");
    }
}

#[test]
fn enforces_png_file_cap_before_chunk_processing() -> io::Result<()> {
    let mut large = image(2, [0; 2])?;
    large.resize(MAX_PNG_BYTES + 1, 0);
    png_refuses(&large, "file size");
    Ok(())
}

#[test]
fn rejects_corrupt_signature_and_truncated_chunk_headers_or_bodies() -> io::Result<()> {
    let data = image(2, [0; 2])?;
    png_refuses(&data[1..], "signature");
    png_refuses(&data[..17], "truncated chunk");
    png_refuses(&data[..24], "truncated chunk body");
    Ok(())
}

#[test]
fn requires_header_first_and_only_once() {
    let mut out = SIGNATURE.to_vec();
    chunk(&mut out, b"IDAT", &[]);
    png_refuses(&out, "chunk sequence");
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    let another = out[SIGNATURE.len()..].to_vec();
    out.extend(another);
    png_refuses(&out, "repeated header");
}

#[test]
fn rejects_nonconsecutive_image_data_chunks() -> io::Result<()> {
    let stream = compress(&[0; 20])?;
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut out, b"IDAT", &stream[..3]);
    chunk(&mut out, b"tEXt", b"fixture\0not consecutive");
    chunk(&mut out, b"IDAT", &stream[3..]);
    chunk(&mut out, b"IEND", &[]);
    png_refuses(&out, "noncontiguous image data");
    Ok(())
}

#[test]
fn requires_a_final_empty_iend_after_image_data() -> io::Result<()> {
    let mut valid = image(2, [0; 2])?;
    png_refuses(
        &valid[..valid.len() - 12],
        "missing header, image data or end marker",
    );
    valid.extend(b"tail");
    png_refuses(&valid, "trailing");
    let mut no_data = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut no_data, b"IEND", b"");
    png_refuses(&no_data, "end marker");
    let mut nonempty = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut nonempty, b"IDAT", &compress(&[0; 20])?);
    chunk(&mut nonempty, b"IEND", b"tail");
    png_refuses(&nonempty, "end marker");
    Ok(())
}

#[test]
fn distinguishes_skippable_ancillary_chunks_from_invalid_and_critical_chunks() -> io::Result<()> {
    for (kind, reason) in [
        (b"TEXT", "unsupported critical"),
        (b"text", "chunk type"),
        (b"tE0t", "chunk type"),
    ] {
        let mut out = header(3, 2, [8, 2, 0, 0, 0]);
        chunk(&mut out, kind, b"author\0fixture");
        png_refuses(&out, reason);
    }
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut out, b"tEXt", b"author\0fixture");
    assert_eq!(
        decode_dimensions(&assemble(out, &compress(&[0; 20])?)),
        Ok((3, 2))
    );
    Ok(())
}

#[test]
fn rejects_animation_chunks_for_single_frame_evidence() {
    for kind in [b"acTL", b"fcTL", b"fdAT"] {
        let mut out = header(3, 2, [8, 2, 0, 0, 0]);
        chunk(&mut out, kind, &[]);
        png_refuses(&out, "animated images");
    }
}

#[test]
fn enforces_chunk_count_budget() {
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    for _ in 0..4096 {
        chunk(&mut out, b"tEXt", b"x\0");
    }
    png_refuses(&out, "excessive chunks");
}

#[test]
fn validates_palette_geometry_uniqueness_and_order() -> io::Result<()> {
    for body in [&[][..], &[0, 1], &[0; 771]] {
        let mut out = header(3, 2, [8, 2, 0, 0, 0]);
        chunk(&mut out, b"PLTE", body);
        png_refuses(&out, "palette");
    }
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut out, b"PLTE", &[0, 1, 2]);
    assert_eq!(
        decode_dimensions(&assemble(out.clone(), &compress(&[0; 20])?)),
        Ok((3, 2))
    );
    chunk(&mut out, b"PLTE", &[0, 1, 2]);
    png_refuses(&out, "palette");
    let mut out = header(3, 2, [8, 2, 0, 0, 0]);
    chunk(&mut out, b"IDAT", &compress(&[0; 20])?);
    chunk(&mut out, b"PLTE", &[0, 1, 2]);
    png_refuses(&out, "palette");
    Ok(())
}
