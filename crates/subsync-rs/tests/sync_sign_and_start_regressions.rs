use subsync_rs::{
    SubtitleDocument, SyncConfig, sync_subtitles_with_vad,
    vad::{TimeSpan, VadResult},
};

fn build_vad(duration_ms: u64, spans: &[(u64, u64)]) -> VadResult {
    let frame_ms = 10_u32;
    let total = duration_ms.div_ceil(u64::from(frame_ms)) as usize;
    let mut activity = vec![0_u8; total];
    let mut probability = vec![0.0_f32; total];
    let mut sorted = spans.to_vec();
    sorted.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (s, e) in sorted {
        if let Some(last) = merged.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
        } else {
            merged.push((s, e));
        }
    }
    let mut segments = Vec::new();
    for (start_ms, end_ms) in merged {
        segments.push(TimeSpan { start_ms, end_ms });
        let a = (start_ms / u64::from(frame_ms)) as usize;
        let b = (end_ms.div_ceil(u64::from(frame_ms)) as usize).min(total);
        for i in a..b {
            activity[i] = 1;
            probability[i] = 0.95;
        }
    }
    VadResult {
        frame_ms,
        duration_ms,
        probability,
        activity,
        voiced_activity: Vec::new(),
        segments: segments.clone(),
        raw_segments: segments,
        onset_anchors_ms: Vec::new(),
    }
}

#[test]
fn pt01_overlapping_stat_card_signs_never_trigger_false_mid_episode_split() {
    let mut ass = String::from(
        "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    let mut spans = Vec::new();
    // 10 spoken dialogue cues shifted uniformly -1160 ms relative to audio.
    for i in 0..10 {
        let audio_s = 10_000 + i * 5_000;
        let audio_e = audio_s + 2_000;
        spans.push((audio_s, audio_e));
        let sub_s = audio_s - 1_160;
        let sub_e = audio_e - 1_160;
        ass.push_str(&format!(
            "Dialogue: 0,0:00:{:02}.{:02},0:00:{:02}.{:02},Default,,0,0,0,,Line {i}\n",
            sub_s / 1000,
            (sub_s % 1000) / 10,
            sub_e / 1000,
            (sub_e % 1000) / 10
        ));
    }
    // 32 overlapping fighter stat-card signs at 00:32 where audio is noisy/silent at -1.34s.
    spans.push((30_660, 32_660));
    for k in 0..32 {
        let style = if k % 2 == 0 { "fighter1" } else { "fighter2" };
        ass.push_str(&format!(
            "Dialogue: 1,0:00:32.00,0:00:34.00,{style},,0,0,0,,{{\\pos(500,{})}}Stat {k}\n",
            50 + k * 10
        ));
    }
    let mut doc = SubtitleDocument::parse(&ass, None).expect("parse ass");
    let vad = build_vad(70_000, &spans);
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 5_000,
        max_split_offset_ms: 3_000,
        split_penalty: 7.0,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    assert!(
        report
            .split_segments
            .iter()
            .all(|seg| seg.shift_ms.abs_diff(report.global_offset_ms) <= 300),
        "unexpected false split on sign card: {:?}",
        report.split_segments
    );
    // All 32 overlapping sign lines must stay frame-locked together.
    let sign_starts: Vec<u64> = doc.cues[10..].iter().map(|c| c.start_ms).collect();
    assert!(sign_starts.iter().all(|&s| s == sign_starts[0]));
}

#[test]
fn pt07_title_layers_stay_frame_locked_during_op_audio() {
    let mut ass = String::from(
        "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    let mut spans = vec![
        // Competing noise near OP Title1 start.
        (2_500, 3_600),
        (5_000, 8_000),
    ];
    ass.push_str("Dialogue: 0,0:00:01.00,0:00:03.00,Title1,,0,0,0,,Title line 1\n");
    ass.push_str("Dialogue: 0,0:00:03.00,0:00:05.00,Title2,,0,0,0,,Title line 2\n");
    ass.push_str("Dialogue: 0,0:00:05.00,0:00:07.00,Ep Title,,0,0,0,,Episode title\n");
    for i in 0..8 {
        let audio_s = 12_000 + i * 4_000;
        spans.push((audio_s, audio_s + 2_000));
        let sub_s = audio_s - 1_120;
        let sub_e = audio_s + 2_000 - 1_120;
        ass.push_str(&format!(
            "Dialogue: 0,0:00:{:02}.{:02},0:00:{:02}.{:02},Default,,0,0,0,,Talk {i}\n",
            sub_s / 1000,
            (sub_s % 1000) / 10,
            sub_e / 1000,
            (sub_e % 1000) / 10
        ));
    }
    let mut doc = SubtitleDocument::parse(&ass, None).expect("parse ass");
    let vad = build_vad(50_000, &spans);
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 5_000,
        max_split_offset_ms: 2_000,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    // Exact original title durations and relative adjacency must be preserved frame-locked.
    let (t1, t2, ep) = (doc.cues[0], doc.cues[1], doc.cues[2]);
    assert_eq!(
        t1.end_ms, t2.start_ms,
        "Title1/Title2 desynced: {t1:?} {t2:?}"
    );
    assert_eq!(t1.end_ms - t1.start_ms, 2_000, "Title1 duration changed");
    assert_eq!(ep.end_ms - ep.start_ms, 2_000, "Ep Title duration changed");
    assert_eq!(
        (t1.start_ms as i64 - 1_000).abs_diff(report.global_offset_ms),
        0,
        "Title1 must follow global_offset_ms={}",
        report.global_offset_ms
    );
}

#[test]
fn pt02_weak_initial_hangover_cannot_override_global_shift_for_free() {
    // 10 cues aligned with +1160 ms speech, plus tiny extra VAD hangover covering -200 ms.
    let mut srt = String::new();
    let mut spans = Vec::new();
    for i in 0..10 {
        let speech_s = 10_000 + i * 5_000;
        let speech_e = speech_s + 2_200;
        // Include 150 ms pre-speech bleed so binary activity alone is ambiguous at 0 ms..+200 ms,
        // while continuous probability favors the exact +1160 ms alignment.
        spans.push((speech_s - 150, speech_e));
        let sub_s = speech_s - 1_160;
        let sub_e = speech_e - 1_160;
        srt.push_str(&format!(
            "{}\n00:00:{:02},{:03} --> 00:00:{:02},{:03}\nLine {i}\n\n",
            i + 1,
            sub_s / 1000,
            sub_s % 1000,
            sub_e / 1000,
            sub_e % 1000
        ));
    }
    let mut doc = SubtitleDocument::parse(&srt, None).expect("parse srt");
    let mut vad = build_vad(70_000, &spans);
    for i in 0..10 {
        let bleed_a = (10_000 + i * 5_000 - 150) / 10;
        let bleed_b = (10_000 + i * 5_000) / 10;
        for f in bleed_a..bleed_b {
            vad.probability[f as usize] = 0.20;
        }
    }
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 5_000,
        max_split_offset_ms: 2_000,
        split_penalty: 7.0,
        snap_ms: 0,
        end_adjust_ms: 0,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    assert_eq!(report.split_segments.len(), 1);
    assert_eq!(report.split_segments[0].shift_ms, report.global_offset_ms);
}

#[test]
fn pt08_global_match_breaks_hangover_plateau_using_speech_onsets() {
    // 10 cues whose true start matches -1160 ms speech, with a 420 ms post-speech tail
    // so raw FFT tie-breaking (preferring smaller |shift|) would land near -740 ms without PT-08.
    let mut srt = String::new();
    let mut spans = Vec::new();
    for i in 0..10 {
        let speech_s = 10_000 + i * 5_000;
        let speech_e = speech_s + 2_200;
        // Include a quiet post-speech hangover tail so shifting +420 ms barely drops overlap.
        spans.push((speech_s, speech_e + 420));
        let sub_s = speech_s + 1_160;
        let sub_e = speech_e + 1_160;
        srt.push_str(&format!(
            "{}\n00:00:{:02},{:03} --> 00:00:{:02},{:03}\nLine {i}\n\n",
            i + 1,
            sub_s / 1000,
            sub_s % 1000,
            sub_e / 1000,
            sub_e % 1000
        ));
    }
    let mut doc = SubtitleDocument::parse(&srt, None).expect("parse srt");
    let vad = build_vad(70_000, &spans);
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 5_000,
        max_split_offset_ms: 0,
        snap_ms: 0,
        end_adjust_ms: 0,
        lead_in_ms: 0,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    assert!(
        report.global_offset_ms.abs_diff(-1_160) <= 20,
        "expected onset-resolved offset ~-1160 ms, got {} ms",
        report.global_offset_ms
    );
}

#[test]
fn pt11_positioned_battlechat_and_credits_stay_frame_locked_as_signs() {
    let mut ass = String::from(
        "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    let mut spans = Vec::new();
    for i in 0..8 {
        let s = 12_000 + i * 4_000;
        spans.push((s, s + 2_000));
        let sub_s = s - 1_000;
        let sub_e = s + 2_000 - 1_000;
        let style = if i % 2 == 0 {
            "Flashback_Italics"
        } else {
            "DefaultItaly"
        };
        ass.push_str(&format!(
            "Dialogue: 0,0:00:{:02}.{:02},0:00:{:02}.{:02},{style},,0,0,0,,Line {i}\n",
            sub_s / 1000,
            (sub_s % 1000) / 10,
            sub_e / 1000,
            (sub_e % 1000) / 10
        ));
    }
    // Competing audio burst near positioned BattleChat overlay and Eyecatch.
    spans.push((2_000, 3_500));
    ass.push_str(
        "Dialogue: 1,0:00:02.00,0:00:04.00,BattleChat-low,,0,0,0,,{\\pos(693,915)}Skill\n",
    );
    ass.push_str("Dialogue: 1,0:00:02.00,0:00:04.00,Eyecatch,,0,0,0,,Break\n");
    let mut doc = SubtitleDocument::parse(&ass, None).expect("parse ass");
    let vad = build_vad(50_000, &spans);
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 4_000,
        max_split_offset_ms: 2_000,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    let bc = doc.cues[8];
    let eye = doc.cues[9];
    assert_eq!(bc.end_ms - bc.start_ms, 2_000);
    assert_eq!(eye.end_ms - eye.start_ms, 2_000);
    assert_eq!(bc.start_ms as i64 - 2_000, report.global_offset_ms);
    assert_eq!(eye.start_ms as i64 - 2_000, report.global_offset_ms);
}

#[test]
fn pt08_synthetic_v36_tone_keeps_exact_reference_timing() {
    // Matches CI's `Compare sync with 3.6 on identical audio` synthetic waveform and SRT cues.
    let rate = 16_000_u32;
    let duration_s = 30_usize;
    let mut pcm = Vec::with_capacity(rate as usize * duration_s);
    for n in 0..(rate as usize * duration_s) {
        let t = n as f64 / f64::from(rate);
        let sample = if (t % 3.0) < 1.2 {
            let tau = std::f64::consts::TAU;
            0.1 * ((tau * 400.0 * t).sin() + (tau * 1200.0 * t).sin() + (tau * 2400.0 * t).sin())
        } else {
            0.0
        };
        pcm.push((sample * 32_767.0).round() as i16);
    }
    let mut srt = String::new();
    for i in 1..10_u64 {
        let s = 3 * i;
        let e = 3 * i + 1;
        srt.push_str(&format!(
            "{i}\n00:{:02}:{:02},050 --> 00:{:02}:{:02},250\nSpeech\n\n",
            s / 60,
            s % 60,
            e / 60,
            e % 60
        ));
    }
    for trail in [250_u64, 450_u64] {
        let mut doc = SubtitleDocument::parse(&srt, None).expect("parse synthetic srt");
        let config = SyncConfig {
            fps_search: false,
            max_offset_ms: 1_000,
            max_split_offset_ms: 500,
            trail_out_ms: trail,
            ..SyncConfig::default()
        };
        let report =
            subsync_rs::sync_subtitles_with_pcm(&mut doc, &pcm, rate, &config, None).expect("sync");
        assert_eq!(report.global_offset_ms, -40);
        for (idx, cue) in doc.cues.iter().enumerate() {
            let i = idx as u64 + 1;
            assert_eq!(
                cue.start_ms,
                3_000 * i - 60,
                "cue {i} start mismatch (trail={trail}, global_offset_ms={})",
                report.global_offset_ms
            );
            assert_eq!(
                cue.end_ms,
                3_000 * i + 1_200 + trail,
                "cue {i} end mismatch (trail={trail}, global_offset_ms={})",
                report.global_offset_ms
            );
        }
    }
}

#[test]
fn pt30_standalone_onset_contrast_fixes_50ms_early_plateau() {
    // 10 standalone cues + 10 immediately joined follower cues where speech starts at
    // 5_000 + i*4_000 ms (and follower continues speech). With a +50 ms early subtitle
    // plateau, standalone onset contrast must pick the true onset over the box-overlap peak.
    let mut srt = String::new();
    let mut spans = Vec::new();
    for i in 0..10_u64 {
        let base = 5_000 + i * 4_000;
        // Standalone cue speech [base .. base+1000], followed by chained cue [base+1000 .. base+2000].
        spans.push((base, base + 2_000));
        // Authored 50 ms early relative to speech (Wait: shift +50 ms aligns start to onset).
        let s1 = base - 50;
        let e1 = base + 950;
        let s2 = base + 950;
        let e2 = base + 1_950;
        srt.push_str(&format!(
            "{}\n{:02}:{:02}:{:02},{:03} --> {:02}:{:02}:{:02},{:03}\nLine A{i}\n\n",
            i * 2 + 1,
            s1 / 3_600_000,
            (s1 / 60_000) % 60,
            (s1 / 1_000) % 60,
            s1 % 1_000,
            e1 / 3_600_000,
            (e1 / 60_000) % 60,
            (e1 / 1_000) % 60,
            e1 % 1_000,
        ));
        srt.push_str(&format!(
            "{}\n{:02}:{:02}:{:02},{:03} --> {:02}:{:02}:{:02},{:03}\nLine B{i}\n\n",
            i * 2 + 2,
            s2 / 3_600_000,
            (s2 / 60_000) % 60,
            (s2 / 1_000) % 60,
            s2 % 1_000,
            e2 / 3_600_000,
            (e2 / 60_000) % 60,
            (e2 / 1_000) % 60,
            e2 % 1_000,
        ));
    }
    let duration_ms = 50_000_u64;
    let mut activity = vec![0_u8; duration_ms as usize / 10];
    for &(s, e) in &spans {
        activity[s as usize / 10..e as usize / 10].fill(1);
    }
    let vad = VadResult {
        raw_segments: spans
            .iter()
            .map(|&(start_ms, end_ms)| TimeSpan { start_ms, end_ms })
            .collect(),
        onset_anchors_ms: Vec::new(),
        voiced_activity: activity.clone(),
        frame_ms: 10,
        duration_ms,
        probability: activity.iter().map(|&v| f32::from(v)).collect(),
        activity,
        segments: spans
            .into_iter()
            .map(|(start_ms, end_ms)| TimeSpan { start_ms, end_ms })
            .collect(),
    };
    let mut doc = SubtitleDocument::parse(&srt, None).expect("parse pt30 srt");
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 500,
        max_split_offset_ms: 0,
        snap_ms: 0,
        end_adjust_ms: 0,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync pt30");
    assert_eq!(report.global_offset_ms, 50);
}

#[test]
fn pt14_heavy_bgm_bleed_cannot_drag_whole_episode_off_global_shift() {
    // 200 cues with global peak at +160 ms, plus slight weak BGM bleed early that
    // could only yield tiny per-cue correlation gain if step-0 bias were flat 0.5.
    let mut srt = String::new();
    let mut spans = Vec::new();
    for i in 0..200_u64 {
        let speech_s = 5_000 + i * 5_000;
        let speech_e = speech_s + 2_000;
        spans.push((speech_s, speech_e));
        // Add tiny 30 ms pre-bleed before speech so shifting -200 ms touches weak frames.
        let sub_s = speech_s - 160;
        let sub_e = speech_e - 160;
        srt.push_str(&format!(
            "{}\n{:02}:{:02}:{:02},{:03} --> {:02}:{:02}:{:02},{:03}\nLine {i}\n\n",
            i + 1,
            sub_s / 3_600_000,
            (sub_s / 60_000) % 60,
            (sub_s / 1_000) % 60,
            sub_s % 1_000,
            sub_e / 3_600_000,
            (sub_e / 60_000) % 60,
            (sub_e / 1_000) % 60,
            sub_e % 1_000,
        ));
    }
    let mut doc = SubtitleDocument::parse(&srt, None).expect("parse srt");
    let mut vad = build_vad(1_010_000, &spans);
    for i in 0..200_u64 {
        let b_start = (5_000 + i * 5_000 - 200) / 10;
        for f in b_start..(b_start + 20) {
            vad.probability[f as usize] = 0.51;
            vad.activity[f as usize] = 1;
        }
    }
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 2_000,
        max_split_offset_ms: 1_000,
        snap_ms: 0,
        end_adjust_ms: 0,
        ..SyncConfig::default()
    };
    let report = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    assert!(
        report.split_segments[0]
            .shift_ms
            .abs_diff(report.global_offset_ms)
            <= 20,
        "step-0 bias failed to anchor body to global_offset_ms={}: {:?}",
        report.global_offset_ms,
        report.split_segments.first()
    );
}

#[test]
fn pt21_quiet_isolated_cue_never_jumps_onto_distant_non_onset_noise() {
    // 8 clear cues aligned at 0 ms, plus 1 quiet whispered cue near a weak background hum
    // 600 ms away (no sharp speech onset).
    let mut srt = String::new();
    let mut spans = Vec::new();
    for i in 0..8_u64 {
        let s = 5_000 + i * 6_000;
        spans.push((s, s + 2_000));
        srt.push_str(&format!(
            "{}\n00:00:{:02},000 --> 00:00:{:02},000\nTalk {i}\n\n",
            i + 1,
            s / 1_000,
            (s + 2_000) / 1_000
        ));
    }
    // Whispered cue at 54_000..55_000, with continuous flat noise spanning 52_500..54_500 (no onset).
    spans.push((52_500, 54_500));
    srt.push_str("9\n00:00:54,000 --> 00:00:55,000\n...\n\n");
    let mut doc = SubtitleDocument::parse(&srt, None).expect("parse srt");
    let vad = build_vad(60_000, &spans);
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 1_000,
        max_split_offset_ms: 1_000,
        snap_ms: 0,
        end_adjust_ms: 0,
        ..SyncConfig::default()
    };
    let _ = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    assert!(
        doc.cues[8].start_ms.abs_diff(54_000) <= 200,
        "quiet cue jumped too far: {}",
        doc.cues[8].start_ms
    );
}

#[test]
fn pt27_guards_long_jumps_when_base_covers_speech() {
    // Part A: 8 aligned cues + cue 9 already covering 40% speech at base; stronger neighbor
    // speech sits 600 ms later. PT-27 must reject jumping >350 ms away from base.
    let mut srt = String::new();
    let mut spans = Vec::new();
    for i in 0..8_u64 {
        let s = 5_000 + i * 6_000;
        spans.push((s, s + 2_000));
        srt.push_str(&format!(
            "{}\n00:00:{:02},000 --> 00:00:{:02},000\nTalk {i}\n\n",
            i + 1,
            s / 1_000,
            (s + 2_000) / 1_000
        ));
    }
    spans.push((54_000, 54_450)); // 45% coverage inside 54_000..55_000
    spans.push((54_600, 55_600)); // neighbor speech 600 ms later
    srt.push_str("9\n00:00:54,000 --> 00:00:55,000\nCovered cue\n\n");
    let mut doc = SubtitleDocument::parse(&srt, None).expect("parse srt");
    let vad = build_vad(60_000, &spans);
    let config = SyncConfig {
        fps_search: false,
        max_offset_ms: 1_000,
        max_split_offset_ms: 1_000,
        snap_ms: 0,
        end_adjust_ms: 0,
        ..SyncConfig::default()
    };
    let _ = sync_subtitles_with_vad(&mut doc, &vad, &config).expect("sync");
    assert!(
        doc.cues[8].start_ms.abs_diff(54_000) <= 350,
        "covered cue must not jump >350 ms: {}",
        doc.cues[8].start_ms
    );

    // Part B: back-to-back joined cues stay within the +80 ms snap_join_limit contract
    // (validate_reported_timing and sync_onset_search enforce gap + 80).
    let srt_join = concat!(
        "1\n00:00:03,000 --> 00:00:05,000\nSpeaker A\n\n",
        "2\n00:00:05,000 --> 00:00:07,000\nSpeaker B\n\n",
    );
    let mut doc_join = SubtitleDocument::parse(srt_join, None).expect("parse join srt");
    let vad_join = build_vad(12_000, &[(3_050, 4_900), (5_260, 6_800)]);
    let config_join = SyncConfig {
        fps_search: false,
        max_offset_ms: 0,
        max_split_offset_ms: 0,
        snap_ms: 350,
        lead_in_ms: 50,
        end_adjust_ms: 0,
        ..SyncConfig::default()
    };
    let _ = sync_subtitles_with_vad(&mut doc_join, &vad_join, &config_join).expect("sync join");
    assert_eq!(
        doc_join.cues[1].start_ms, 5_000,
        "joined cue must stay guarded within gap + 80 ms, got {}",
        doc_join.cues[1].start_ms
    );
}
