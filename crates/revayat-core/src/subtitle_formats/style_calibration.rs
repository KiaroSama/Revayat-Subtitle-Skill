//! Pixel-calibrated ASS dialogue style defaults and multi-style normalization.
//!
//! Calibrated against rendered 1920x1080 frames of the reference `852x480`
//! (`ScaledBorderAndShadow: yes`) Persian subtitle:
//! `B Koodak, Fontsize=50, Outline=1, Shadow=1, MarginV=5, Bold=0`.

use super::document::{Document, ass_key, ass_line_start, ass_style_name, style_references};
use crate::markup::bidi_prose::header_integer;
use std::collections::HashSet;

pub const DEFAULT_FONT_SIZE_1080: i64 = 112;
pub const DEFAULT_OUTLINE_SHADOW_1080: f64 = 2.25;
pub const DEFAULT_MARGIN_L_R: i64 = 10;
pub const DEFAULT_FLASHBACK_OUTLINE_COLOUR: &str = "&H00FF7758";
pub const DEFAULT_FLASHBACK_BACK_COLOUR: &str = "&H00000000";

/// Parse `ScaledBorderAndShadow` from `[Script Info]`, defaulting to `true`.
pub fn scaled_border_and_shadow(doc: &Document) -> bool {
    doc.sections
        .iter()
        .find(|(name, _)| ass_key(name) == "[script info]")
        .and_then(|(_, lines)| {
            lines.iter().find_map(|line| {
                let trimmed = ass_line_start(line).trim();
                let (key, val) = trimmed.split_once(':')?;
                if !ass_key(key.trim()).eq("scaledborderandshadow") {
                    return None;
                }
                let raw = ass_key(val.trim());
                if matches!(raw.as_str(), "no" | "0" | "false") {
                    Some(false)
                } else {
                    Some(true)
                }
            })
        })
        .unwrap_or(true)
}

/// Scale a 1080p baseline ASS font size proportionally to script `PlayResY`.
pub fn scaled_default_font_size(base_1080: i64, play_res_y: i64) -> i64 {
    let clamped_y = play_res_y.clamp(240, 4320) as f64;
    ((base_1080 as f64) * clamped_y / 1080.0).round().max(14.0) as i64
}

/// Scale outline/shadow width from the 1080p baseline (`2.25`).
///
/// When `ScaledBorderAndShadow` is `false`, libass treats outline/shadow as
/// raw output video pixels, so the 1080p pixel weight is returned unscaled.
pub fn scaled_default_outline_shadow(play_res_y: i64, scaled_border_and_shadow: bool) -> f64 {
    if !scaled_border_and_shadow {
        return DEFAULT_OUTLINE_SHADOW_1080;
    }
    let clamped_y = play_res_y.clamp(240, 4320) as f64;
    ((DEFAULT_OUTLINE_SHADOW_1080 * clamped_y / 1080.0) * 20.0)
        .round()
        .div_euclid(1.0)
        .pipe_div_20()
        .max(0.5)
}

trait Div20 {
    fn pipe_div_20(self) -> f64;
}

impl Div20 for f64 {
    fn pipe_div_20(self) -> f64 {
        let value = self / 20.0;
        // Avoid `-0.0` or binary float crumbs like `1.0000000000000002`.
        format!("{value:.2}").parse::<f64>().unwrap_or(value)
    }
}

/// Compute proportional vertical margin strictly clamped to `5..=10`.
pub fn scaled_default_margin_v(play_res_y: i64) -> i64 {
    let clamped_y = play_res_y.clamp(240, 4320) as f64;
    ((5.0 * clamped_y) / 480.0).round().clamp(5.0, 10.0) as i64
}

fn format_compact_num(value: f64) -> String {
    let formatted = format!("{value:.2}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

/// Build the calibrated non-bold `Default` ASS style row for a script canvas.
pub fn calibrated_default_style(play_res_y: i64, scaled_border_and_shadow: bool) -> String {
    let font_size = scaled_default_font_size(DEFAULT_FONT_SIZE_1080, play_res_y);
    let outline_shadow = format_compact_num(scaled_default_outline_shadow(
        play_res_y,
        scaled_border_and_shadow,
    ));
    let margin_v = scaled_default_margin_v(play_res_y);
    format!(
        "Default,B Koodak,{font_size},&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,{outline_shadow},{outline_shadow},2,{DEFAULT_MARGIN_L_R},{DEFAULT_MARGIN_L_R},{margin_v},1"
    )
}

/// Strip a trailing ` RTL` (and optional numeric disambiguator) case-insensitively.
pub fn strip_rtl_style_suffix(style: &str) -> &str {
    let trimmed = style.trim_end();
    if let Some(pos) = trimmed.rfind(|c: char| !c.is_ascii_digit()) {
        let (head, digits) = trimmed.split_at(pos + 1);
        if !digits.is_empty()
            && head.len() >= 5
            && head[head.len() - 5..].eq_ignore_ascii_case(" rtl ")
        {
            return &head[..head.len() - 5];
        }
    }
    if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(" rtl") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    }
}

/// Return true when a style name ends with ` RTL` (with optional numeric suffix).
pub fn has_rtl_style_suffix(style: &str) -> bool {
    strip_rtl_style_suffix(style).len() != style.trim_end().len()
}

/// Return true for Flashback dialogue style variants (with or without ` RTL`).
pub fn is_flashback_style(style: &str) -> bool {
    let base = strip_rtl_style_suffix(style)
        .trim()
        .trim_start_matches('*')
        .to_ascii_lowercase();
    base == "flashback"
        || base.starts_with("flashback_")
        || base.starts_with("flashback ")
        || base.starts_with("flashback-")
}

/// Validate an ASS `&HAABBGGRR` colour string.
pub fn is_valid_ass_colour(value: &str) -> bool {
    value
        .strip_prefix("&H")
        .is_some_and(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(crate) fn is_persian_dialogue_style(style: &str, generated_style: &str) -> bool {
    if style == generated_style {
        return true;
    }
    let low = strip_rtl_style_suffix(style)
        .trim()
        .trim_start_matches('*')
        .to_ascii_lowercase();
    matches!(
        low.as_str(),
        "default"
            | "default_top"
            | "default-overlapchat"
            | "defaultitaly"
            | "italics"
            | "italics_top"
            | "flashback"
            | "flashback_italics"
            | "flashback - top"
            | "flashback - italics"
            | "flashback_italics_top"
            | "main"
            | "main top"
            | "main - top"
            | "main - italics"
            | "main_italics_top"
            | "narration"
            | "top"
    ) || low.starts_with("default ")
}

fn is_italic_dialogue_name(base_low: &str) -> bool {
    base_low.contains("italic") || base_low.contains("italy")
}

fn is_top_dialogue_name(base_low: &str) -> bool {
    base_low == "top"
        || base_low.ends_with("_top")
        || base_low.ends_with("- top")
        || base_low.ends_with(" top")
        || base_low.contains("_top_")
}

/// Normalize every cue-referenced Persian dialogue style consistently.
///
/// Unreferenced styles (including occupied `Default RTL` with custom encoding
/// or `\r<style>` reset targets) and non-dialogue sign/title styles remain
/// untouched.
pub(crate) fn normalize_persian_dialogue_styles(
    doc: &mut Document,
    generated_name: &str,
    layout: &[String],
    generated_row: &[String],
    direction: &str,
    flashback_outline_colour: &str,
) {
    let referenced: HashSet<String> = doc
        .cues
        .iter()
        .map(|cue| {
            ass_style_name(
                cue.fields.get("style").map_or("Default", String::as_str),
                true,
            )
            .to_owned()
        })
        .collect();

    let generated_map = |field: &str| -> Option<&str> {
        let idx = layout.iter().position(|f| f == field)?;
        generated_row.get(idx).map(String::as_str)
    };
    let doc_idx = |fields: &[String], field: &str| -> Option<usize> {
        fields.iter().position(|f| f == field)
    };

    let fields = doc.style_fields.clone();
    let sync_fields = [
        "fontname",
        "fontsize",
        "bold",
        "outline",
        "shadow",
        "marginl",
        "marginr",
        "marginv",
        "primarycolour",
        "borderstyle",
        "scalex",
        "scaley",
    ];

    for (name, row) in &mut doc.styles {
        if name == generated_name || !referenced.contains(name) {
            continue;
        }
        if direction == "ltr" && name == "default" {
            continue;
        }
        if !is_persian_dialogue_style(name, generated_name) {
            continue;
        }
        if row.len() != fields.len() {
            continue;
        }

        for field in sync_fields {
            if let (Some(dst), Some(val)) = (doc_idx(&fields, field), generated_map(field)) {
                row[dst] = val.to_owned();
            }
        }

        let base_low = strip_rtl_style_suffix(name)
            .trim()
            .trim_start_matches('*')
            .to_ascii_lowercase();

        if let Some(italic_idx) = doc_idx(&fields, "italic") {
            let keep_italic =
                is_italic_dialogue_name(&base_low) || header_integer(&row[italic_idx]) != 0;
            row[italic_idx] = if keep_italic { "-1" } else { "0" }.into();
        }

        if let Some(align_idx) = doc_idx(&fields, "alignment") {
            if is_top_dialogue_name(&base_low) {
                row[align_idx] = "8".into();
            } else if row[align_idx].trim().is_empty() || header_integer(&row[align_idx]) == 0 {
                row[align_idx] = "2".into();
            }
        }

        if is_flashback_style(name) {
            if let Some(ol_idx) = doc_idx(&fields, "outlinecolour") {
                row[ol_idx] = flashback_outline_colour.to_owned();
            }
            if let Some(bg_idx) = doc_idx(&fields, "backcolour") {
                row[bg_idx] = DEFAULT_FLASHBACK_BACK_COLOUR.to_owned();
            }
        } else {
            if let (Some(ol_idx), Some(val)) = (
                doc_idx(&fields, "outlinecolour"),
                generated_map("outlinecolour"),
            ) {
                row[ol_idx] = val.to_owned();
            }
            if let Some(bg_idx) = doc_idx(&fields, "backcolour")
                && row[bg_idx].trim().is_empty()
                && let Some(val) = generated_map("backcolour")
            {
                row[bg_idx] = val.to_owned();
            }
        }

        if direction == "rtl"
            && has_rtl_style_suffix(name)
            && let Some(enc_idx) = doc_idx(&fields, "encoding")
            && header_integer(&row[enc_idx]) == 1
        {
            row[enc_idx] = "-1".into();
        }
    }
}

/// Remove styles not referenced by any cue `Style` field or inline `\r<style>` tag.
///
/// When a document has no cues, retains existing styles (never wipes all rows).
pub fn prune_unused_styles(doc: &mut Document) -> Vec<String> {
    if doc.kind != "ass" || doc.cues.is_empty() {
        return Vec::new();
    }
    let mut used = HashSet::new();
    for cue in &doc.cues {
        if let Ok(refs) = style_references(cue) {
            used.extend(refs);
        }
    }
    if used.is_empty() {
        return Vec::new();
    }
    let mut pruned = Vec::new();
    doc.styles.retain(|name, _| {
        if used.contains(name) {
            true
        } else {
            pruned.push(name.clone());
            false
        }
    });
    pruned
}
