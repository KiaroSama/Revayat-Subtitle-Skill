//! Wire CLI inputs and reports to the subtitle tools.

mod lint_media;
mod voice;

use crate::{
    cli::{Command, ConvertArgs, PrepareArgs},
    install, sync_batch, sync_bridge,
};
use anyhow::{Result, anyhow, ensure};
use revayat_core::{
    evaluation, handoff,
    process_control::{self, RunError, RunOptions},
    publication::publish_bytes,
    render::{ProcessingMode, delivery, renderer},
    runtime::{diagnostic::redact, files},
    status,
    subtitle_formats::{self, SubtitleDocument, conversion::Options, document},
    workflow::{import, workspace},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(crate) const TEXT_LIMIT: u64 = 16 * 1024 * 1024;

pub fn execute(command: Command) -> Result<i32> {
    execute_with_processing(command, ProcessingMode::Cpu)
}

pub(crate) fn execute_with_processing(command: Command, processing: ProcessingMode) -> Result<i32> {
    let report = match command {
        Command::Doctor { ffmpeg } => renderer::doctor(ffmpeg.as_deref()),
        Command::Prepare(args) => prepare(args),
        Command::Build {
            work,
            output_format,
        } => workspace::build(&work, output_format.as_deref()),
        Command::Convert {
            options,
            translator_mode,
        } => return write_ready(convert(options, translator_mode, files::MAX_JSON_BYTES)?),
        Command::TranslatorAss(options) => {
            return write_ready(convert(options, true, files::MAX_JSON_BYTES)?);
        }
        Command::Sync(args) => {
            report_sync_mode(processing);
            return sync_bridge::run_sync(args).map(|()| 0);
        }
        Command::SyncBatch(args) => {
            report_sync_mode(processing);
            return sync_batch::run(args);
        }
        Command::Render {
            build,
            episode,
            ffmpeg,
            video,
            fonts_dir,
            all_cues,
        } => renderer::render_with_processing(
            &build,
            &episode,
            ffmpeg.as_deref(),
            video.as_deref(),
            fonts_dir.as_deref(),
            all_cues,
            processing,
        ),
        Command::Qa { build } => delivery::qa(&build),
        Command::Package { build, out } => delivery::package(&build, &std::path::absolute(out)?),
        Command::Status { work } => status::report(&work),
        Command::Handoff {
            work,
            assignment,
            result,
        } => handoff::review_handoff(&work, &assignment, &result),
        Command::Supervise { timeout, command } => return supervise(timeout, &command),
        Command::Install(args) => return install::run_install(args).map(|()| 0),
        Command::Lint(args) => return voice::lint(args),
        Command::Lookup(args) => return voice::lookup(args),
        Command::Score { answers } => {
            let answers = files::read_json(&answers, files::MAX_JSON_BYTES).map_err(core_error)?;
            let report = evaluation::score(answers).map_err(core_error)?;
            let counts = &report["counts"];
            let needs_review = ["needs_review", "missing"]
                .iter()
                .any(|key| counts[*key].as_u64().is_some_and(|count| count > 0));
            write_json(&report)?;
            return Ok(i32::from(needs_review));
        }
    };
    write_ready(report.map_err(core_error)?)
}

fn report_sync_mode(processing: ProcessingMode) {
    if processing == ProcessingMode::Gpu {
        let _ = writeln!(
            io::stderr().lock(),
            "{}",
            revayat_core::runtime::diagnostic::line(
                "revayat-subtitle",
                "INFO",
                "Sync processes audio on CPU. GPU mode accelerates eligible video decoding during rendering.",
            )
        );
    }
}

pub(crate) fn core_error(error: String) -> anyhow::Error {
    anyhow!(error)
}

pub(crate) fn write_json(report: &Value) -> Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, report)?;
    writeln!(stdout)?;
    stdout.flush()?;
    Ok(())
}

fn write_ready(report: Value) -> Result<i32> {
    write_json(&report)?;
    Ok(i32::from(report["ready"] == false))
}

fn prepare(args: PrepareArgs) -> Result<Value, String> {
    let work = std::path::absolute(args.work).map_err(|error| error.to_string())?;
    import::prepare(
        &args.inputs,
        &work,
        &import::ImportOptions {
            series: &args.series,
            season: args.season,
            encoding: &args.encoding,
            glossary: args.glossary.as_deref(),
            language: &args.target_language,
            output_format: &args.output_format,
        },
    )
}

fn load_subtitle(path: &Path, limit: u64) -> Result<(SubtitleDocument, u64)> {
    let kind = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(kind.as_str(), "srt" | "ass"),
        "Conversion requires a regular .srt or .ass input file"
    );
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && !files::linked(&metadata),
        "Conversion requires a regular .srt or .ass input file"
    );
    let raw = files::read_limited(path, limit).map_err(core_error)?;
    let bytes = raw.len() as u64;
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    Ok((
        document::parse(std::str::from_utf8(raw)?, &kind).map_err(core_error)?,
        bytes,
    ))
}

fn load_donors(paths: &[PathBuf], mut remaining: u64) -> Result<Vec<(String, SubtitleDocument)>> {
    paths.iter().map(|path| {
        let stem = path.file_stem().and_then(|stem| stem.to_str())
            .ok_or_else(|| anyhow!("Donor filename is not valid UTF-8"))?;
        let (donor, bytes) = load_subtitle(path, remaining.min(TEXT_LIMIT)).map_err(|error| {
            anyhow!("Cannot load donor {stem} with {remaining} bytes left in the cumulative donor budget. {error}")
        })?;
        remaining -= bytes;
        Ok((stem.to_owned(), donor))
    }).collect()
}

fn convert(args: ConvertArgs, translator_mode: bool, donor_budget: u64) -> Result<Value> {
    ensure!(
        args.out
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ass")),
        "Conversion output must use the .ass extension"
    );
    ensure!(
        translator_mode || (args.donor.is_empty() && !args.source_comments),
        "Donors and source comments require translator mode"
    );
    ensure!(
        args.out.to_str().is_some(),
        "Output path is not valid UTF-8"
    );
    let (mut primary, _) = load_subtitle(&args.input, TEXT_LIMIT)?;
    let repaired_styles = if args.repair_styles {
        document::repair_undefined_styles(&mut primary, "Default")
    } else {
        Vec::new()
    };
    let play_res_y = document::play_res_y(&primary);
    let sbs = document::scaled_border_and_shadow(&primary);
    let font_size = args.font_size.unwrap_or_else(|| {
        document::scaled_default_font_size(document::DEFAULT_FONT_SIZE_1080, play_res_y)
    });
    let outline_shadow_default = document::scaled_default_outline_shadow(play_res_y, sbs);
    let outline = args.outline.unwrap_or(outline_shadow_default);
    let shadow = args.shadow.unwrap_or(outline_shadow_default);
    let margin_v = args
        .margin_v
        .unwrap_or_else(|| document::scaled_default_margin_v(play_res_y));
    ensure!(
        outline.is_finite() && shadow.is_finite(),
        "Outline and shadow must be finite numbers"
    );
    let flashback_outline_colour = args
        .flashback_outline_colour
        .as_deref()
        .unwrap_or(document::DEFAULT_FLASHBACK_OUTLINE_COLOUR);
    ensure!(
        document::is_valid_ass_colour(flashback_outline_colour),
        "ASS flashback outline colour requires &HAABBGGRR"
    );
    let bold = args.bold;
    let style = subtitle_formats::build_ass_style_with_margins(
        "Default".into(),
        Some(json!(args.font)),
        font_size,
        Some(json!(outline)),
        Some(json!(shadow)),
        None,
        None,
        json!(if bold { -1 } else { 0 }),
        2,
        args.margin_l,
        args.margin_r,
        margin_v,
    )
    .map_err(core_error)?;
    let options = Options {
        style: Some(&style),
        direction: &args.direction,
        fix_zwnj: !args.no_zwnj,
        strip_watermarks: !args.keep_watermarks,
        max_chars: args.max_chars,
        flashback_outline_colour,
        prune_unused_styles: false,
        ..Options::default()
    };
    let (mut doc, stats) = if translator_mode {
        let donors = load_donors(&args.donor, donor_budget)?;
        subtitle_formats::translator_ass(&primary, &donors, args.source_comments, &options)
            .map_err(core_error)?
    } else {
        let (doc, removed) = subtitle_formats::convert(&primary, &options).map_err(core_error)?;
        (doc, json!({"watermarks_removed": removed.len()}))
    };
    let pruned_styles = if args.prune_unused_styles {
        document::prune_unused_styles(&mut doc)
    } else {
        Vec::new()
    };
    let has_embedded = doc
        .sections
        .iter()
        .any(|(name, _)| matches!(document::ass_key(name).as_str(), "[fonts]" | "[graphics]"));
    let remove_fonts = !args.keep_embedded_fonts;
    let payload = document::serialize(&doc, &doc.cues, remove_fonts).map_err(core_error)?;
    ensure!(
        document::parse(&payload, "ass")
            .map_err(core_error)?
            .cues
            .len()
            == doc.cues.len(),
        "Output cue count changed during serialization"
    );
    publish_bytes(&args.out, payload.as_bytes())?;
    let mut report = json!({
        "output": args.out,
        "cues": doc.cues.len(),
        "font_size": font_size,
        "outline": outline,
        "shadow": shadow,
        "margin_v": margin_v,
        "bold": bold,
        "embedded_fonts_removed": remove_fonts && has_embedded,
        "repaired_styles": repaired_styles,
        "pruned_styles": pruned_styles,
    });
    if let (Some(report), Value::Object(stats)) = (report.as_object_mut(), stats) {
        report.extend(stats);
    }
    Ok(report)
}

fn supervise(timeout: f64, command: &[String]) -> Result<i32> {
    let options = RunOptions {
        timeout: process_control::duration(timeout, "timeout")?,
        check: false,
        ..RunOptions::default()
    };
    match process_control::run_owned(command, &options) {
        Ok(output) => {
            let mut stdout = io::stdout().lock();
            stdout.write_all(&output.stdout)?;
            stdout.flush()?;
            let mut stderr = io::stderr().lock();
            stderr.write_all(&output.stderr)?;
            stderr.flush()?;
            let status = process_control::exit_code(&output);
            #[cfg(unix)]
            let status = if status < 0 { 128 - status } else { status };
            Ok(status)
        }
        Err(error @ RunError::Timeout { .. }) => {
            let _ = writeln!(io::stderr(), "ERROR: {}", redact(&error.to_string()));
            Ok(124)
        }
        Err(RunError::Cancelled) => Ok(130),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn p114_donor_budget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("input.srt");
        let first = dir.path().join("first.srt");
        let second = dir.path().join("second.srt");
        let output = dir.path().join("worksheet.ass");
        let cue = |text: &str| format!("\u{feff}1\n00:00:01,000 --> 00:00:02,000\n{text}\n");
        fs::write(&input, cue("Primary dialogue"))?;
        let one = cue("One donor");
        let two = cue("Other donor");
        fs::write(&first, &one)?;
        fs::write(&second, &two)?;
        let args = || -> Result<ConvertArgs> {
            let cli = crate::cli::Cli::try_parse_from([
                "test",
                "translator-ass",
                input.to_str().expect("fixture path"),
                "--out",
                output.to_str().expect("fixture path"),
                "--donor",
                first.to_str().expect("fixture path"),
                "--donor",
                second.to_str().expect("fixture path"),
                "--donor",
                first.to_str().expect("fixture path"),
                "--source-comments",
            ])?;
            let Command::TranslatorAss(options) = cli.command else {
                unreachable!()
            };
            Ok(options)
        };
        let exact = (one.len() * 2 + two.len()) as u64;
        convert(args()?, true, exact)?;
        let worksheet = fs::read_to_string(&output)?;
        assert!(
            worksheet.contains("Primary dialogue")
                && worksheet.contains("One donor")
                && worksheet.contains("Other donor")
        );
        assert!(worksheet.find("One donor") < worksheet.find("Other donor"));
        fs::remove_file(&output)?;
        assert!(
            convert(args()?, true, exact - 1)
                .expect_err("repeated donor counts toward budget")
                .to_string()
                .contains("cumulative donor budget")
        );
        assert!(!output.exists());
        fs::remove_file(&second)?;
        assert!(convert(args()?, true, exact).is_err());
        assert!(!output.exists());
        Ok(())
    }
}
