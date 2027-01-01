use super::align_verify::{scale, scaled_cue};
use super::{FPS_RATIOS, MAX_TIMELINE_FRAMES, build_activity_with_check};
use crate::{SubtitleCue, SyncConfig, SyncDiagnostics, SyncError, check_cancelled};
use rustfft::{FftPlanner, num_complex::Complex};

pub(super) struct Global {
    pub(super) ratio: f64,
    pub(super) shift: i64,
    pub(super) candidates: Vec<i64>,
}

pub(super) fn timeline_size(
    cues: &[SubtitleCue],
    audio_frames: usize,
    frame_ms: u32,
    config: &SyncConfig,
) -> Result<(usize, usize), SyncError> {
    let frame = i64::from(frame_ms);
    let bound = config.max_offset_ms / frame;
    let margin = config.max_split_offset_ms / frame;
    let lag = (bound + margin) as usize;
    let subtitle_end = cues.iter().map(|cue| cue.end_ms).max().unwrap_or(0);
    let needed = (scale(subtitle_end, FPS_RATIOS[2]).div_ceil(frame as u64))
        .min(audio_frames as u64 + lag as u64) as usize;
    let n = needed
        .max(audio_frames)
        .checked_add(lag)
        .and_then(usize::checked_next_power_of_two)
        .filter(|&len| len <= MAX_TIMELINE_FRAMES)
        .ok_or_else(|| SyncError::Audio("timeline exceeds the FFT frame limit".into()))?;
    Ok((needed, n))
}

pub(super) fn global_match(
    cues: &[SubtitleCue],
    weights: &[f32],
    frame_ms: u32,
    config: &SyncConfig,
    mut diagnostics: Option<&mut SyncDiagnostics>,
) -> Result<Global, SyncError> {
    check_cancelled()?;
    let (needed, n) = timeline_size(cues, weights.len(), frame_ms, config)?;
    let frame = i64::from(frame_ms);
    let bound = config.max_offset_ms / frame;
    let margin = config.max_split_offset_ms / frame;
    let mut planner = FftPlanner::<f32>::new();
    let forward = planner.plan_fft_forward(n);
    let inverse = planner.plan_fft_inverse(n);
    let mut scratch = vec![
        Complex::default();
        forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len())
    ];
    let mut weight_prefix = Vec::with_capacity(weights.len() + 1);
    weight_prefix.push(0.0_f64);
    let mut audio_sum = 0.0_f64;
    let mut audio_sq = 0.0_f64;
    for &w in weights {
        let v = f64::from(w);
        audio_sum += v;
        audio_sq += v * v;
        weight_prefix.push(audio_sum);
    }
    let audio_energy = (audio_sq - audio_sum * audio_sum / n as f64).max(0.0);
    let duration_ms = weights.len() as u64 * frame_ms as u64;
    let mut audio = vec![Complex::default(); n];
    for (bin, &weight) in audio.iter_mut().zip(weights) {
        bin.re = weight;
    }
    forward.process_with_scratch(&mut audio, &mut scratch);
    check_cancelled()?;
    let mut work = vec![Complex::default(); n];
    let mut best_score = f64::NEG_INFINITY;
    let mut unity_score = f64::NEG_INFINITY;
    let mut solution = Global {
        ratio: 1.0,
        shift: 0,
        candidates: Vec::new(),
    };
    for &ratio in &FPS_RATIOS[..if config.fps_search {
        FPS_RATIOS.len()
    } else {
        1
    }] {
        check_cancelled()?;
        let scaled: Vec<_> = cues.iter().map(|cue| scaled_cue(*cue, ratio)).collect();
        let subtitle = build_activity_with_check(&scaled, needed, frame_ms, check_cancelled)?;
        let (sum, energy) = stats(&subtitle, n);
        // A cue beyond the FFT window cannot add to the dot product, but still costs energy.
        let tail_energy =
            super::align_energy::activity_tail_energy(&scaled, needed as u64, frame_ms)?;
        let norm = (audio_energy * (energy + tail_energy)).sqrt();
        if energy <= f64::EPSILON || norm <= f64::EPSILON {
            continue;
        }
        work.fill(Complex::default());
        for (bin, weight) in work.iter_mut().zip(subtitle) {
            bin.re = weight;
        }
        forward.process_with_scratch(&mut work, &mut scratch);
        check_cancelled()?;
        for (bin, audio_bin) in work.iter_mut().zip(&audio) {
            *bin = audio_bin * bin.conj();
        }
        inverse.process_with_scratch(&mut work, &mut scratch);
        check_cancelled()?;
        // The shared zero padding permits centered, normalized correlation without wrapping across a searched lag.
        let score = |shift: i64| {
            let dot = f64::from(work[shift.rem_euclid(n as i64) as usize].re) / n as f64;
            (dot - audio_sum * sum / n as f64) / norm
        };
        let mut shift = 0_i64;
        let mut peak = score(0);
        for candidate in -bound..=bound {
            let value = score(candidate);
            if value > peak + 1e-7 || (value - peak).abs() <= 1e-7 && candidate.abs() < shift.abs()
            {
                peak = value;
                shift = candidate;
            }
        }
        // PT-08 / PT-30: Break near-peak box-overlap plateaus using standalone cue-start speech onset contrast.
        // Compute base onset lazily so sharp peaks pay zero extra cue passes.
        let standalone_cues = standalone_onset_cues(&scaled);
        let plateau_radius = 600_i64 / frame.max(1);
        let lo = (shift - plateau_radius).max(-bound);
        let hi = (shift + plateau_radius).min(bound);
        let mut base_onset: Option<f64> = None;
        let mut best_shift = shift;
        let mut best_onset = f64::NEG_INFINITY;
        let mut best_corr = peak;
        for candidate in lo..=hi {
            if candidate.abs_diff(shift) * (frame as u64) < 40 {
                continue;
            }
            let corr = score(candidate);
            if corr < peak - 0.025 {
                continue;
            }
            let baseline = *base_onset.get_or_insert_with(|| {
                let value = onset_contrast(
                    &standalone_cues,
                    &weight_prefix,
                    duration_ms,
                    frame_ms,
                    shift,
                );
                best_onset = value;
                value
            });
            let onset = onset_contrast(
                &standalone_cues,
                &weight_prefix,
                duration_ms,
                frame_ms,
                candidate,
            );
            let better = onset > best_onset + 1e-7
                || ((onset - best_onset).abs() <= 1e-7
                    && (corr > best_corr + 1e-7
                        || ((corr - best_corr).abs() <= 1e-7
                            && candidate.abs_diff(shift) < best_shift.abs_diff(shift))));
            if better && onset > baseline + 1e-7 {
                best_shift = candidate;
                best_onset = onset;
                best_corr = corr;
            }
        }
        if let Some(baseline) = base_onset
            && best_shift != shift
            && ((best_corr >= peak - 0.010 && best_onset > baseline + 0.04)
                || best_onset > baseline + 0.08)
        {
            shift = best_shift;
        }
        // Require more than a small correlation gain before retiming the whole subtitle.
        if ratio == 1.0 {
            unity_score = peak;
        } else if peak <= unity_score + 0.02 {
            continue;
        }
        if let Some(trace) = &mut diagnostics {
            trace
                .global_candidates
                .push(crate::diagnostics::GlobalCandidateTrace {
                    fps_ratio: ratio,
                    offset_ms: shift * frame,
                    score: peak,
                });
        }
        if peak <= best_score + 1e-7 {
            continue;
        }
        best_score = peak;
        let step = 100_u32.div_ceil(frame_ms) as i64;
        let mut candidates = vec![shift];
        candidates.extend((-margin / step..=margin / step).map(|i| shift + i * step));
        candidates.extend([shift - margin, shift + margin]);
        let mut peaks: Vec<_> = (shift - margin..=shift + margin)
            .map(|candidate| (score(candidate), candidate))
            .collect();
        peaks.sort_unstable_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then(a.1.abs_diff(shift).cmp(&b.1.abs_diff(shift)))
        });
        let mut selected = vec![shift];
        for (_, candidate) in peaks {
            if selected
                .iter()
                .all(|&other| candidate.abs_diff(other) >= step as u64)
            {
                selected.push(candidate);
                if selected.len() == 13 {
                    break;
                }
            }
        }
        candidates.extend(selected);
        candidates.sort_unstable();
        candidates.dedup();
        solution = Global {
            ratio,
            shift: shift * frame,
            candidates: candidates.into_iter().map(|value| value * frame).collect(),
        };
    }
    if solution.candidates.is_empty() {
        return Err(SyncError::Subtitle(
            "no timed cue is within the audio alignment window".into(),
        ));
    }
    Ok(solution)
}

fn mean_weight(prefix: &[f64], start_ms: u64, end_ms: u64, frame_ms: u64) -> f64 {
    let frames = prefix.len().saturating_sub(1) as u64;
    let a = (start_ms / frame_ms).min(frames) as usize;
    let b = end_ms.div_ceil(frame_ms).min(frames) as usize;
    if b <= a {
        0.0
    } else {
        (prefix[b] - prefix[a]) / (b - a) as f64
    }
}

fn standalone_onset_cues(cues: &[SubtitleCue]) -> Vec<SubtitleCue> {
    let mut sorted = cues.to_vec();
    sorted.sort_unstable_by_key(|cue| (cue.start_ms, cue.end_ms));
    let mut standalone = Vec::with_capacity(sorted.len());
    let mut prev_end = 0_u64;
    for (idx, cue) in sorted.iter().enumerate() {
        if idx == 0 || cue.start_ms >= prev_end.saturating_add(200) {
            standalone.push(*cue);
        }
        prev_end = prev_end.max(cue.end_ms);
    }
    if standalone.len() >= 8 {
        standalone
    } else {
        cues.to_vec()
    }
}

fn onset_contrast(
    cues: &[SubtitleCue],
    prefix: &[f64],
    duration_ms: u64,
    frame_ms: u32,
    shift_frames: i64,
) -> f64 {
    let frame = u64::from(frame_ms.max(1));
    let mut sum = 0.0_f64;
    let mut count = 0_u64;
    for cue in cues {
        // Align the raw subtitle start directly to speech onset (lead_in_ms is applied later by snap_start).
        let t = cue.start_ms as i64 + shift_frames * frame as i64;
        if t < 0 || t as u64 >= duration_ms {
            continue;
        }
        let t = t as u64;
        let pre = mean_weight(prefix, t.saturating_sub(150), t, frame);
        let post = mean_weight(prefix, t, (t + 200).min(duration_ms), frame);
        sum += post - pre;
        count += 1;
    }
    if count > 0 { sum / count as f64 } else { 0.0 }
}

fn stats(signal: &[f32], n: usize) -> (f64, f64) {
    let (sum, squares) = signal
        .iter()
        .map(|&value| f64::from(value))
        .fold((0.0, 0.0), |(s, sq), value| (s + value, sq + value * value));
    (sum, (squares - sum * sum / n as f64).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p090_preflight_timeline() {
        let config = SyncConfig {
            max_offset_ms: 100,
            max_split_offset_ms: 30,
            ..SyncConfig::default()
        };
        for rate in [8000, 16_000, 44_100] {
            let last = (MAX_TIMELINE_FRAMES as u64 - 13) * u64::from(rate / 100);
            assert!(super::super::preflight_pcm(&[], &config, rate, last).is_ok());
            assert!(super::super::preflight_pcm(&[], &config, rate, last - 1).is_ok());
            assert!(super::super::preflight_pcm(&[], &config, rate, last + 1).is_err());
        }
    }
}
