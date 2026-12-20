use super::{
    document::push_cue,
    invalid, markup,
    model::{Cue, Document},
    timing::{timecode, timestamp},
};
use indexmap::IndexMap;
use regex::Regex;
use std::{fmt::Write, sync::LazyLock};

static SRT_BREAKS: LazyLock<Result<Regex, regex::Error>> =
    LazyLock::new(|| Regex::new(r"\n(?:[ \t]*\n)+"));
static SRT_DIGITS: LazyLock<Result<Regex, regex::Error>> =
    LazyLock::new(|| Regex::new(r"\A[\p{Nd}²³¹⁰⁴-⁹₀-₉]+\z"));

pub(super) fn parse_srt(data: &str, doc: &mut Document) -> Result<(), String> {
    let breaks = SRT_BREAKS
        .as_ref()
        .map_err(|_| invalid("Invalid SRT cue separator"))?;
    let digits = SRT_DIGITS
        .as_ref()
        .map_err(|_| invalid("Invalid SRT cue numbering pattern"))?;
    for block in breaks.split(data.trim()) {
        if block.trim().is_empty() {
            continue;
        }
        let mut lines = block.splitn(3, '\n');
        let cue = lines.next().unwrap_or("").trim();
        let row = lines
            .next()
            .filter(|_| digits.is_match(cue))
            .ok_or_else(|| invalid("Malformed SRT cue; expected a number and timestamp line"))?;
        let (start, end) = timing_row(row)?;
        let body = lines.next().unwrap_or("");
        if body
            .lines()
            .any(|line| line.contains(" --> ") && timing_row(line).is_ok())
        {
            return Err(invalid(&format!(
                "SRT cue {cue} contains an embedded timing line; add a cue separator"
            )));
        }
        push_cue(doc, start, end, body.into(), IndexMap::new())?;
    }
    Ok(())
}

fn timing_row(row: &str) -> Result<(i64, i64), String> {
    let (start, end) = row
        .split_once(" --> ")
        .filter(|(_, b)| !b.contains(" --> "))
        .ok_or_else(|| invalid("Malformed SRT timestamp line"))?;
    Ok((timestamp(start, "srt")?, timestamp(end, "srt")?))
}

pub(super) fn serialize_srt(cues: &[Cue], order: &[usize]) -> Result<String, String> {
    let mut out = String::new();
    for (i, &index) in order.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let cue = &cues[index];
        let _ = writeln!(
            out,
            "{}\n{} --> {}\n{}",
            i + 1,
            timecode(cue.start, "srt")?,
            timecode(cue.end, "srt")?,
            cue.text
        );
    }
    Ok(out)
}

pub fn srt_tags(text: &str) -> Result<Vec<String>, String> {
    Ok(markup::pieces(text, "srt")?
        .into_iter()
        .filter_map(|(k, v)| (k == "tag").then_some(v.to_owned()))
        .collect())
}
pub fn srt_to_ass(cue: Cue) -> Result<Cue, String> {
    super::conversion::srt_to_ass(cue)
}
