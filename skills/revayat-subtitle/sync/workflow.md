# Sync subtitles to audio

1. Confirm the subtitle and audio come from the same episode and language track. Choose a new output path with the same subtitle format. Keep the source file unchanged.
2. Run `revayat-subtitle sync` in process, add `--timeout 300` for a supervised whole-operation deadline, or use `revayat-subtitle subsync` directly. Video input automatically extracts the Front Center (`FC`) dialogue channel on 5.1/7.1 tracks, falling back to mono when that channel is unavailable or silent. PCM extraction preserves initial audio delay and timestamp gaps. For a different track, pass `--audio-stream a:1` or a language selector such as `a:m:language:jpn`. You can also [extract a mono 16-bit PCM WAV](../ffmpeg/references/sync-and-probing.md) and pass it with `--wav`.

   ```text
   revayat-subtitle sync --video "episode.mkv" --in "original.ass" --out "aligned.ass" --json-report "sync-report.json" --diagnostics "waveform.json" --timeout 300
   revayat-subtitle sync --wav "episode-dialogue.wav" --in "original.ass" --out "aligned-wav.ass" --json-report "wav-report.json" --diagnostics "wav-waveform.json"
   ```

   If music or effects dominate a 5.1/7.1 downmix, extract the Center (`FC`) dialogue channel with `pan=mono|c0=FC,aresample=async=1:first_pts=0` and pass the mono PCM WAV with `--wav`.

3. Read [the waveform guide](../references/audio-sync.md#per-cue-waveform) and compare every cue with its surrounding audio. Use speaker context to flag competing peaks and listen to any extra onset or end adjustment. **Per-dialogue cue-by-cue alignment is mandatory:** align every spoken dialogue cue individually with its own spoken audio segment (`revayat-subtitle sync` or `sync-batch`), refine its start and end within neighbor-safe bounds, and snap eligible starts 50 ms before nearby speech onsets by default (`--lead-in-ms 50`). End refinement defaults to `--end-adjust-ms 600` and targets about 250 ms after speech, with about 900 ms for reading when the gap allows. Keep back-to-back dialogue together without introducing gaps or dropping cues, and keep ASS sign/title/typeset layers frame-locked to the episode shift so overlapping stat cards or titles never hijack dialogue alignment or trigger false splits. **Never rely solely on a uniform global timeline shift.** Check `fps_ratio`, `split_segments`, and speech overlap before and after. A higher score does not prove correct timing.
4. Play the result at the beginning, middle, end, and on either side of every split. Check that dialogue starts with the correct speaker, SRT cues stay in order, and ASS signs, effects, and layers still render correctly. Report unreviewed regions and keep the original if alignment is ambiguous.

See the [audio sync reference](../references/audio-sync.md) for alignment flags, file preservation, and cases that need manual timing. For FFmpeg stream selection and timing diagnosis, use the [FFmpeg skill](../ffmpeg/SKILL.md) and its [sync and probing reference](../ffmpeg/references/sync-and-probing.md).
