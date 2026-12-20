# Offline sync benchmark

Keep the manifest and media outside Git. Use trusted local media you have permission to use. Each case lists one expected cue start in milliseconds per cue, in subtitle order. Use relative paths without parent components. Each path must resolve to a regular file inside the manifest directory. The manifest is limited to 4 MiB and each subtitle to 32 MiB.

```json
[{"video":"clip.mkv","subtitle":"clip.srt","expected_onsets_ms":[1200,3100]}]
```

With FFmpeg on `PATH`, run an already built `sync_bench` executable with the manifest path as its only argument. The Cargo example target is `sync_bench` in `subsync-rs`; use the approved GitHub build route to obtain the executable.

The example prints extraction time separately. The file pipeline time includes VAD, alignment and waveform refinement on the extracted PCM. The VAD-only control reports its own detection and alignment times. Both paths report mean absolute cue-onset error and the nearest-rank 95th percentile in milliseconds. Repeat the same cases on the same machine to compare changes. Use longer clips to measure the parallel FFT path.

Measure CPU SIMD and up to four CPU workers first. Consider GPU offload only if profiling identifies FFT as a bottleneck and representative runs show a net win after initialization and transfers, with unchanged onset quality and a tested CPU fallback.

## Reproducing worker settings

Four workers is an experimental comparison point. VAD runs serially below 2,048 frames. At or above that threshold it uses available parallelism up to eight workers. A two-thread host can therefore run a short clip on one thread and a long clip on two, while a host with eight available threads can use all eight for long audio. Video render jobs have an independent four-worker cap. Record the available processor count, input duration and the path being timed. Keep any VAD-only control separate from waveform-refined file sync.
