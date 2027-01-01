# Verification scope

## Waveform acceptance for 3.6.0

Use identical sources and flags with both versions (on `v3.9.7+`, pass `--trail-out-ms 250` on the candidate when comparing byte-for-byte with the pinned `v3.6.0` reference; the shipping default is `450 ms`). Compare absolute errors for each boundary against independent references, including a 50 ms lead and 250 ms baseline tail. Always retain the original files. For a controlled check, put 36 distinct excerpts from the dialogue channel into separate five-second windows at known offsets. Introduce independent start and end errors up to 180 ms. Keep this set separate from the development clips.

On the held-out cuts, mean absolute start error fell from 30.3 to 27.8 ms and end error from 97.2 to 48.6 ms. Three starts and thirteen ends improved. These are **edit boundaries**, not human speech labels. In a separate full-length 5.1 check, all 1,141 cues retained their text. Seven starts moved earlier and three ends moved later. The speech overlap score changed from 0.65368 to 0.65352. Overlap alone cannot certify speech timing.

Inspect the per-cue waveforms alongside playback, particularly during music, effects and overlapping speakers. Use a distinct output and diagnostics destination for each test. Verify identical timestamps with and without diagnostics, direct and supervised execution, and rejection of unexpected worker fields.

## Automated checks for v3.9.1

The hosted jobs run these checks from the repository root with Rust `1.101.0`, `rustfmt`, and `clippy`:

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
cargo build --workspace --release --locked
```

Install `ffmpeg` and `ffprobe` for media integration checks. Rendering needs an FFmpeg build with libass and the `subtitles` filter. Set `REVAYAT_REQUIRE_FFMPEG=1` to match CI's media test environment. After building, stage the local executable in `bin/` as shown in the [source build instructions](../README.md#build-from-source). Run `--help` and `--version` on `revayat-subtitle`; run `revayat-subtitle doctor` to check the media setup.

The [CI workflow](../.github/workflows/ci.yml) runs on explicit dispatch and during release validation. Dispatch it against the exact pushed revision. Gitleaks runs on every push, including tags. Linux x64 uses cargo-llvm-cov and requires workspace function coverage above 85%. LLVM reports incomplete worker profiles and merges valid ones. An empty profile set, a failed test, or coverage at or below the threshold fails CI. Every supported 64-bit target builds and executes the workspace tests on its native host:

| Target | Release executable | Clippy and workspace tests with FFmpeg/libass |
| --- | --- | --- |
| Linux x64 | Build | Run |
| Linux arm64 | Build | Run |
| Windows x64 | Build | Run |
| Windows arm64 | Build | Run |

The Windows arm64 lane uses native ARM64 Rust binaries and the checksum-verified x64 FFmpeg through [Windows 11 application emulation](https://learn.microsoft.com/en-us/windows/arm/apps-on-arm-x86-emulation). It does not claim a native ARM64 FFmpeg build. Linux uses its host architecture's FFmpeg package. Media tests are required in all four lanes; an unavailable renderer is a failure.

Linux x64 also runs formatting. Separate jobs check workflows, tracked files, plugin and marketplace versions, and RustSec advisories and dependency licenses. Windows release signing checks that each signed binary's file and product versions match the release tag. Use the [Actions results](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions) for the exact commit under review. Check `CI required` and the individual jobs; a listed job or a build on another architecture does not establish a passing result. The [release workflow](../.github/workflows/release.yml) depends on validation and packages one binary for each supported target. See [release signature verification](signing/README.md) before using a downloaded binary.

The workspace suites check CLI contracts, subtitle parsing and preservation, Persian text mechanics, editorial state, installation recovery, process supervision, bounded rendering, sync, and no-clobber publication. PNG checks can show that a sample contains visible caption pixels and that a changed image invalidates its approval. They cannot judge what a cue means, whether a line reads naturally in Persian, or whether it sits in the right place over a particular shot.

## Verify a subtitle delivery

1. Import the source files, record their identities, and finish all six stages in the [translation workflow](../skills/revayat-subtitle/references/multi-agent-workflow.md). Check cue decisions, names, glossary, and episode mapping against the current sources.
2. Render the current build and inspect its images. Record observations against the build you inspected. If a correction changes that build, rerender and review the replacement. For a sync job, play the same dialogue track used for alignment and check cues near the beginning, middle, end, and each reported split. See the [FFmpeg sync guidance](../skills/revayat-subtitle/ffmpeg/SKILL.md).
3. Run `revayat-subtitle status --work WORK` and `revayat-subtitle qa --build BUILD`. Resolve pending or stale evidence before running `revayat-subtitle package --build BUILD --out out/Sub.zip` with a new output path. Read the archive back and confirm it contains one reviewed subtitle per episode under `Sub/`.

For a failed `revayat-subtitle` command, inspect its UTF-8 operational log as described in [Logging](../README.md#logging). `revayat-subtitle subsync` reports errors on stderr and can save its JSON result with `--json-report`; it does not create that operational logfile. Report the failing step and exit status. Check local paths before sharing a log; do not upload private input media, source subtitles, worksheets, or review images.

## Audit evidence

The [2026-11-28 post-integration recheck](audit-revayat-subtitle-post44-2026-11-28.md) verifies PR #44's integration, fresh current-main native CI, 202 additional public-command executions, and the published release's assets and signatures. It corrects a documentation claim that release signatures also signed Git tags; no new runtime defect was confirmed in that finite pass.

The [2026-11-28 3.0.5 source recheck](audit-revayat-subtitle-305-2026-11-28.md) records two reproduced audio integration failures: a covered-window lock preventing same-phrase late recovery, and backward-snap guards discarding independently recovered speech onsets. Real PCM regressions exercise both formats, timing replay, exact motion and neighbor bounds, and false-onset controls. The repair PR supplies the final head and actual four-host check receipts; baseline results do not certify a later revision.

The [2026-11-28 edition migration recheck](audit-revayat-subtitle-2026-11-28.md) records an actual source-build upgrade that changed ASS output without changing recipe `19/16`. Generation `20` and normalization `17` give the corrected output a separate edition identity. The permanent migration target checks historical output bytes, unchanged reviewed inputs, preservation, idempotent rebuilds and refusal of missing or stale render evidence. Whenever generation or normalization changes emitted bytes for the same reviewed input, advance the applicable recipe versions in that change and verify migration from the preceding implementation; a green fresh-workspace test does not cover an existing edition.

The [2026-11-27 Rust 3.0.4 recheck](audit-rust-304-2026-11-27.md) records recovered-onset search bounds, clipped-background onset rejection, and format-aware FSI depth checks. Its new integration targets run in the existing four native CI lanes. Generation `19` and normalization `16` preserve earlier editions and require fresh render approval. The linked repair PR carries the final tested tree, head commit and hosted checks; earlier green checks do not validate a later commit.

The [2026-11-27 Rust 3.0.3 recheck](audit-rust-303-2026-11-27.md) records endpoint replay, bounded continuing-speech extension, sibling embedding preservation, and whole-cue bidi repair. Its permanent regressions run in the existing workspace CI; the linked repair PR supplies the exact final revision and hosted results. Generation `18` and normalization `15` require new render evidence without changing earlier editions.

The [2026-11-25 Rust audit](audit-rust-2026-11-25.md) records fresh v3 baseline tests, reproduced defects, implemented repairs, API/recipe migration, and the required review matrix. Its linked PR supplies the exact final revision and hosted CI receipt. Use that revision's results when evaluating the repairs.

### Earlier evidence

The [2026-11-24 reliability audit](audit-2026-11-24.md) records the earlier release's 14 defect groups, reproductions, and checks. It covers ASS preservation, line endings, sync staging, installer cleanup and recovery, and package destination collisions. Those results belong to the revisions named in the audit and do not establish v3.0.4 results.

On 2026-09-14, four real ASS candidates round-tripped 5,188 events without a structural difference. Reviewers read a 40-event excerpt and inspected render samples for its ten retained events over the original 10-bit video. They read back the delivery archive and confirmed the source subtitle hashes did not change. This was an excerpt check, not a review of all events or a full playback timing audit. Only authored fixtures are included in Git.

## Limits

- Each release needs results on its own commit. Host support does not mean the skill was run inside every agent UI.
- Mechanical render and timing checks do not establish translation quality or replace playback review. The earlier selected ASS files did not contain embedded fonts, so their renders do not establish compatibility with those payloads.
- Recovery and exclusive publication tests do not certify arbitrary power loss or network filesystem behavior. The sync subtitle and optional JSON report have separate final paths; a late report collision can leave the already complete subtitle in place.

## Reading the current checks

The Linux x64 job gates the exact function counts at strictly above 85%. Each status links to the producing run attempt. Rounded labels use extra precision just above the boundary. A rerun that lacks a new measurement must not borrow an earlier attempt’s percentage. Zero-count locations are distinct first-file and first-region line pairs from raw records. They can include instantiations with different hit counts. Use the aggregate functions total for coverage.

The [3.7.0 comparison](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/50666550690/job/156340934275) checked a 600-second synthetic mono WAV on Linux x64. The SHA-256-pinned 3.6.0 reference and candidate each ran one warm-up and five measured runs with `--max-offset-sec 1 --max-split-offset-ms 500 --no-fps-search`. Identical SRT output was required. Median wall times were 64 and 51 ms respectively. That test does not measure listening accuracy, GPU performance or full-film speed.

A reference download error, digest mismatch, command error and changed timing require different fixes. Check release availability first. Verify the signed reference inventory before accepting a new hash. For an intentional timing change, inspect the authored cue diff and add a timing regression before changing the reference in a separate reviewed change. Never refresh the hash simply to pass CI.

The doctor checks named FFmpeg filters. `libass` requires both subtitle filters. `ready` also requires color. `bundled_font_available` reports discovery and `bundled_font_ok` reports the glyph preflight when performed. Check FFprobe separately for track selection. Inspect rendered glyphs regardless of readiness.

Delivery accepts a version-one receipt with a matching output digest. It reports episode IDs separately and only sets `sync_verified` for a complete matching set. Missing evidence is allowed. Mismatched evidence fails. This check does not authenticate the source, evaluate the measurements or replace listening.
