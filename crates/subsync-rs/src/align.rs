use crate::{
    SplitSegment, SyncConfig, SyncError, check_cancelled,
    formats::{SubtitleCue, SubtitleFormat},
    vad::VadResult,
};
#[path = "align_global.rs"]
mod align_global;
use align_global::{Global, global_match};

#[path = "align_cue.rs"]
mod align_cue;
#[path = "waveform.rs"]
mod waveform;
#[cfg(test)]
pub(crate) use waveform::BUILD_COUNT;
pub(crate) use waveform::Waveform;
#[path = "align_energy.rs"]
mod align_energy;
#[path = "align_verify.rs"]
mod align_verify;
pub use align_verify::{validate_reported_document_timing, validate_reported_timing};
use align_verify::{Group, TimingPlan, validate_cues};

/// Playback speed candidates supported by the synchronization report protocol.
pub const FPS_RATIOS: [f64; 5] = [1.0, 23.976 / 25.0, 25.0 / 23.976, 24.0 / 25.0, 25.0 / 24.0];
/// Largest supported timeline before additional offset padding is considered.
pub const MAX_TIMELINE_FRAMES: usize = 1 << 22;

pub(crate) fn preflight_pcm(
    cues: &[SubtitleCue],
    config: &SyncConfig,
    rate: u32,
    sample_count: u64,
) -> Result<(), SyncError> {
    if !(8000..=192_000).contains(&rate) {
        return Err(SyncError::Audio(
            "sample rate must be between 8000 and 192000 Hz".into(),
        ));
    }
    let duration = sample_count.saturating_mul(1000).div_ceil(u64::from(rate));
    let frames = duration.div_ceil(u64::from(crate::FRAME_MS));
    if frames > MAX_TIMELINE_FRAMES as u64 {
        return Err(SyncError::Audio(
            "timeline exceeds the FFT frame limit".into(),
        ));
    }
    align_global::timeline_size(cues, frames as usize, crate::FRAME_MS, config)?;
    Ok(())
}

pub fn build_subtitle_activity(
    cues: &[SubtitleCue],
    total_frames: usize,
    frame_ms: u32,
) -> Vec<f32> {
    build_activity_with_check(cues, total_frames, frame_ms, || Ok(()))
        .expect("the public rasterizer has an infallible checkpoint")
}

fn build_activity_with_check(
    cues: &[SubtitleCue],
    total_frames: usize,
    frame_ms: u32,
    mut checkpoint: impl FnMut() -> Result<(), SyncError>,
) -> Result<Vec<f32>, SyncError> {
    checkpoint()?;
    let mut activity = vec![0.0_f32; total_frames];
    let frame = u64::from(frame_ms);
    if frame == 0 {
        return Ok(activity);
    }
    let mut interiors = Vec::new();
    let timeline = total_frames as u64;
    for cue in cues.iter().filter(|cue| cue.start_ms < cue.end_ms) {
        checkpoint()?;
        let first = cue.start_ms / frame;
        let last = (cue.end_ms - 1) / frame;
        if first >= timeline {
            continue;
        }
        for index in [first, last] {
            if index < timeline {
                let start = index * frame;
                let covered = cue.end_ms.min(start.saturating_add(frame)) - cue.start_ms.max(start);
                activity[index as usize] =
                    activity[index as usize].max(covered as f32 / frame as f32);
            }
        }
        let end = last.min(timeline);
        if first + 1 < end {
            interiors.push((first as usize + 1, end as usize));
        }
    }
    interiors.sort_unstable();
    let mut filled = 0;
    for (start, end) in interiors {
        checkpoint()?;
        if start.max(filled) < end {
            for chunk in activity[start.max(filled)..end].chunks_mut(4096) {
                checkpoint()?;
                chunk.fill(1.0);
            }
            filled = end;
        }
    }
    Ok(activity)
}

struct Integral<'a, T> {
    frames: &'a [T],
    prefix: Vec<f64>,
    frame_ms: u64,
    duration_ms: u64,
}

impl<'a, T: Copy + Into<f64>> Integral<'a, T> {
    fn new(frames: &'a [T], vad: &VadResult) -> Self {
        let mut prefix = Vec::with_capacity(frames.len() + 1);
        prefix.push(0.0);
        let mut sum = 0.0;
        for &value in frames {
            sum += value.into();
            prefix.push(sum);
        }
        Self {
            frames,
            prefix,
            frame_ms: u64::from(vad.frame_ms),
            duration_ms: vad.duration_ms,
        }
    }

    fn at(&self, ms: u64) -> f64 {
        let ms = ms.min(self.duration_ms);
        let index = (ms / self.frame_ms).min(self.frames.len() as u64) as usize;
        self.prefix[index] * self.frame_ms as f64
            + self.frames.get(index).map_or(0.0, |&value| value.into())
                * (ms % self.frame_ms) as f64
    }

    fn fraction(&self, start: u64, end: u64) -> f64 {
        (self.at(end) - self.at(start)) / (end - start) as f64
    }
}

fn local_shifts<T: Copy + Into<f64>>(
    cues: &[SubtitleCue],
    order: &[usize],
    groups: &[Group],
    sign_flags: Option<&[bool]>,
    speech: &Integral<'_, T>,
    global: &Global,
    penalty: f64,
) -> Result<Vec<i64>, SyncError> {
    let offsets = &global.candidates;
    let n = offsets.len();
    let states = groups
        .len()
        .checked_mul(n)
        .filter(|&states| states <= 32_000_000)
        .ok_or_else(|| SyncError::Subtitle("too many cue and offset combinations".into()))?;
    let mut traceback = vec![0_u32; states];
    let is_sign = |index: usize| {
        sign_flags
            .and_then(|flags| flags.get(index))
            .copied()
            .unwrap_or(false)
    };
    // PT-14: Scale step-0 departure bias with episode size so weak BGM bleed cannot
    // drag an entire 350-cue episode off global.shift without blocking real 50/50 cuts.
    let dialogue_groups = groups
        .iter()
        .filter(|g| order[g.first..g.end].iter().any(|&i| !is_sign(i)))
        .count();
    let start_bias = 0.5_f64.max(0.04 * dialogue_groups as f64).min(penalty);
    let mut previous: Vec<f64> = offsets
        .iter()
        .map(|&shift| {
            if shift == global.shift {
                0.0
            } else {
                -start_bias
            }
        })
        .collect();
    let mut current = vec![0.0_f64; n];
    let better = |i: usize, j: usize, scores: &[f64]| {
        scores[i] > scores[j] + 1e-9
            || ((scores[i] - scores[j]).abs() <= 1e-9
                && offsets[i].abs_diff(global.shift) < offsets[j].abs_diff(global.shift))
    };
    for (step, group) in groups.iter().enumerate() {
        check_cancelled()?;
        // An earlier offset is legal if its previous cue or overlap group ends before this one starts.
        let room = step.checked_sub(1).map_or(i64::MAX, |prev| {
            group.start_ms.saturating_sub(groups[prev].end_ms) as i64
        });
        let dialogue_count = order[group.first..group.end]
            .iter()
            .filter(|&&index| !is_sign(index))
            .count();
        let mut best = 0;
        let mut limit = 0;
        for (j, &shift) in offsets.iter().enumerate() {
            if j.is_multiple_of(64) {
                check_cancelled()?;
            }
            let legal = shift.saturating_add(room);
            while limit < n && offsets[limit] <= legal {
                if better(limit, best, &previous) {
                    best = limit;
                }
                limit += 1;
            }
            let jump = previous[best] - penalty;
            let (score, parent) = if jump > previous[j] {
                (jump, best)
            } else {
                (previous[j], j)
            };
            let relative_shift = shift.max(-(group.start_ms as i64));
            let value = if dialogue_count == 0 {
                0.0
            } else {
                let sum: f64 = order[group.first..group.end]
                    .iter()
                    .copied()
                    .filter(|&index| !is_sign(index))
                    .map(|index| {
                        let cue = cues[index];
                        let start = cue.start_ms.saturating_add_signed(relative_shift);
                        let end = cue.end_ms.saturating_add_signed(relative_shift);
                        2.0 * speech.fraction(start, end) - 1.0
                    })
                    .sum();
                sum / dialogue_count as f64
            };
            current[j] = score + value;
            traceback[step * n + j] = parent as u32;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    let mut j = 0;
    for i in 1..n {
        if better(i, j, &previous) {
            j = i;
        }
    }
    let mut result = vec![0; groups.len()];
    for i in (0..groups.len()).rev() {
        result[i] = offsets[j];
        j = traceback[i * n + j] as usize;
    }
    Ok(result)
}

fn score<T: Copy + Into<f64>>(cues: &[SubtitleCue], speech: &Integral<'_, T>) -> f64 {
    let total: f64 = cues
        .iter()
        .map(|cue| (cue.end_ms - cue.start_ms) as f64)
        .sum();
    if total <= 0.0 {
        return 0.0;
    }
    let matched: f64 = cues
        .iter()
        .map(|cue| speech.at(cue.end_ms) - speech.at(cue.start_ms))
        .sum();
    (matched / total).clamp(0.0, 1.0)
}

pub(crate) struct Alignment {
    pub cues: Vec<SubtitleCue>,
    pub fps_ratio: f64,
    pub global_offset_ms: i64,
    pub split_segments: Vec<SplitSegment>,
    pub cues_snapped: usize,
    pub cues_end_adjusted: usize,
    pub overlap_score_before: f64,
    pub overlap_score_after: f64,
}

pub(crate) fn align(
    cues: &[SubtitleCue],
    format: SubtitleFormat,
    sign_flags: Option<&[bool]>,
    vad: &VadResult,
    config: &SyncConfig,
    mut diagnostics: Option<&mut crate::SyncDiagnostics>,
    waveform: Option<&Waveform>,
) -> Result<Alignment, SyncError> {
    check_cancelled()?;
    validate_cues(cues, format)?;
    let is_sign = |index: usize| {
        sign_flags
            .and_then(|flags| flags.get(index))
            .copied()
            .unwrap_or(false)
    };
    let weights: Vec<_> = vad
        .probability
        .iter()
        .zip(&vad.activity)
        .map(|(&p, &active)| if active == 0 { 0.0 } else { p.max(0.16) })
        .collect();
    let dialogue_cues: Vec<_> = sign_flags.map_or_else(Vec::new, |flags| {
        cues.iter()
            .zip(flags)
            .filter_map(|(&cue, &sign)| (!sign).then_some(cue))
            .collect()
    });
    let global_cues = if !dialogue_cues.is_empty() && dialogue_cues.len() < cues.len() {
        &dialogue_cues
    } else {
        cues
    };
    let global = global_match(
        global_cues,
        &weights,
        vad.frame_ms,
        config,
        diagnostics.as_deref_mut(),
    )?;
    let plan = TimingPlan::new(cues, format, global.ratio);
    let speech = Integral::new(&weights, vad);
    let binary = Integral::new(&vad.activity, vad);
    let voiced_only_slice = if vad.voiced_activity.is_empty() {
        &vad.activity
    } else {
        &vad.voiced_activity
    };
    let voiced_union_buf: Vec<u8> = vad
        .activity
        .iter()
        .zip(voiced_only_slice)
        .map(|(&a, &v)| a.max(v))
        .collect();
    let voiced_only = Integral::new(voiced_only_slice, vad);
    let voiced_union = Integral::new(&voiced_union_buf, vad);
    let signals = align_cue::CueIntegrals {
        binary: &binary,
        speech: &speech,
        voiced_only: &voiced_only,
        voiced_union: &voiced_union,
    };
    let mut offsets = local_shifts(
        &plan.base,
        &plan.order,
        &plan.groups,
        sign_flags,
        &speech,
        &global,
        config.split_penalty,
    )?;
    if config.max_split_offset_ms > 0 {
        align_cue::refine_group_shifts(
            &plan,
            &signals,
            &vad.segments,
            global.shift,
            config,
            sign_flags,
            &mut offsets,
        )?;
    }
    let mut aligned = plan.base.clone();
    let mut split_segments: Vec<SplitSegment> = Vec::new();
    let mut previous_end = 0_u64;
    for (group, shift) in plan.groups.iter().zip(offsets) {
        check_cancelled()?;
        let (shift, end) = plan.shift_group(group, shift, previous_end, &mut aligned);
        if let Some(previous) = split_segments
            .last_mut()
            .filter(|segment| segment.shift_ms == shift)
        {
            previous.end_cue = group.end;
        } else {
            split_segments.push(SplitSegment {
                start_cue: group.first + 1,
                end_cue: group.end,
                shift_ms: shift,
            });
        }
        previous_end = end;
    }
    plan.repair(&mut aligned);
    let shifted = waveform.map(|_| aligned.clone());
    let mut cues_snapped = 0;
    let mut previous_end = 0;
    for (g, group) in plan.groups.iter().enumerate() {
        check_cancelled()?;
        let indices = &plan.order[group.first..group.end];
        if let [i] = indices
            && !is_sign(*i)
        {
            cues_snapped += usize::from(align_cue::snap_start(
                &mut aligned[*i],
                previous_end,
                vad,
                &signals,
                config,
                align_cue::snap_join_limit(&plan, g, previous_end),
                plan.unit,
            ));
        }
        previous_end = indices
            .iter()
            .map(|&i| aligned[i].end_ms)
            .max()
            .unwrap_or(previous_end);
    }
    let pre_end = (waveform.is_none() && config.end_adjust_ms > 0 && config.trail_out_ms > 0)
        .then(|| aligned.clone());
    let mut cues_end_adjusted = if config.end_adjust_ms > 0 {
        align_cue::refine_ends(
            &plan,
            &mut aligned,
            vad,
            &voiced_union,
            config.end_adjust_ms,
            config.trail_out_ms,
            sign_flags,
        )?
    } else {
        0
    };
    let mut prior = None;
    let mut post_wave = None;
    if let (Some(wave), Some(base)) = (waveform, shifted) {
        if diagnostics.is_some() {
            prior = Some(aligned.clone());
        }
        wave.refine(&plan, &base, &mut aligned, vad, config, sign_flags)?;
        if diagnostics.is_some() {
            post_wave = Some(aligned.clone());
        }
        if config.end_adjust_ms > 0 && config.trail_out_ms > 0 {
            align_cue::apply_open_gap_linger(
                &plan,
                &base,
                &mut aligned,
                vad,
                config.end_adjust_ms,
                config.trail_out_ms,
                sign_flags,
            )?;
        }
        cues_snapped = 0;
        cues_end_adjusted = 0;
        for (cue, before) in aligned.iter().zip(base) {
            cues_snapped += usize::from(cue.start_ms != before.start_ms);
            cues_end_adjusted += usize::from(cue.end_ms != before.end_ms);
        }
    } else if let Some(base) = pre_end {
        cues_end_adjusted += align_cue::apply_open_gap_linger(
            &plan,
            &base,
            &mut aligned,
            vad,
            config.end_adjust_ms,
            config.trail_out_ms,
            sign_flags,
        )?;
    }
    if let Some(trace) = diagnostics {
        trace.split_segments.clone_from(&split_segments);
        trace
            .cue_decisions
            .extend(
                cues.iter()
                    .zip(&aligned)
                    .enumerate()
                    .map(
                        |(cue_index, (before, after))| crate::diagnostics::CueDecisionTrace {
                            cue_index,
                            start_before_ms: before.start_ms,
                            end_before_ms: before.end_ms,
                            start_after_ms: after.start_ms,
                            end_after_ms: after.end_ms,
                            waveform: waveform.zip(prior.as_ref()).zip(post_wave.as_ref()).map(
                                |((wave, original), refined)| {
                                    wave.trace_with_bars(
                                        original[cue_index],
                                        refined[cue_index],
                                        *after,
                                    )
                                },
                            ),
                        },
                    ),
            );
    }
    Ok(Alignment {
        overlap_score_before: score(cues, &binary),
        overlap_score_after: score(&aligned, &binary),
        cues: aligned,
        fps_ratio: global.ratio,
        global_offset_ms: global.shift,
        split_segments,
        cues_snapped,
        cues_end_adjusted,
    })
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;

    #[test]
    fn a_long_subtitle_cue_can_cancel_during_rasterization() {
        let mut calls = 0;
        let result = build_activity_with_check(
            &[SubtitleCue {
                start_ms: 0,
                end_ms: 100000,
            }],
            10000,
            10,
            || {
                calls += 1;
                if calls == 4 {
                    Err(SyncError::Cancelled)
                } else {
                    Ok(())
                }
            },
        );
        assert!(matches!(result, Err(SyncError::Cancelled)));
        assert_eq!(calls, 4);
    }
}
