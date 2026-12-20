# subsync-rs

`subsync-rs` aligns SRT and ASS cues to the matching audio. It estimates global
offset and frame-rate changes, then adjusts individual dialogue cues within
neighbor-safe bounds. It preserves subtitle text and ASS styling.

## Library

- `sync_subtitles_with_vad` aligns parsed cues to precomputed voice activity.
- `sync_file_to_video_with_timeout` extracts audio from video and aligns a
  subtitle, with a shared deadline for FFmpeg and FFprobe.

Video input requires FFmpeg and FFprobe. Mono 16-bit PCM WAV input works without
either executable. A separate audio track, a different cut of the episode, or
poor speech detection can make the result unreliable. Check playback before
replacing or delivering subtitles.

## Command line

Use the signed `revayat-subtitle` binary for your platform. Keep the original subtitle and
choose an unused output path with the same extension:

```text
revayat-subtitle sync --video "episode.mkv" --in "original.ass" --out "aligned.ass"
revayat-subtitle sync --wav "dialogue.wav" --in "original.srt" --out "aligned.srt"
```

See the [audio sync reference](../../skills/revayat-subtitle/references/audio-sync.md)
for track selection, diagnostics, and guidance on checking difficult scenes.
The [verification guide](../../docs/verification.md) lists the supported CI targets.
