use super::{FPS_RATIOS, align_cue};
use crate::{SubtitleCue, SubtitleDocument, SubtitleFormat, SyncConfig, SyncError, SyncReport};

pub(super) fn scale(ms: u64, ratio: f64) -> u64 {
    (ms as f64 * ratio).round() as u64
}

pub(super) fn scaled_cue(cue: SubtitleCue, ratio: f64) -> SubtitleCue {
    let start_ms = scale(cue.start_ms, ratio);
    SubtitleCue {
        start_ms,
        end_ms: scale(cue.end_ms, ratio).max(start_ms.saturating_add(1)),
    }
}

#[derive(Clone, Copy)]
pub(super) struct Group {
    pub(super) first: usize,
    pub(super) end: usize,
    pub(super) start_ms: u64,
    pub(super) end_ms: u64,
}

fn groups(cues: &[SubtitleCue], order: &[usize], format: SubtitleFormat) -> Vec<Group> {
    let mut groups = Vec::<Group>::new();
    for (i, &index) in order.iter().enumerate() {
        let cue = cues[index];
        if format == SubtitleFormat::Ass
            && let Some(group) = groups.last_mut()
            && cue.start_ms < group.end_ms
        {
            group.end = i + 1;
            group.end_ms = group.end_ms.max(cue.end_ms);
        } else {
            groups.push(Group {
                first: i,
                end: i + 1,
                start_ms: cue.start_ms,
                end_ms: cue.end_ms,
            });
        }
    }
    groups
}

pub(super) struct TimingPlan {
    pub(super) base: Vec<SubtitleCue>,
    pub(super) order: Vec<usize>,
    pub(super) groups: Vec<Group>,
    pub(super) format: SubtitleFormat,
    pub(super) unit: u64,
}

impl TimingPlan {
    pub(super) fn new(cues: &[SubtitleCue], format: SubtitleFormat, ratio: f64) -> Self {
        let unit = format.precision();
        let base: Vec<_> = cues
            .iter()
            .map(|cue| {
                let scaled = scaled_cue(*cue, ratio);
                let start_ms = scaled.start_ms / unit * unit;
                SubtitleCue {
                    start_ms,
                    end_ms: (scaled.end_ms / unit * unit).max(start_ms + unit),
                }
            })
            .collect();
        let mut order: Vec<_> = (0..cues.len()).collect();
        order.sort_unstable_by_key(|&i| (cues[i].start_ms, i));
        let groups = groups(&base, &order, format);
        Self {
            base,
            order,
            groups,
            format,
            unit,
        }
    }

    pub(super) fn shift_group(
        &self,
        group: &Group,
        shift: i64,
        previous_end: u64,
        aligned: &mut [SubtitleCue],
    ) -> (i64, u64) {
        let shift = shift.div_euclid(self.unit as i64) * self.unit as i64;
        let actual = if self.format == SubtitleFormat::Ass {
            shift.max(previous_end as i64 - group.start_ms as i64)
        } else {
            shift.max(-(group.start_ms as i64))
        };
        for &i in &self.order[group.first..group.end] {
            aligned[i].start_ms = self.base[i].start_ms.saturating_add_signed(actual);
            aligned[i].end_ms = self.base[i].end_ms.saturating_add_signed(actual);
        }
        (shift, group.end_ms.saturating_add_signed(actual))
    }

    pub(super) fn repair(&self, aligned: &mut [SubtitleCue]) {
        if self.format == SubtitleFormat::Srt {
            for i in 1..aligned.len() {
                let current = aligned[i].start_ms.max(aligned[i - 1].start_ms + self.unit);
                aligned[i - 1].end_ms = aligned[i - 1].end_ms.min(current);
                aligned[i].start_ms = current;
                aligned[i].end_ms = aligned[i].end_ms.max(current + self.unit);
            }
        }
    }
}

/// Verify timing-only input against the reported transform and endpoint refinement.
/// For parsed ASS documents, use `validate_reported_document_timing` to also
/// enforce sign classification.
pub fn validate_reported_timing(
    cues: &[SubtitleCue],
    output: &[SubtitleCue],
    format: SubtitleFormat,
    report: &SyncReport,
    config: &SyncConfig,
) -> Result<(), SyncError> {
    validate_timing(cues, output, format, report, config, None)
}

/// Replay an original parsed document, additionally enforcing the engine's
/// prohibition on speech-driven endpoint refinement of classified ASS signs.
pub fn validate_reported_document_timing(
    original: &SubtitleDocument,
    output: &[SubtitleCue],
    report: &SyncReport,
    config: &SyncConfig,
) -> Result<(), SyncError> {
    validate_timing(
        &original.cues,
        output,
        original.format,
        report,
        config,
        Some(&original.sign_flags),
    )
}

fn validate_timing(
    cues: &[SubtitleCue],
    output: &[SubtitleCue],
    format: SubtitleFormat,
    report: &SyncReport,
    config: &SyncConfig,
    sign_flags: Option<&[bool]>,
) -> Result<(), SyncError> {
    config.validate()?;
    validate_cues(cues, format)?;
    let invalid = || {
        SyncError::Subtitle(
            "worker timestamps do not match the permitted reported transformation".into(),
        )
    };
    if cues.len() != output.len()
        || sign_flags.is_some_and(|flags| flags.len() != cues.len())
        || report.cues_total != cues.len()
        || !FPS_RATIOS
            .iter()
            .take(if config.fps_search {
                FPS_RATIOS.len()
            } else {
                1
            })
            .any(|ratio| (ratio - report.fps_ratio).abs() <= 1e-9)
        || report.global_offset_ms.unsigned_abs() > config.max_offset_ms as u64
        || report.split_segments.iter().any(|segment| {
            segment.shift_ms.abs_diff(report.global_offset_ms) > config.max_split_offset_ms as u64
                || segment.shift_ms % format.precision() as i64 != 0
        })
    {
        return Err(invalid());
    }
    let mut shifts = Vec::with_capacity(cues.len());
    for segment in &report.split_segments {
        if shifts.len().checked_add(1) != Some(segment.start_cue)
            || segment.end_cue < segment.start_cue
            || segment.end_cue > cues.len()
        {
            return Err(invalid());
        }
        shifts.resize(segment.end_cue, segment.shift_ms);
    }
    if shifts.len() != cues.len() {
        return Err(invalid());
    }
    let plan = TimingPlan::new(cues, format, report.fps_ratio);
    let mut expected = plan.base.clone();
    let mut previous_end = 0;
    for group in &plan.groups {
        let shift = shifts[group.first];
        if shifts[group.first..group.end]
            .iter()
            .any(|&other| other != shift)
        {
            return Err(invalid());
        }
        previous_end = plan
            .shift_group(group, shift, previous_end, &mut expected)
            .1;
    }
    plan.repair(&mut expected);
    let mut snapped = 0;
    let mut end_adjusted = 0;
    let mut previous_end = 0;
    for (g, group) in plan.groups.iter().enumerate() {
        let indices = &plan.order[group.first..group.end];
        for &i in indices {
            let (before, after) = (expected[i], output[i]);
            if after.start_ms >= after.end_ms {
                return Err(invalid());
            }
            // Sign classification comes from the original parsed event order, not
            // the worker output or receipt. Group shifts are valid; refinements are not.
            if sign_flags.is_some_and(|flags| flags[i]) && after != before {
                return Err(invalid());
            }
            if after.end_ms != before.end_ms {
                let (low, high) = align_cue::end_bounds(&plan, g, output, report.audio_duration_ms);
                if indices.len() != 1
                    || config.end_adjust_ms == 0
                    || after.end_ms.abs_diff(before.end_ms) > config.end_adjust_ms
                    || after.end_ms - after.start_ms < 500
                    || !(low..=high).contains(&after.end_ms)
                    || !after.end_ms.is_multiple_of(plan.unit)
                {
                    return Err(invalid());
                }
                end_adjusted += 1;
            }
            if after.start_ms != before.start_ms {
                if indices.len() != 1
                    || config.snap_ms == 0
                    || !align_cue::snap_moves(before.start_ms, after.start_ms)
                    || before.end_ms - before.start_ms < 500
                    // Snapping precedes end refinement; a later extension cannot make it eligible.
                    || before.end_ms.saturating_sub(after.start_ms) < 500
                    || after.start_ms.abs_diff(before.start_ms) > config.snap_ms
                    || after.start_ms < previous_end
                    || after.start_ms > align_cue::snap_join_limit(&plan, g, previous_end)
                    || after.end_ms - after.start_ms < 500
                    || after.start_ms.saturating_add(config.lead_in_ms) >= report.audio_duration_ms
                    || !after.start_ms.is_multiple_of(plan.unit)
                {
                    return Err(invalid());
                }
                snapped += 1;
            }
        }
        previous_end = indices
            .iter()
            .map(|&i| expected[i].end_ms)
            .max()
            .unwrap_or(previous_end);
    }
    if snapped != report.cues_snapped || end_adjusted != report.cues_end_adjusted {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn validate_cues(cues: &[SubtitleCue], format: SubtitleFormat) -> Result<(), SyncError> {
    if cues.is_empty()
        || cues
            .iter()
            .any(|cue| cue.start_ms >= cue.end_ms || cue.end_ms > 86_400_000)
    {
        return Err(SyncError::Subtitle(
            "expected positive cue durations and timestamps within 24 hours".into(),
        ));
    }
    if format == SubtitleFormat::Srt
        && cues
            .windows(2)
            .any(|pair| pair[0].start_ms > pair[1].start_ms)
    {
        return Err(SyncError::Subtitle(
            "SRT cues must be in start-time order".into(),
        ));
    }
    Ok(())
}
