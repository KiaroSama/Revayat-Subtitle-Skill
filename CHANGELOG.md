# Changelog

## [3.9.7] - 2027-01-01

- **Comfortable open-gap post-speech linger (`subsync-rs`, `revayat-cli`, `PT-29`):** add configurable `SyncConfig::trail_out_ms` / `--trail-out-ms` (default `450`, max `1500`), forwarded across the supervised sibling bridge. Open-gap cues (`gap >= 80 ms`) linger up to `trail_out_ms` past speech end bounded by the next cue, next speech island, and audio end without stretching joined chains. Update Branch 3 silence-trim thresholds to `trail_out_ms + 350` / `trail_out_ms + 500` and waveform refinement to use `config.trail_out_ms`. CI baseline comparison passes `--trail-out-ms 250` on `current` only to preserve byte-for-byte parity with `v3.6.0`.
- **Standalone onset-contrast plateau selection (`subsync-rs`, `PT-30`):** compute global `onset_contrast` over standalone cues (`start >= prev_end + 200 ms`, falling back to all cues when fewer than 8 exist), lower minimum plateau separation from `60 ms` to `40 ms`, and accept `(best_corr >= peak - 0.010 && best_onset > baseline + 0.04) || best_onset > baseline + 0.08` so back-to-back chained lines no longer dilute `+50 ms` early-start corrections.
- **Global Persian spoken orthography & honorifics (`revayat-core`, `revayat-cli`, `PT-31`..`PT-35`):** add `persian_lint::spoken` wired into both `convert` and subtitle `lint --fix` (`NormalizeOptions::subtitle_spoken`), plus voiced-`ه` stem exclusion in `zwnj_heh_enclitic` (`persian_lint.rs` and `text_pipeline::prose`):
  - `PT-31`: normalize consonant/voiced-`ه` + ZWNJ + `ای` (`پشتیبان‌ای` -> `پشتیبانی`, `جیش‌ای` -> `جیشی`, `راه‌‌ای` -> `راهی`) while preserving silent-`ه` (`خانه‌ای`, `دیگه‌ای`) and vowel-final stems (`بازی‌ای`, `عوضی‌ای`).
  - `PT-32`: attach non-silent-`ه`/voiced-`ه` ZWNJ and space clitics (`ممنون‌اَم` -> `ممنونم`, `بودم اش`/`بودم‌اش` -> `بودمش`, `همراه اش`/`همراه‌اش` -> `همراهش`, `تَه‌اش` -> `تَهش`, `دوغ‌شون` -> `دوغشون`) while preserving silent-`ه` ZWNJ (`خانه‌ام`, `همه‌شون`, `خانواده‌ام`) and `ی` + `‌ام`/`‌ات`/`‌اش`/`‌ان` (`سی‌ام`, `کی‌ام`, `قبلی‌ام`).
  - `PT-33`: convert trailing damma `ُ` to ` و ` for fixed binomes (`چرتُ پرت`, `حلُ فصل`, `زرتُ`, `قرضُ`) and conjugated verbs (`نرسیدمُ`, `کردمُ`, `دادمُ`, `شدنُ`, `می‌رمُ`), to ` رو` after silent-`ه`/`ا`/`ی`, and attach `و` otherwise (`دوغ‌شونُ` -> `دوغشونو`, `منُ` -> `منو`, `خودتُ` -> `خودتو`, `فکرشُ` -> `فکرشو`).
  - `PT-34`: hyphenate Japanese honorifics (`ساتو سان` -> `ساتو-سان`, `آنجی ساما` -> `آنجی-ساما`, `لیون سان` -> `لیون-سان`, `کایل کون` -> `کایل-کون`, `اونی‌چان` -> `اونی-چان`, `آره چان` -> `آره-چان`, `ماریه دونو` -> `ماریه-دونو`, `قدیس‌ساما` -> `قدیس-ساما`, `اونه‌ساما` -> `اونه-ساما`).
  - `PT-35`: shorten spoken `انقدر`/`اِنقدر`/`این‌قدر`/`اینقدر` -> `انقد` and `اونقدر`/`اون‌قدر` -> `اونقد`.
- **Docs & skills:** document `--trail-out-ms 450`, standalone onset contrast, and `PT-31`..`PT-35` spoken-orthography rules across `SKILL.md`, `revayat-subtitle-sync/SKILL.md`, `sync/workflow.md`, `references/{audio-sync,persian-typography,translation-policy}.md`, and `docs/verification.md`.

## [3.9.6] - 2026-12-30

- **Non-dialogue & positioned ASS sign protection (`revayat-core`, `PT-25`):** add `is_ass_typeset_or_sign_for_convert` and `has_ass_no_wrap_override` in `document.rs` so `conversion.rs` leaves non-dialogue/positioned/animated/drawing ASS signs verbatim (no re-wrapping, punctuation shifting, or bidi stripping) and skips wrapping whenever effective `\q2` is active, while keeping dialogue `{\q2}` bidi cleanup intact.
- **LTR-vs-RTL ellipsis & continuation repair (`revayat-core`, `PT-26`):** detect RTL-authored lines/cues (`\u{202b}`, `\u{2067}`, `\u{200f}`, `{\fe-1}`) before stripping bidi controls in `text_pipeline::lines::editor_safe`. On LTR-authored cues, move leading `...`, convert `.جمله...` to `...جمله.`, and convert `جمله؟...`/`جمله!...` to `...جمله؟`/`...جمله!` before wrapping while leaving symmetric `...متن...` and RTL-authored cues untouched (idempotent on re-conversion).
- **Audio sync outlier guard (`subsync-rs`, `PT-27`):** reject single-cue jumps `> 350 ms` that do not recover the cue's own speech-island onset (`!recovers_own_onset`) when the base alignment already starts inside active speech (`open_voiced >= 0.35 && base_bin >= 0.35`) or lacks stronger onset/coverage proof (`cand_onset >= 0.35 && cand_bin >= base_bin + 0.22`). Keep `snap_join_limit` at `previous_end + gap + 80 ms` to preserve `validate_reported_timing` and `sync_onset_search` guarantees; document acoustic verification for backwards-stretched zero-gap fansub cues.
- **Skills & QA standards:** document mandatory dialogue-by-dialogue story-continuity auditing of ellipses and punctuation, season-wide character glossary enforcement, and real `-copyts` rendered frame QA covering all sign/title styles (`Ep Title`, `Title*`, `BattleChat*`, `NameChat*`, `TR`).
- **Reversed interrupted-speech cutoff dashes (`revayat-core`, `PT-28`):** move leading cutoff dashes (`__`, `--`, `_`, `—`, `–`) glued directly before a Persian letter to the end of the line/cue in both `text_pipeline::lines::repair_leading_punctuation` (LTR-authored cues) and `persian_lint::rtl_punct::repair_cue_reversed_punct` (Rule F), leaving spaced speaker dashes (`- سلام`, `— سلام`) and mid-line dashes (`دزد__ چیز`, `بهتره—نه`) untouched.

## [3.9.5] - 2026-12-28

- **Whole-cue reversed-RTL punctuation repair (`revayat-core`, `revayat-cli`, `PT-24`):**
  - Add `persian_lint::rtl_punct` to repair LTR-editor remnants on Persian dialogue at the whole-cue level across `\N` breaks while keeping ASS signs/typeset cues, ellipses (`...`), times (`12:30`, `۱۲:۳۰`), ratios (`16:9`), and URLs untouched: balanced guillemet leading `!`/`؟` (`«!متن»` -> `«متن!»`), cue-start leading `:`, segment-start leading `!` (moving to `؟!` on questions), mid-line `؟ !کلمه` spanning `\N`, stray single `.کلمه`, and missing spaces after `:` following a Persian letter (`زن:۱۲` -> `زن: ۱۲`).
  - Add `NormalizeOptions::repair_reversed_punct` so `lint_media.rs` runs reversed-punctuation repair once across the entire cue instead of prematurely per segment.
  - Extend `text_pipeline::lines::repair_leading_punctuation` to match for `convert`/`build` (`:`, `!`+`؟`, `؟`+`!`, duplicate stray `.`, balanced guillemets).
- **Guillemet balance audit (`revayat-core`, `revayat-cli`):** emit `unbalanced_guillemets` suggestions for malformed or unmatched `«`/`»` on Persian dialogue cues with consecutive-cue lookahead so valid two-cue quotations do not false-positive.
- **Spoken glued Persian verb preservation (`revayat-core`, `revayat-cli`):** add `SuggestionOptions { style, subtitle_spoken }` so `.ass`/`.srt` subtitle mode suppresses `maybe_glued_mi` for spoken glued verbs (`میشه`, `میده`, `میگه`, `میدم`, `میگی`, `میخواد`, `میتونه`, `میکنه`, `میره`, `میوفته`, `میندازه`, `نمیومد`, etc.) and documents never inserting ZWNJ into them, while formal plain-text mode still flags formal glued verbs (`میرود`, `میشود`, `میدهد`, `میگوید`, `میکند`).

## [3.9.4] - 2026-12-28

- **Subtitle-safe Persian `lint` (`revayat-core`, `revayat-cli`):**
  - Protect ASS typeset/sign cues (non-dialogue styles or `\pos`/`\move`/`\org`/`\clip`/`\iclip`/`\fad`/`\fade`/`\t`/`\q`/`\p1..9` tags) with `preserve_layout`, `keep_kashida`, and `keep_ellipsis` so deliberate multi-space placeholders and visual-order signs are never corrupted while safe orthography still runs; skip suggestions on typeset/sign cues.
  - Keep expressive anime kashida and ASCII `...` by default on `.ass` and `.srt` files (adding `--strip-kashida` / `--unicode-ellipsis` opt-ins, and `--keep-kashida` / `--keep-ellipsis` for plain text); protect tag-adjacent `ـ` ligature joiners even when `--strip-kashida` is passed.
  - Fix `space_before_punct` so it preserves spaces before `...`, `.word`, and `!word`, and fix `space_after_punct` so it never inserts stray spaces before closing quotes (`؟"`) or after leading `!` (`!پس`, `«!کسی`).
  - Trim stray leading spaces after `\N`/`\n` (`leading_space_after_break`) and convert balanced cross-`\N` quotes on Persian dialogue cues to `«...»`.
  - Expand `MI_WORDS` with spoken Persian nouns (`میدون`, `میون`, `میونه`) and `می+آ` contractions (`میاد`, `نمیاد`, `میارم`, `میاره`, `میارن`) to suppress false-positive `maybe_glued_mi` hints.

## [3.9.3] - 2026-12-28

- **Pixel-calibrated ASS style engine (`revayat-core`, `revayat-cli`, `style_calibration.rs`):** calibrate `Fontsize`, `Outline`, `Shadow`, and `MarginV` dynamically from each script's `PlayResY` and `ScaledBorderAndShadow` against rendered `1920x1080` frames of the `852x480` reference (`50`/`1`/`1`/`5` at `480p`, `75`/`1.5`/`1.5`/`8` at `720p`, `112`/`2.25`/`2.25`/`10` at `1080p`; unscaled `2.25` outline/shadow when `ScaledBorderAndShadow: no`). Clamp default `MarginV` strictly to `5..=10`.
- **Default Bold OFF (`revayat-core`, `revayat-cli`):** stop auto-inheriting `Bold=-1` from source ASS `Default` styles during conversion. Bold now defaults to `0` across all dialogue styles and requires explicit `--bold` opt-in.
- **Flashback blue outline & multi-style normalization:** standardize Flashback dialogue styles (`Flashback`, `Flashback_Italics`, and `* RTL` variants) on sky-blue `OutlineColour=&H00FF7758` (`#5877FF`) with `BackColour=&H00000000` (overridable via `--flashback-outline-colour`). Normalize all cue-referenced Persian dialogue styles consistently while preserving `Italic=-1`, `Alignment=8` on `*_top`, custom encodings, and non-dialogue sign/title styles.
- **Double-`RTL` guard, Subtitle Edit healing & unused-style pruning:** avoid appending ` RTL` twice when re-converting already-RTL ASS files, heal Subtitle Edit's `Encoding=1 -> -1` only on referenced `* RTL` dialogue styles, and add `--prune-unused-styles` (respecting inline `\r<style>` overrides).

## [3.9.2] - 2026-12-28

- **Default embedded font stripping (`revayat-core`, `revayat-cli`, `PT-17`):** strip both `[Fonts]` and `[Graphics]` sections by default during `convert` to prevent bloated subtitle files, adding opt-in `--keep-embedded-fonts` and reporting `embedded_fonts_removed` in JSON output. Updated `skills/revayat-subtitle/SKILL.md` to match.
- **Persian fansub watermark detection (`revayat-core`, `PT-18`):** detect and strip Persian fansub credits including `ترجمان`, `مترجمان`, `مترجم`, `تیم ترجمه`, `کاری از تیم ترجمه`, `دنیای انیمه`, `با افتخار تقدیم می‌کند`, and digit-bearing handle teams (`30n & Aminpar30`, `Aminpar30 & eziore`), while preserving Translator Notes (`TR`) and real story dialogue.
- **Resolution-scaled default font size (`revayat-core`, `revayat-cli`, `PT-20`):** lower `DEFAULT_STYLE` from `110` to `78` at `PlayResY=1080` and scale automatically to each script's `PlayResY` (`52` at `720p`, `35` at `480p`, `26` at `360p`) when `--font-size` is omitted. Updated visual QA rules to require multi-frame `-copyts` renders covering single-line and wide 2-line dialogue for every distinct `PlayResY`.
- **Expanded dialogue styles & style repair (`revayat-core`, `revayat-cli`, `PT-15`, `PT-16`):** extend `is_persian_dialogue_style` to `Main*`, `Flashback - *`, `main`, and `top`; add `--repair-styles` to clone fallback `Style:` rows (alignment `8` for `*top*`) when fansub scripts reference undefined styles.
- **Heavy-BGM & quiet-whisper sync hardening (`subsync-rs`, `PT-14`, `PT-21`):** scale step-0 departure bias in `local_shifts` with dialogue group count (capped at `penalty`) so weak BGM bleed cannot drag an entire episode off `global.shift`; require `cand_onset >= 0.25` unconditionally when jumping `>200 ms` in `align_cue.rs` and cap quiet-cue refinement radius at `900 ms`.
- **Context-aware register rules (`PT-19`):** explicitly instruct reviewers and agents to preserve intentional literary, prophetic, book-reading, narration, broadcast, royal, mentor, and deadpan-AI register instead of blindly colloquializing every formal line.

## [3.9.1] - 2026-12-27

- **Onset-aware global plateau tie-breaking (`subsync-rs`, `PT-08`):** break near-peak FFT box-overlap plateaus (`score(c) >= peak - 0.025`, within ±600 ms) using cue-start speech onset contrast (`post[0..200ms] - pre[-150..0ms]`), switching only when onset contrast improves by more than `0.04`. Keeps sharp synthetic peaks byte-identical to `v3.6.0`.
- **Inline-tag space preservation (`revayat-cli`, `PT-09`):** keep word spaces immediately before inline ASS `{...}` and SRT `<...>` tags continuing the same logical line during `lint`, while still trimming real trailing whitespace at line ends and before `\N`/`\n`.
- **Flexible batch episode pairing (`revayat-cli`, `PT-10`):** match single- or two-digit season tokens and fansub dash patterns (`S2 - 01`, `S2e01`, `S2E12 [END]`, `S01OVA02`) normalized to `S{:02}E{number}` / `S{:02}OVA{number}`, while still rejecting ambiguous multi-episode names.
- **ASS sign priority & multi-style RTL guard (`subsync-rs`, `revayat-core`, `PT-11`, `PT-12`, `PT-13`):** evaluate `\pos`/`\move`/`\org`/`\p1..9` override tags before dialogue style allowlists; classify `eyecatch`/`next ep`/`next title`/`main top`/`tr`/`ed-and` as signs and `flashback_italics`/`defaultitaly` as dialogue; repair leading `!!` and `؟؟`; apply `Encoding=-1` RTL styles and per-dialogue `{\fe-1}` across plain Persian dialogue styles during conversion.
- **Native self-contained writing skills (`SKILLS-01`):** bundle MIT-licensed `skills/persian`, `skills/persian-writing`, `skills/ux-writing`, and `skills/avoid-ai-writing` natively at repo root (zero bundled scripts), upgrade `humanizer` to `5.0.2`, remove duplicate `skills/revayat-subtitle/voice/persian/`, update `lookup`/`install` discovery, and sync all multi-harness manifests to `3.9.1`.
- **Toolchain & dependencies:** bump pinned Rust to `1.101.0` with `trim-paths = "object"` in `[profile.release]`, update `flate2` to `1.2.0` and `uuid` to `1.30.0`, keep `process-wrap` pinned at `=11.0.0` (avoiding mandatory `tokio` + `windows 0.101` jump), and refresh lockfile patch updates.

## [3.9.0] - 2026-12-23

- **Sign/title-aware dialogue-by-dialogue sync (`subsync-rs`):** exclude ASS sign, title, and positioned override cues from driving global correlation, local DP shift scoring, group refinement, onset snapping, end adjustment, and waveform refinement when spoken dialogue exists, keeping overlapping stat cards and OP/title layers frame-locked to the episode shift without triggering false mid-episode splits.
- **Anti-hangover start tie-breaker:** score `local_shifts` with continuous speech weights and cap the non-global start tie-breaker so weak pre-speech hangover cannot override the global offset for free while genuine 50/50 mid-episode cuts still split cleanly.
- **Subtitle Edit 4.0.16 RTL guard (`revayat-core`):** emit per-dialogue `{\fe-1}` alongside `Encoding=-1` on converted Persian/RTL ASS dialogue cues (merging into leading override blocks without touching `{comment}` blocks or emitting hidden bidi controls) so style/MarginV edits in Subtitle Edit 4.0.16 preserve libass whole-text RTL ordering and punctuation.
- **Release filename matching in `sync-batch`:** match unambiguous `SxxEyy` / `SxxOVAyy` episode tokens across full release filenames with titles and CRC tags while rejecting ambiguous multi-episode names.
- **Media-aware `lint` (`revayat-cli`):** preserve ASS/SSA headers, style rows, double-spaced font names, CSV columns 1–9, `{...}` override blocks, `\N`/`\n`/`\h`, and SRT indices/timestamps/tags during lint checks.
- **Docs & skills:** explicitly enforce bundled default `B Koodak` (`assets/fonts/BKOODB.TTF`), zero hidden bidi controls, `{\fe-1}` + `Encoding=-1` editor safety, and mandatory dialogue-by-dialogue audio sync.
- **Dependencies:** bump `zip` to `9.10.1`, `fancy-regex` to `0.22.0`, and `walkdir` to `3.1.1` (Cargo advisories/licenses/bans/sources verified).

## [3.8.1] - 2026-12-21

- Reject missing option values in `revayat-subtitle subsync`. Previously, a following help or version flag could report success, and a following option written as `--option=value` could be consumed as the missing value.
- Refresh compatible Cargo dependencies, including `pin-project-lite` 0.2.19, which replaces the yanked 0.2.18 patch.
- Update GitHub's CodeQL Action to 4.39.7.

## [3.8.0] - 2026-12-20

- Put logs in the project root for the executable in `bin/`. Respect `REVAYAT_LOG_DIR`.
- Protect edits, installation recovery and sync output paths. Check per-cue diagnostics against the actual timings.
- Keep non-Persian wording during subtitle upgrades. Rebuild and review editions under generation 22 and normalization 19.
- Report coverage for each run attempt and preserve already published release files.

## [3.7.0] - 2026-12-20

- Ship one signed executable per target. Replace `subsync ...` with
  `revayat-subtitle subsync ...` in existing scripts. Use `revayat-subtitle sync`
  for new work. The old sibling flag starts an isolated copy of the same CLI.
- Install both OpenCode skills with the Rust installer. See the
  [upgrade instructions](.opencode/INSTALL.md) for previous plugin users.
- Skip spectral analysis for digital silence and reuse contiguous audio windows.
- Publish CI, measured function coverage and Gitleaks badges on GitHub Pages.

## [3.6.0] - 2026-12-20

- Use PCM waveform edges and speech evidence together for conservative per-dialogue onset recovery and end extension in video and WAV sync.
- Show a local waveform and timing adjustments for every cue in diagnostics. Validate these fields when importing worker results.
- Include the per-cue review workflow in both skills and the corrected Codex marketplace policy.

## [3.5.0] - 2026-12-20

- Export Persian dialogue in logical order without invisible direction controls. New edition recipes require fresh render evidence.
- Select software or accelerated video decoding. Timing-only sync preserves the original dialogue.
- Embed the approved logo in both binaries and expand plugin discovery across hosts.
- Check workspace function coverage and verify branding before signing release 3.5.

## [3.2.0] - 2026-11-29

- Replace `ttf-parser` with `skrifa 0.50.0` (`read-fonts 0.47.0`) for OpenType metric and Persian glyph checks, removing the `RUSTSEC-2026-0192` ignore entry from `deny.toml`. `font_metrics` now reads raw `head` and `hhea` integers directly, which matches the bundled `B Koodak` fixture and can differ from `ttf-parser`'s `OS/2` typo fallbacks on some third-party fonts.
- Make natural spoken conversational Persian the default register for subtitle dialogue across the translation skill, adding [persian-review.md](skills/revayat-subtitle/references/persian-review.md) with separate source-fidelity, read-aloud, and pacing checks.
- Strengthen multi-agent review and continuity guidance: add coordinator-owned `<work>/story.md` read-only snapshots, cross-review worker swaps, and Stage 5 sub-stages (`5a` recheck, `5b` repair, `5c` independent approval) tracked in a hash-bound `<work>/review-ledger.tsv`.
- Fix multi-track `--audio-stream a:m:language:<lang>` extraction in `subsync-rs` by probing all matching streams and mapping the first matching container stream index cleanly to raw PCM.
- Pass caller checkpoints into parallel VAD workers so public `extract_speech_activity` stays infallible even after cancellation is requested and custom checkpoints run across worker threads.
- Unify `subsync` `--json-report` and `--diagnostics` preflight checks with `symlink_metadata`, canonical parent validation, and Windows case-insensitive collision checks before publishing `--out`.
- Harden artifact, font, and CLI path checks: stop `read_json` from following symlinks or masking link-rejection errors; fix HTML numeric character reference scanning on decimal refs followed by hex letters; guard positional `lookup` against Windows reserved device names, UNC path errors, and CWD directories; stop release binaries from embedding `CARGO_MANIFEST_DIR` or walking arbitrary ancestor directories; refuse read-only `--in-place` lint edits before creating temp files; enable `O_NOFOLLOW | O_NONBLOCK` across all Unix targets in the installer; pass `FILE_FLAG_OPEN_REPARSE_POINT` on Windows file-identity checks; handle mixed-case nested `sync-batch` diagnostics directories on Windows; and use saturating byte-budget addition during frame rendering.

## [3.1.0] - 2026-11-29

- Add `--audio-stream` for dual-audio video, opt-in sync diagnostics without subtitle text, and `sync-batch` for matching season files. QA and packaging can verify optional per-episode sync receipts. (Plans 044, 045, 047, 048)
- Reject untrusted links and Windows reparse points in artifact and installation paths. Use atomic no-replace publication on macOS source builds, close Windows handles before renames, and flush staged workspace changes. Installer recovery reports cleanup failures and retires completed registry entries together. (018, 027, 038)
- Parse SRT font tags in linear time, handle tab-separated tags and comment boundaries, and share bidi balance checks. Validate URLs more strictly, recognize whitespace in ASS animation tags, and check Persian glyph coverage before rendering. (019, 021, 025, 039, 046)
- Validate audio probes and WAV chunks, reject non-finite scores, and stream decoded PCM. Tighten standalone CLI argument handling and let library callers reset cancellation. Add property tests, Windows coverage, and a benchmark for deterministic parallel voice detection. (020, 023, 031, 034, 035, 049)
- Fix CLI voice lookup and linting, accept negative values where supported, and emit errors once. Bound lookup inputs, redact credentials consistently, and use typed Rust errors at former Python boundaries. Cache repeated regexes and drop duplicate Persian text rules. (022, 024, 029, 040)
- Reuse file hashes in rendering, render sample frames with bounded concurrency, and avoid an extra copy when publishing a ZIP. Split large source and test files. (028, 032, 033)
- Add RustSec and license checks, bind manifest versions to the workspace version, and cache release builds. Consolidate dependency declarations, drop direct uses of `nix` and `winapi-util`, pin Rust `1.100.1`, update `zip` to `9.9.0`, and use FFmpeg `9.1` in Windows CI. (026, 030, 036, 037)
- Update Git attributes and secret ignores, align plugin manifests, remove the duplicate sync skill name, and update the crate and workflow docs. Embed Windows PE version metadata and verify it after signing. Request a timestamp from Sectigo over HTTPS first, with DigiCert's HTTP endpoint as a fallback. (041, 042, 043, 050)
- Recover late cues and joined dialogue toward the onset of their own speech segment even when most of the authored window already contains speech. Keep the guards against unrelated onset jumps and continuous-wall drift.
- Preserve separately recovered fricative and quiet/deep voiced onset evidence during backward snapping. Keep primary-onset hiss rejection, exact motion and neighbor limits, minimum reading time, format precision and worker replay checks.
- Add real-waveform regressions for both repairs and correct the English README's description of the four native CI test targets. See the [3.0.5 source recheck](docs/audit-revayat-subtitle-305-2026-11-28.md).
- Remove the stale `crates/subsync-rs/Cargo.lock` and clarify group-refinement and start-snapping limits in the [audio-sync reference](skills/revayat-subtitle/references/audio-sync.md).

## [3.0.5] - 2026-11-28

- Consider recovered speech onsets and ASS centisecond rounding throughout the complete permitted snap window. Keep exact endpoint, neighbor, overlap and replay guards.
- Reject onset candidates created by clipping a sustained background at the lookback or previous-segment boundary; retain real attacks at those boundaries.
- Resolve FSI from rendered ASS whitespace while preserving raw escapes, markup and directional controls. Respect header and inline wrapping modes during conversion and reviewed builds.
- Classify text direction from the visible ASS text so `\h` and soft `\n` no longer trigger an LTR wrapper on Persian-only lines.
- In ASS conversion, treat `\n` as a line break when `WrapStyle: 2`, an inline `\q2`, or `Banner` makes it one.
- Run Gitleaks in a separate concurrency group for each commit pushed to `main`, so a newer push does not cancel the earlier scan.
- Advance generation to `20` and normalization to `17` for the visible-ASS direction change. Rebuild recipe `19/16` workspaces into a distinct edition instead of reporting an untouched previous build as modified; preserve old files and require fresh render approval. See the [Rust 3.0.4 recheck](docs/audit-rust-304-2026-11-27.md), [issue #41](https://github.com/KiaroSama/Revayat-Subtitle-Skill/issues/41), and the [2026-11-28 edition migration recheck](docs/audit-revayat-subtitle-2026-11-28.md).
- Stop per-cue group refinement from sliding already-anchored dialogue cues across silence or through continuous loud scenes onto louder sound effects or neighboring lines, by scoring binary speech presence with onset-anchor and opening-voiced locks.
- Add scene-adaptive voiced activity (`120-3400 Hz`, 25 s local noise floor) and quiet-scene sibilant/fricative onset backtracking in `subsync-rs`; refuse backward snaps into unvoiced pre-speech hiss, refuse forward snaps over active voiced speech, and protect quiet or deep trailing voiced speech and short proportional reading tails from premature end trimming.

## [3.0.4] - 2026-11-27

- Check worker-reported start snaps against the cue end before refinement. Reject changed starts at zero and forward moves of 20 ms or less, as the engine does. Keep invalid worker output unpublished so a corrected run can retry (R01, H03).
- Extend a cue toward confirmed continuing speech even when that speech outlasts the adjustment budget. Check the cue’s own unpadded speech segment before extending, and leave its end unchanged if the next cue leaves no room to extend. Keep neighbor, audio-duration, and ASS timing bounds (R02, H02, S02).
- Look back from a confirmed onset to recover quiet, low-pitched starts. Use energy from 125 to 3400 Hz with upper-band evidence and a local noise floor to screen out isolated bass, drones, and flat music (S01).
- Keep valid sibling embeddings, and remove only unmatched bidi controls across the readable cue. Preserve balanced inner and cross-line scopes, markup, and drawings (R03, R04).
- Check the effective UAX #9 level before adding RTL or LTR wrappers. Respect the parity step and the first strong character in each FSI; use boundary marks if a wrapper would exceed level 125 (LTR-depth fix, H01).
- Use generation recipe `18` and normalization recipe `15`. Keep earlier editions and require fresh render evidence. See the [Rust 3.0.3 recheck](docs/audit-rust-303-2026-11-27.md) and [issue #39](https://github.com/KiaroSama/Revayat-Subtitle-Skill/issues/39).

## [3.0.3] - 2026-11-27

- Filter nearby speech onsets by overlap quality before snapping. When replaying worker results, check the implied onset after accounting for the configured lead-in (PR #38, A01–A02).
- Parse source ASS Default bold values as libass does. Expand abbreviated style schemas so generated columns survive conversion, including in mixed-source reviewed editions (PR #38, A03–A04).
- Use one FFmpeg deadline for probing, Center extraction, and mono fallback. Read FFprobe's structured JSON to detect Front Center (`FC`) without confusing it with Top Front Center (`TFC`) (PR #38, A05–A06).
- Align each cue's start and end to speech. Search farther for drift in standalone cues while keeping joined dialogue together. Extend ends that cut off speech, aim for 900 ms of readable duration when space allows, and trim excess silence toward a 250 ms trail-out. Bound end changes with `--end-adjust-ms` (default `600`) and validate the reported `cues_end_adjusted` count during replay.
- Wrap Persian RTL display lines in UAX #9 `RLM + RLI ... PDI` (`U+200F U+2067 ... U+2069`). Clean unbalanced bidi controls, replace intra-word `RLM` with ZWNJ, move reversed leading punctuation to the logical end, and keep commas from starting wrapped lines. Use generation recipe `17` and normalization recipe `14`.

## [3.0.2] - 2026-11-26

- Run Persian style and percent checks on inputs up to 16 MiB without exhausting the regex backtracking limit. Use a non-backtracking style matcher and a percent prepass that skips unrelated text (PR #36, F01).
- Score FPS drift using sparse maximum cue coverage beyond the FFT window. Duplicate and overlapping ASS rows no longer inflate tail energy (PR #36, F02). See the [post-merge Rust recheck](docs/audit-rust-postmerge-2026-11-25.md).
- Extract Front Center (`FC`) dialogue automatically on supported 5.1/7.1 tracks. Fall back to a mono downmix when the channel is unavailable or its RMS indicates silence.
- Keep dialogue chains with gaps of 150 ms or less together. Penalize distant timing shifts and target a 50 ms speech lead-in by default, adjustable with `--lead-in-ms`.
- Generate ASS with `B Koodak` at size `110`, outline and shadow `2`, and margins `10` on the left, right, and bottom. Default to non-bold, preserve a bold source ASS Default style, and allow `--bold`, `--no-bold`, and margin overrides. Bump the generation recipe to `15`.

## [3.0.1] - 2026-11-25

- Close the Rust audit's R01-R27 findings across subtitle processing, sync, installation, and output validation.
- Keep status checks working when a build staging directory disappears mid-scan. Fix Persian lint failures on long subtitle files by scanning single-line rules one line at a time.
- Score FPS drift against the full subtitle energy. Refine each dialogue cue's start and end against its own audio within neighboring cue bounds, then snap eligible starts to speech onsets.
- Validate marketplace versions against the release tag and require a passing full-history Gitleaks scan before building or signing release binaries.
- Improve Windows and Linux test reliability with isolated temporary directories for non-admin Windows runs and a bounded retry for Linux test launches that encounter `ETXTBSY`.
- Repair the Rust v3 subtitle pipeline's comment/override preservation, bidi scopes, SRT separator runs, generated styles, codec validation and literal JSON edition identities. Use generation recipe `14` and normalization recipe `13`; historical workspaces keep their sources and reviews while new editions require fresh image evidence.
- Preserve delayed/gapped audio timelines during sync, clean up owned processes on cancellation, bound standalone inputs, and replay external-worker endpoint transformations against the requested limits before publication.
- Correct automatic uninstall discovery, authenticated Unix executable ownership, early distribution budgets and Windows recovery path aliases. Keep legacy journal compatibility and safe retry behavior.
- Make diagnostic sink failures nonpanicking, log redacted failure causes, check supervised output delivery, preserve timeout/signal causes, and reject overflowing JSON integers and malformed public render timing.
- Recognize legitimate build staging in read-only status, apply PNG deadlines during incremental inflation, execute media tests on all four supported native Rust hosts, and require release tags to match package, manifest and binary versions.
- Document public adapter signature corrections and evidence in the [Rust v3 audit](docs/audit-rust-2026-11-25.md).

## [3.0.0] - 2026-11-25

### Runtime and distribution

- Move the runtime, installer and test suite to a pure Rust workspace using Rust `1.100.0`, edition `2024`. Ship no Python, PowerShell, or Bash scripts.
- Build two standalone binaries: `revayat-subtitle` with 16 subcommands, and `subsync` for aligning SRT and ASS to dialogue audio. Use `revayat-subtitle install` for installation and recovery. Copy local release outputs to `bin/`.
- Limit CI and releases to 64-bit Windows and Linux, each on x64 and arm64. CI builds both binaries for all four targets and runs workspace tests with FFmpeg and libass on x64 Windows and Linux. Media extraction and rendering still use external `ffmpeg` and `ffprobe`; rendering requires the libass `subtitles` filter.
- Update all five plugin manifest formats to `3.0.0`. Both READMEs use live badges for CI, license, latest published release, latest Git tag, and repository size.
- Use `GPL-3.0-or-later` across the Cargo workspace. Resolve symlinked video paths before rendering, sync new output directory entries on Unix, and skip regex compilation for glossary and idiom entries that cannot match.

### Subtitle workflow

- Document six sequential roles from initial translation to final delivery, with independent editorial and delivery reviews. Import `ffmpeg-skill` v4.7.1 guidance for checking audio tracks and timing. Update the bundled `humanizer` guide to v4.0.0 and retain the `persian` guide for natural phrasing and text mechanics.
- Keep Persian ASS and the bundled `B Koodak` font as defaults. Preserve literal HTML-looking ASS dialogue, overlapping ASS presentation order, and dialogue that mentions a link or subtitle service. Check reviewed links against the cues that survive normalization. Use generation recipe `13` and normalization recipe `12`; changed editions require fresh review.
- Bound malformed-comment scanning and preserve code spans and literal NUL characters during Persian linting.
- Handle CR, LF, CRLF, and mixed subtitle line endings. Refuse ambiguous SRT cue boundaries and audio without timing anchors. Stage complete sync outputs before publishing them to new paths. Refuse occupied package destinations, including dangling symlinks.
- Recover legacy installer registry overflow and authenticated interrupted transactions without discarding active records, journals, or backups. Cleanup retries leave later valid installations untouched.

## [2.0.0] - 2026-11-24

- Added all five plugin manifest formats matching the `cloudflare/skills` layout: Claude Code (`.claude-plugin/`), Cursor (`.cursor-plugin/` with marketplace), Codex (`.codex-plugin/` with `.agents/plugins/marketplace.json`), Antigravity (`.antigravity-plugin/`), and Agent Plugins 1.0.0 (`plugin.json`), with updated atomic multi-skill installation in `install/install.py`.
- Made ASS (`v4.00+`) the default output format with bundled `B Koodak` (`assets/fonts/BKOODB.TTF`) passed to FFmpeg/libass via `fontsdir`, subtle black outline (`1.5`) and shadow (`0.8`) by default (user-overridable), preserved italics/bold/alignment/colors/effects, tag-aware Persian ZWNJ enforcement, deterministic fansub/credit watermark removal, balanced 2-line `\N` wrapping (`<=42` visible chars/line), per-subline RTL + trailing `U+200F` punctuation anchoring, and chronological Translator Mode (`translator-ass` / `--translator-mode`).
- Ported the hot subtitle text/RTL/ZWNJ/wrapping/watermark/SRT-to-ASS pipeline (`rust/subcore-rs`), Persian typography linter (`rust/persian-lint-rs`), and subtitle markup/bidi core (`rust/markup-rs`) to pure Rust PyO3 crates via `rust-anything` through `gate`, and added a pure-Rust audio-to-subtitle synchronization engine and skill (`rust/subsync-rs`, `revayat-subtitle sync`, `skills/revayat-subtitle/sync/SKILL.md`, `skills/revayat-subtitle-sync/SKILL.md`, `commands/revayat-subtitle-sync.md`) combining FFmpeg 16 kHz PCM extraction, dual-feature VAD, FFT cross-correlation global/FPS sync, ALASS-style split-penalty DP alignment, and bounded per-cue boundary snapping.
- Expanded manual GitHub Actions CI (`ci.yml`) to 16 jobs covering workflow lint (`actionlint`/`zizmor`), Python 3.11/3.14 on Linux/Windows/macOS, full pytest suites, all five plugin manifests, v2 ASS/RTL pipeline tests, Rust `subsync-rs`, all three PyO3 Rust crates, Windows/Linux FFmpeg/libass rendering, and repository hygiene checks, and refreshed English/Persian documentation with 16 shields.io flat-square badges.

## [1.4.0] - 2026-11-18

- Revayat bundles Persian, Russian and English voice skills. Subtitle editors use the selected output language to choose the guide; Persian remains the default.
- The standalone installer and plugin ship the same guides, with pinned upstream sources and license notices.
- Project tests and workflow lint now run from one manual CI dispatch. CodeQL updates its `init` and `analyze` steps together.
