---
name: revayat-subtitle-sync
description: Use when timing existing SRT or ASS subtitles against matching video or audio to correct an offset, FPS drift, or a mid-episode edit. Check each dialogue boundary against the audio waveform.
---

# Retiming subtitles

If the Revayat Subtitle skill is installed beside this one, follow its [audio sync workflow](../revayat-subtitle/sync/workflow.md). Otherwise install `revayat-subtitle` on `PATH` and run its `sync` command. Video input requires FFmpeg on `PATH`; `--wav` accepts local mono 16-bit PCM WAV without FFmpeg.

```text
revayat-subtitle sync --video "episode.mkv" --in "original.srt" --out "aligned.srt" --json-report "sync-report.json" --diagnostics "waveform.json"
```

Use a new output path with the same subtitle format. For 5.1/7.1 video, the engine selects the Front Center (`FC`) dialogue channel automatically and falls back to mono if needed. **Dialogue-by-dialogue (cue-by-cue) alignment is mandatory:** never treat a uniform global shift alone as synced dialogue. The engine aligns spoken dialogue cues individually, breaks near-peak global correlation plateaus using standalone cue-start speech onset contrast (`start >= prev_end + 200 ms`, `40 ms` plateau step) so hangover tails and chained lines do not pull episodes early, excludes ASS sign/title/typeset and positioned (`\pos`/`\move`/`\org`/`\p1..9`) layers from driving local DP/shift refinement so they stay frame-locked to the episode shift, keeps back-to-back dialogue together, and targets a 50 ms lead-in before speech for eligible starts (`--lead-in-ms 50`). Batch mode (`sync-batch`) matches both `S01E01` / `S01OVA01` and fansub single-digit season forms such as `S2 - 01` or `S2e01`. End refinement defaults to `--end-adjust-ms 600` and `--trail-out-ms 450` so open-gap cues linger comfortably after speech (bounded by the next cue, next speech island, and audio end) without stretching joined chains, with about 900 ms for reading when the gap allows. It does not translate or regenerate subtitles.

Read the report for `fps_ratio`, changes in `split_segments`, and speech overlap before and after. Play the opening, middle, ending, and both sides of each split; verify dialogue by ear and check that ASS styling and layered signs still render as intended. Keep the original and report uncertain timing for manual review.

## Read every cue's waveform

Use a fresh `--diagnostics waveform.json` alongside the receipt. File sync
analyzes 10 ms PCM windows even without this flag. For a batch, give each
episode a separate diagnostics file with `--diagnostics-dir`.

1. Match each zero-based `cue_decisions[].cue_index` to its source cue. Check that every cue has a waveform. If it is absent, report the missing evidence and check the binary version.
2. Read `waveform.bars` left to right. Four bars cover the preceding 500 ms, 24 cover the retimed cue and four cover the following 500 ms. Each row has its own amplitude scale. Use the times in the record for precise positions.
3. Check `advanced_ms` and `extended_ms` against the lead, reading time and adjacent cues. They describe only the waveform pass. A zero does not mean the main aligner left that boundary unchanged.
4. Listen to changes, peaks crossing a boundary, quiet lines, rapid exchanges and competing onsets with the neighboring lines. Music and effects can look like speech. If the speaker or boundary is unclear, keep it flagged and do not claim playback verification. Never change dialogue text or move a group of overlapping ASS events independently.

## Editor compatibility

Retiming preserves source text including existing invisible characters. Keep
the timing result and convert a separate copy with
`revayat-subtitle convert aligned.ass --out editor.ass --keep-watermarks`.
Review formatting and wrapping before delivery. Audio alignment runs on the CPU.
