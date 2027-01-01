//! Resolve isolated speech edges with non-overlapping 10 ms PCM windows.
use super::{SubtitleCue, SyncConfig, SyncError, TimingPlan, align_cue, check_cancelled};
use crate::{diagnostics::WaveformTrace, vad::VadResult};

pub(crate) struct Waveform(Vec<u16>);

#[cfg(test)]
thread_local! {
    pub(crate) static BUILD_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Waveform {
    pub(crate) fn new(pcm: &[i16], rate: u32) -> Result<Self, SyncError> {
        #[cfg(test)]
        BUILD_COUNT.set(BUILD_COUNT.get() + 1);
        let frames = (pcm.len() as u64 * 100).div_ceil(u64::from(rate)) as usize;
        let mut levels = Vec::with_capacity(frames);
        for i in 0..frames {
            if i.is_multiple_of(256) {
                check_cancelled()?;
            }
            // Fractional samples per frame must not accumulate rounding drift.
            let sample = |i: usize| (i as u64 * u64::from(rate) / 100) as usize;
            let block = &pcm[sample(i)..sample(i + 1).min(pcm.len())];
            let energy = block
                .iter()
                .map(|&v| i64::from(v).pow(2) as u64)
                .sum::<u64>();
            levels.push((energy / block.len() as u64).isqrt() as u16);
        }
        Ok(Self(levels))
    }

    // A single peak or multiple plausible edges cannot identify the speaker.
    fn edge(&self, at: u64, rise: bool) -> Option<u64> {
        let radius = if rise { 200 } else { 250 };
        let first = at.saturating_sub(radius).div_ceil(10).max(12);
        let last = ((at + radius) / 10).min((self.0.len() as u64).saturating_sub(12));
        let mut found = None;
        for frame in first..=last {
            let i = frame as usize;
            let (quiet, loud) = if rise {
                (&self.0[i - 12..i], &self.0[i..i + 6])
            } else {
                (&self.0[i..i + 12], &self.0[i - 6..i])
            };
            let threshold = quiet.iter().copied().max()?.max(15).saturating_mul(3);
            if loud[if rise { 0 } else { 5 }] >= threshold
                && loud.iter().filter(|&&v| v >= threshold).count() >= 5
            {
                if found.is_some() {
                    return None;
                }
                found = Some(frame * 10);
            }
        }
        found
    }

    pub(super) fn refine(
        &self,
        plan: &TimingPlan,
        shifted: &[SubtitleCue],
        aligned: &mut [SubtitleCue],
        vad: &VadResult,
        config: &SyncConfig,
        sign_flags: Option<&[bool]>,
    ) -> Result<(), SyncError> {
        let is_sign = |index: usize| {
            sign_flags
                .and_then(|flags| flags.get(index))
                .copied()
                .unwrap_or(false)
        };
        let voiced = |start: u64, end: u64| {
            let first = (start / 10) as usize;
            let last = (end / 10) as usize;
            vad.voiced_activity
                .get(first..last)
                .is_some_and(|frames| frames.iter().filter(|&&v| v == 1).count() >= 4)
        };
        let speech_islands = if vad.raw_segments.is_empty() {
            &vad.segments
        } else {
            &vad.raw_segments
        };
        let next_speech_cap = |offset: u64| {
            speech_islands
                .get(speech_islands.partition_point(|span| span.start_ms <= offset))
                .map_or(u64::MAX, |span| span.start_ms.saturating_sub(20))
        };
        let mut previous_end = 0;
        for (g, group) in plan.groups.iter().enumerate() {
            check_cancelled()?;
            let indices = &plan.order[group.first..group.end];
            if let &[i] = indices
                && !is_sign(i)
            {
                let cue = aligned[i];
                let base = shifted[i];
                let lead = config.lead_in_ms;
                let joined = g > 0
                    && align_cue::joined_gap(plan.groups[g - 1].end_ms, group.start_ms).is_some();
                if !joined
                    && config.snap_ms > 0
                    && base.end_ms - base.start_ms >= 500
                    && let Some(onset) = self.edge(cue.start_ms + lead, true)
                    && let Some(start) = onset.checked_sub(lead).map(|t| t / plan.unit * plan.unit)
                    && start > 0
                    && start + 30 <= cue.start_ms
                    && start >= previous_end + 20
                    && start <= base.start_ms
                    && base.start_ms - start <= config.snap_ms
                    && voiced(onset, onset + 180)
                {
                    aligned[i].start_ms = start;
                }
                let (_, high) = align_cue::end_bounds(plan, g, aligned, vad.duration_ms);
                let trail = config.trail_out_ms;
                let joined_next = plan.groups.get(g + 1).is_some_and(|next| {
                    align_cue::joined_gap(group.end_ms, next.start_ms).is_some()
                });
                if config.end_adjust_ms > 0
                    && trail > 0
                    && !joined_next
                    && base.end_ms == cue.end_ms
                    && let Some(offset) = self.edge(cue.end_ms.saturating_sub(250), false)
                    && voiced(offset.saturating_sub(180), offset)
                {
                    let end = offset + trail;
                    if end >= cue.end_ms + 30
                        && end - cue.end_ms <= config.end_adjust_ms
                        && end <= high
                        && end >= cue.start_ms + 900
                        // A full waveform trail must not run into a different phrase.
                        // The open-gap pass can still apply a shorter safe extension.
                        && end <= next_speech_cap(offset)
                    {
                        aligned[i].end_ms = end;
                    }
                }
            }
            previous_end = indices
                .iter()
                .map(|&i| aligned[i].end_ms.max(shifted[i].end_ms))
                .max()
                .unwrap_or(previous_end);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn trace(&self, prior: SubtitleCue, cue: SubtitleCue) -> WaveformTrace {
        self.trace_with_bars(prior, cue, cue)
    }

    pub(super) fn trace_with_bars(
        &self,
        prior: SubtitleCue,
        refined: SubtitleCue,
        bars_cue: SubtitleCue,
    ) -> WaveformTrace {
        // Four bars of context on each side, 24 across the actual cue.
        let mut levels = [0_u16; 32];
        let boundary = |i: u64| match i {
            0..=4 => bars_cue.start_ms.saturating_sub((4 - i) * 125),
            5..=28 => bars_cue.start_ms + (bars_cue.end_ms - bars_cue.start_ms) * (i - 4) / 24,
            _ => bars_cue.end_ms + (i - 28) * 125,
        };
        for (i, level) in levels.iter_mut().enumerate() {
            let first = (boundary(i as u64) / 10) as usize;
            let last = boundary(i as u64 + 1).div_ceil(10) as usize;
            if let Some(slice) = self.0.get(first..last.min(self.0.len())) {
                // Bound work for overlapping, multi-hour ASS events.
                *level = slice
                    .iter()
                    .step_by(slice.len().div_ceil(128).max(1))
                    .copied()
                    .max()
                    .unwrap_or(0);
            }
        }
        let peak = levels.iter().copied().max().unwrap_or(0).max(1);
        let bars = levels
            .iter()
            .map(|v| {
                ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']
                    [(u32::from(*v) * 7 / u32::from(peak)) as usize]
            })
            .collect();
        WaveformTrace {
            bars,
            advanced_ms: prior.start_ms.saturating_sub(refined.start_ms),
            extended_ms: refined.end_ms.saturating_sub(prior.end_ms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SubtitleFormat;

    fn cue(start_ms: u64, end_ms: u64) -> SubtitleCue {
        SubtitleCue { start_ms, end_ms }
    }

    fn refine(input: &[SubtitleCue], voiced: bool, config: SyncConfig) -> Vec<SubtitleCue> {
        let plan = TimingPlan::new(input, SubtitleFormat::Ass, 1.0);
        let mut result = input.to_vec();
        let mut data = vec![0; 300];
        data[100..200].fill(2000);
        let mut vad = crate::vad::extract_speech_activity(&[0; 48000], 16000, 10);
        vad.voiced_activity = vec![0; 300];
        if voiced {
            vad.voiced_activity[100..200].fill(1);
        }
        Waveform(data)
            .refine(&plan, input, &mut result, &vad, &config, None)
            .unwrap();
        result
    }

    #[test]
    fn pad_and_measure_each_side_but_require_voice_and_respect_disabled_controls() {
        let input = [cue(1050, 2100)];
        assert_eq!(
            refine(&input, true, SyncConfig::default()),
            [cue(950, 2450)]
        );
        assert_eq!(refine(&input, false, SyncConfig::default()), input);
        for limit in [0, 40] {
            let config = SyncConfig {
                snap_ms: limit,
                end_adjust_ms: limit,
                ..SyncConfig::default()
            };
            assert_eq!(refine(&input, true, config), input);
        }
        let config = SyncConfig {
            lead_in_ms: 85,
            ..SyncConfig::default()
        };
        assert_eq!(refine(&input, true, config), [cue(910, 2450)]);
    }

    #[test]
    fn preserve_joined_and_overlapping_ass_groups() {
        for group in [
            vec![cue(10, 990), cue(1050, 2100), cue(2140, 2600)],
            vec![cue(1050, 2100), cue(1600, 2300)],
        ] {
            assert_eq!(refine(&group, true, SyncConfig::default()), group);
        }
    }

    #[test]
    fn competing_attacks_and_single_clicks_are_not_boundaries() {
        let mut values = vec![0; 100];
        values[48] = 30000;
        assert_eq!(Waveform(values.clone()).edge(500, true), None);
        values[48] = 0;
        values[32..39].fill(2500);
        values[56..64].fill(3500);
        assert_eq!(Waveform(values).edge(500, true), None);
        assert_eq!(Waveform(Vec::new()).edge(0, true), None);
    }

    #[test]
    fn waveform_linger_respects_the_next_speech_island() {
        use crate::vad::TimeSpan;

        let input = [cue(1050, 2100)];
        let mut levels = vec![0; 400];
        levels[100..200].fill(2000);
        levels[220..280].fill(2000);
        let wave = Waveform(levels);
        assert_eq!(wave.edge(1850, false), Some(2000));
        let islands = vec![
            TimeSpan {
                start_ms: 1000,
                end_ms: 2000,
            },
            TimeSpan {
                start_ms: 2200,
                end_ms: 2800,
            },
        ];
        let config = SyncConfig {
            snap_ms: 0,
            ..SyncConfig::default()
        };
        let mut vad = crate::vad::extract_speech_activity(&[0; 64000], 16000, 10);
        vad.voiced_activity = vec![0; 400];
        vad.voiced_activity[100..200].fill(1);
        vad.voiced_activity[220..280].fill(1);
        for raw in [true, false] {
            // Primary islands can remain distinct even when the padded VAD merges them.
            vad.raw_segments = if raw { islands.clone() } else { Vec::new() };
            vad.segments = if raw {
                vec![TimeSpan {
                    start_ms: 1000,
                    end_ms: 2800,
                }]
            } else {
                islands.clone()
            };
            for format in [SubtitleFormat::Ass, SubtitleFormat::Srt] {
                let plan = TimingPlan::new(&input, format, 1.0);
                let mut result = input;
                wave.refine(&plan, &input, &mut result, &vad, &config, None)
                    .unwrap();
                // A full 450 ms waveform trail would cross the second speech island.
                assert_eq!(result, input, "{format:?}, raw={raw}");

                // The ordinary open-gap pass can still extend safely to 20 ms
                // before the next speech onset.
                let changed = align_cue::apply_open_gap_linger(
                    &plan,
                    &input,
                    &mut result,
                    &vad,
                    config.end_adjust_ms,
                    config.trail_out_ms,
                    None,
                )
                .unwrap();
                assert_eq!(changed, 1);
                assert_eq!(result, [cue(1050, 2180)]);
            }
        }
    }

    #[test]
    fn fractional_frame_rates_keep_position_and_capture_full_scale_audio() {
        let mut samples = vec![0; 11025];
        samples.extend([i16::MIN; 11025]);
        samples.push(0);
        let wave = Waveform::new(&samples, 11025).unwrap();
        assert_eq!(wave.0.len(), 201);
        assert_eq!(wave.edge(1000, true), Some(1000));
        let trace = wave.trace(cue(1100, 1800), cue(1000, 2000));
        assert_eq!(trace.advanced_ms, 100);
        assert_eq!(trace.extended_ms, 200);
        assert_eq!(trace.bars, format!("▁▁▁▁{}▁▁▁▁", "█".repeat(24)));
    }
}
