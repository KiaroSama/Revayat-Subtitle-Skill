<div align="center">

<img src="docs/brand/Logo.png" width="240" alt="Revayat Subtitle">

# Revayat Subtitle

[![GitHub Actions CI](https://kiarosama.github.io/Revayat-Subtitle-Skill/ci.svg)](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/workflows/ci.yml)
[![Workspace function coverage](https://kiarosama.github.io/Revayat-Subtitle-Skill/coverage.svg)](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/workflows/ci.yml)
[![Gitleaks push scan](https://kiarosama.github.io/Revayat-Subtitle-Skill/gitleaks.svg)](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/workflows/gitleaks.yml)
[![Repository license](https://img.shields.io/github/license/KiaroSama/Revayat-Subtitle-Skill?style=flat-square&color=2563eb)](LICENSE)
[![Latest published release](https://img.shields.io/github/v/release/KiaroSama/Revayat-Subtitle-Skill?style=flat-square&color=ea580c)](https://github.com/KiaroSama/Revayat-Subtitle-Skill/releases)
[![Latest Git tag](https://img.shields.io/github/v/tag/KiaroSama/Revayat-Subtitle-Skill?style=flat-square&label=Tag&color=c2410c)](#releases-and-tags)
[![Pinned Rust version](https://img.shields.io/badge/Rust-1.101.0-8b5cf6?style=flat-square)](rust-toolchain.toml)
[![64-bit Windows and Linux](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux%20(64--bit)-0891b2?style=flat-square)](docs/platforms.md#supported-platforms)
[![Install with the Rust CLI](https://img.shields.io/badge/Install-Rust%20CLI-4f46e5?style=flat-square)](#install)
[![English and Persian documentation](https://img.shields.io/badge/Docs-English%20%7C%20Persian-0284c7?style=flat-square)](#documentation)
[![GitHub repository size](https://img.shields.io/github/repo-size/KiaroSama/Revayat-Subtitle-Skill?style=flat-square&color=ca8a04)](#repository-layout)
[![FFmpeg and libass for rendering](https://img.shields.io/badge/Render-FFmpeg%20%7C%20libass-334155?style=flat-square)](#media-tools)
[![ASS with bundled B Koodak](https://img.shields.io/badge/Default%20output-ASS%20%7C%20B%20Koodak-15803d?style=flat-square)](#subtitle-formats)
[![Six translation stages](https://img.shields.io/badge/Translation-6%20stages-b45309?style=flat-square)](#translation-workflow)
[![Support donations](https://img.shields.io/badge/Support-donations-d04a9a)](#donate)

</div>

[فارسی](README.fa.md)

Revayat Subtitle is a skill for translating and reviewing subtitles, with tools to convert ASS and SRT, check rendered frames, and align cues to dialogue audio. Persian is the default translation language. The final ZIP contains the reviewed episode subtitles; the series glossary is delivered separately.

Version `3.9.4` ships one Rust executable, `revayat-subtitle`, with built-in sync. The project uses Rust `1.101.0`, edition `2024`, and ships no Python, PowerShell, or Bash scripts. Releases and CI target 64-bit Windows and Linux only, on x64 and arm64.

## Install

Download the binary for your OS and architecture from [GitHub Releases](https://github.com/KiaroSama/Revayat-Subtitle-Skill/releases) and [verify its signature](docs/signing/README.md) before running it. Release filenames include the tag and target. Use the local filename below and put its directory on the agent's `PATH`.

The executable runs directly. Replace `subsync ...` in older scripts with `revayat-subtitle subsync ...`. See [OpenCode installation](.opencode/INSTALL.md) for the native skill paths. To install the agent skill, get a repository checkout for the same release tag. From its root, run `revayat-subtitle install --dry-run`, then `revayat-subtitle install` after reviewing the destinations. The installer reads the skill, command, and manifest files from that checkout.

### Build from source

From the repository root, with Rust `1.101.0` and the native target's linker available, build the executable and copy Cargo's output into the project's `bin/` directory. macOS source builds support atomic publication, but macOS is outside CI and signed releases.

Windows (PowerShell 7), producing `bin/revayat-subtitle.exe`:

```powershell
cargo build --workspace --release --locked
if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
New-Item -ItemType Directory -Force -Path bin | Out-Null
Copy-Item -LiteralPath target/release/revayat-subtitle.exe -Destination bin/
./bin/revayat-subtitle.exe install --dry-run
```

Linux (POSIX shell), producing `bin/revayat-subtitle`:

```sh
cargo build --workspace --release --locked &&
  mkdir -p bin &&
  cp target/release/revayat-subtitle bin/ &&
  ./bin/revayat-subtitle install --dry-run
```

After checking the destinations, repeat the `install` command without `--dry-run`. The default install selects existing user-level agent roots. Use `revayat-subtitle install --agent codex` to select one host, or `revayat-subtitle install --agent codex --scope project --path .` to install into the current project. If you pass `--force`, the installer backs up the existing installation before replacing it. Keep `bin/` on the host's `PATH` and reload the agent. See [host paths and recovery](docs/platforms.md#agent-installation).

Before reverting binaries, retain a compatible installer for existing journals and backups; see [installer downgrade compatibility](docs/platforms.md#installer-downgrade-compatibility).

### Plugin installation

The same skills ship for Claude Code, Cursor, Codex, Antigravity and the [other supported hosts](docs/platforms.md#plugin-manifests). In Claude Code:

```text
/plugin marketplace add KiaroSama/Revayat-Subtitle-Skill
/plugin install revayat-subtitle@revayat-subtitle-marketplace
```

The plugin exposes `translate-subtitles`, `revayat-subtitle-resume`, `revayat-subtitle-qa`, and `revayat-subtitle-sync` under the `revayat-subtitle` namespace. Keep the CLI available to the host. See [manifest paths](docs/platforms.md#plugin-manifests) for the other formats.

## Media tools

Use `--processing cpu` (default) to decode in software. Use `--processing gpu` with `render --video` for hardware decoding where available. The renderer reports fallback. Subtitle shaping, audio alignment and text editing run on the CPU.

Sync changes timestamps only. To remove old direction marks, keep the synced file and run `revayat-subtitle convert aligned.ass --out editor.ass --keep-watermarks` on a copy. Check line breaks and mixed-script punctuation in the target player.

A standalone download does not include the font file. For the bundled Persian font, put the executable in the matching checkout’s `bin/`, or pass `--fonts-dir` to render with a trusted font directory. Check actual rendered glyphs even if the media filters are ready.

For visual rendering and audio extraction, put `ffmpeg` and `ffprobe` on `PATH`. Rendering needs FFmpeg built with `libass` and the `subtitles` filter. Run `revayat-subtitle doctor` to check prerequisites; `ready: true` does not replace checking the actual rendered subtitles.

`revayat-subtitle sync` aligns each dialogue cue individually with the spoken audio. Back-to-back dialogue stays together, and eligible cues start 50 ms before speech by default (`--lead-in-ms 50`). End refinement defaults to `--end-adjust-ms 600` and targets about 250 ms after speech, with about 900 ms for reading when the gap allows. Video sync automatically selects the Front Center (`FC`) dialogue channel on 5.1/7.1 tracks and falls back to a mono downmix when needed.

The [waveform pass](skills/revayat-subtitle/references/audio-sync.md#per-cue-waveform) checks speech boundaries against 10 ms audio windows. It can recover a quiet start or extend a cut-off ending. Use `--diagnostics` to see 32 bars per cue and the additional timing changes. Listen to ambiguous passages before accepting the result.

Use the [FFmpeg guide](skills/revayat-subtitle/ffmpeg/SKILL.md), adapted from `ffmpeg-skill` v4.7.1, to identify the matching release and dialogue track. Use `--audio-stream a:1` to select the second track, or pass a pre-extracted 16 kHz mono PCM WAV with `--wav`. Keep the original subtitle and check playback near the beginning, middle, end, and any reported split.

```text
revayat-subtitle sync --video "Episode 01.mkv" --in "original.ass" --out "aligned.ass" --json-report "sync-report.json" --diagnostics "waveform.json"
revayat-subtitle sync --wav "Episode 01 dialogue.wav" --in "original.ass" --out "aligned-wav.ass" --json-report "sync-wav-report.json" --diagnostics "wav-waveform.json"
```

## Subtitle formats

The default Persian ASS style uses `B Koodak` calibrated proportionally to each script's `PlayResY` and `ScaledBorderAndShadow` from a rendered `480p` reference (`50` / `Outline 1` / `Shadow 1` / `MarginV 5` at 480p, `75` / `1.5` / `1.5` / `8` at 720p, `112` / `2.25` / `2.25` / `10` at 1080p; unscaled `2.25` outline/shadow when `ScaledBorderAndShadow: no`). `MarginL` and `MarginR` default to `10`, and `MarginV` stays in `5..=10`. `Bold` defaults to OFF (`0`) and is never inherited from source fansub styles; pass `--bold` to opt in. Flashback dialogue styles default to sky-blue outline `&H00FF7758` (`#5877FF`) with `BackColour=&H00000000` (override via `--flashback-outline-colour`). Referenced Persian dialogue styles are normalized consistently while keeping `Italic=-1`, `Alignment=8` on `*_top`, custom encodings, and sign/title styles intact. Pass `--font-size`, `--outline`, `--shadow`, or `--margin-v` to override, `--repair-styles` to add fallback rows for undefined fansub styles, and `--prune-unused-styles` to drop unreferenced rows. Embedded `[Fonts]` and `[Graphics]` sections are stripped by default (pass `--keep-embedded-fonts` to keep them). Generated Persian text uses logical order without hidden direction controls. Conversion preserves speaker dashes, repairs intra-word `RLM` to ZWNJ, and moves reversed leading punctuation to the logical end. The converter preserves supported ASS styling and effects, normalizes Persian letters and ZWNJ, and wraps at phrase boundaries without splitting tags. It logs unmistakable credit removals (including Persian fansub credits like `ترجمان`, `مترجمان`, and `دنیای انیمه`) and keeps ambiguous dialogue and Translator Notes. Use `--keep-watermarks` to retain credits.

```text
revayat-subtitle convert "episode.srt" --out "episode.ass"
revayat-subtitle translator-ass "base.ass" --donor "donor.srt" --source-comments --out "worksheet.ass"
```

Translator Mode keeps the primary release's overlap groups, fills uncovered timing slots from a donor release, and can store source text as non-display comments. For SRT delivery, choose `--output-format srt` at import so review and build use the same format. On `.ass` and `.srt` files, `lint` keeps anime kashida and ASCII `...` by default (pass `--strip-kashida` or `--unicode-ellipsis` to convert them; plain text keeps `--keep-kashida` and `--keep-ellipsis` opt-ins), protects spacing and inline tag joiners on ASS typeset/sign cues, trims leading spaces after `\N`, and converts balanced cross-`\N` quotes to `«...»`. See [format and typography details](skills/revayat-subtitle/references/subtitle-formats.md) and the [font notice](skills/revayat-subtitle/assets/fonts/NOTICE.txt).

Simple Persian dialogue uses a separate `Default RTL` style with `Encoding=-1` for [automatic direction in libass](https://github.com/libass/libass/wiki/Libass%27-ASS-Extensions#encoding-1). VSFilter rejects this extension. Check the target player, especially with custom styles. SRT direction depends on the player.

## Translation workflow

The [nine-step skill checklist](skills/revayat-subtitle/SKILL.md) covers intake and guides these six editorial stages through rendering and packaging.

The coordinator prepares a workspace from ASS, SRT, a folder, or a ZIP, checks the episode map, locks the glossary, and maintains a read-only `<work>/story.md` continuity record before handing off the work. Original source files and cue IDs stay intact.

1. Initial Translation: Draft each cue in context with natural spoken Persian dialogue by default and flag unresolved lines.
2. Typesetting & Layout: Preserve placement and effects; check line breaks, font coverage, and Persian right-to-left punctuation.
3. Editorial Review: An independent reviewer checks fidelity, spoken dialogue, names, and continuity, then records decisions against the exact worksheet revision.
4. Applying Translation: Apply the accepted decisions, build the edition, and align timing if requested.
5. File Re-Check & Issue Repair: Split adversarial recheck (`5a`), targeted repair (`5b`), and independent approval (`5c`) over fresh render samples, recording current-build verdicts in `<work>/review-ledger.tsv`.
6. Final Review & Delivery: An independent reviewer checks the current build and its evidence, then packages one subtitle per episode under `Sub/` in `Sub.zip`.

All four core writing skills ship natively under `skills/`: [persian](skills/persian/SKILL.md), [persian-writing](skills/persian-writing/SKILL.md), [avoid-ai-writing](skills/avoid-ai-writing/SKILL.md), and [ux-writing](skills/ux-writing/SKILL.md), alongside [humanizer v5.0.2](skills/revayat-subtitle/voice/humanizer/SKILL.md) and [great-russian](skills/revayat-subtitle/voice/great-russian/SKILL.md). Translation and review passes apply the native guides without relying on external installs. Together with the [Persian review guide](skills/revayat-subtitle/references/persian-review.md), they cover colloquial spoken register, source fidelity, read-aloud checks, نیم‌فاصله (ZWNJ), Persian letters, punctuation, and anti-AI editing. See [target voice guides](skills/revayat-subtitle/references/target-voice.md) for routing across Persian, Russian, and English.

Start a workspace with:

```text
revayat-subtitle prepare "season.zip" --work "work/season01" --series "Anime title" --season 1
revayat-subtitle status --work "work/season01"
```

Run the build after the editorial decisions are accepted. Keep the build in its original workspace and substitute its reported path for `BUILD`:

```text
revayat-subtitle build --work "work/season01"
revayat-subtitle render --build "BUILD" --episode S01E01 --video "episode01.mkv"
```

Inspect the PNGs and record what you saw. After QA confirms the current build and its review, package to a fresh ZIP path:

```text
revayat-subtitle qa --build "BUILD"
revayat-subtitle package --build "BUILD" --out "out/Sub.zip"
```

An unrun stage stays pending. If an edit changes the build, rerender it and renew its visual approvals. The [six-stage procedure](skills/revayat-subtitle/references/multi-agent-workflow.md) specifies the handoffs, including how to resume without repeating accepted work.

## Command reference

Run `revayat-subtitle <subcommand> --help` for command options. The CLI accepts `--help` and `--version`.

| Subcommand | Use |
| --- | --- |
| `doctor` | Check the media tools and libass support. |
| `prepare` | Import ASS, SRT, folders, or ZIP files and create review worksheets. |
| `build` | Validate cue decisions and write the reviewed edition. |
| `convert` | Convert SRT or ASS to Persian-ready ASS. |
| `translator-ass` | Run `convert --translator-mode` to make an ASS worksheet with donor slots. |
| `sync` | Align ASS or SRT to matching video or WAV audio. |
| `sync-batch` | Align matching subtitle and video files in a season. |
| `render` | Render visual samples with FFmpeg and validate the PNGs. |
| `qa` | Run read-only delivery checks against a reviewed build. |
| `package` | Write a delivery ZIP without replacing an existing file. |
| `status` | Report pending work and current build evidence without editing the workspace. |
| `handoff` | Validate revision-bound editorial proposals without applying them. |
| `supervise` | Run a child process under bounded process-tree supervision. |
| `install` | Install the skill or recover an interrupted installation. |
| `lint` | Check or fix Persian text mechanics and style. |
| `lookup` | Search the bundled glossary and idiom tables. |
| `score` | Score a submission against the review rubric. |

`revayat-subtitle subsync` preserves the former standalone options for SRT and ASS. It can write a JSON timing report. For `status` and `handoff`, exit `0` means complete, `1` means valid but pending, and `2` means invalid or stale. See [status and handoff contracts](skills/revayat-subtitle/references/workflow.md#read-only-status-and-editorial-handoffs).

## Logging

With `bin/revayat-subtitle`, logs go to `logs/` at the project root, regardless of the working directory. For a standalone executable outside a bin directory, look beside that executable. Set `REVAYAT_LOG_DIR` to choose a directory explicitly.

`revayat-subtitle` execution uses UTF-8 logs named `logs/revayat-subtitle_YYYY-MM-DD_HH-mm-ss_UTC.log`, with a suffix when a filename would collide. Each line uses `[YYYY-MM-DD HH:mm:ss UTC] [LEVEL] [COMPONENT] Message`. Logs record progress, failures, and exit status without subtitle bodies or secrets. The levels are `DEBUG`, `INFO`, `WARNING`, `ERROR`, and `CRITICAL`; use `--log-level` for more detail. Logs are not deleted automatically. Review local path information before sharing one with a bug report. Agent activity logs are separate from these CLI logs. The `revayat-subtitle subsync` command writes its JSON result to stdout and diagnostics to stderr; use `--json-report` to save its result, or run through `revayat-subtitle sync` for operational file logging.

## Verification

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

CI builds the CLI for all four targets and runs workspace tests with FFmpeg/libass on all four supported targets. Check the [verification scope](docs/verification.md) for which checks run where. Rust checks and PNG tests cannot establish translation accuracy or confirm timing in your player; those require cue review and playback on the matching media.

## Documentation

- [Main skill](skills/revayat-subtitle/SKILL.md) and [working files and commands](skills/revayat-subtitle/references/workflow.md)
- [Audio sync reference](skills/revayat-subtitle/references/audio-sync.md) and [Persian typography](skills/revayat-subtitle/references/persian-typography.md)
- [Source language rules](skills/revayat-subtitle/references/source-languages.md) and [evaluation rubric](evaluation/rubric.md)
- [Persian README](README.fa.md) and [changelog](CHANGELOG.md)

## Repository layout

- `crates/`: Rust workspace code for the CLI, subtitle processing, and audio alignment.
- `skills/` and `commands/`: Agent instructions, workflow references, voice guides, and bundled assets.
- `docs/`: Platform, verification, and signing references.
- `bin/`: Local release executable; generated and not tracked.

<a id="releases-and-tags"></a>

## Releases and tags

The badges update automatically from [GitHub releases](https://github.com/KiaroSama/Revayat-Subtitle-Skill/releases) and [Git tags](https://github.com/KiaroSama/Revayat-Subtitle-Skill/tags). A tag can appear before its release files are published.

## Author

Kiaro Sama ([KiaroSama](https://github.com/KiaroSama)) · [Kiaro.Sama.Dev@gmail.com](mailto:Kiaro.Sama.Dev@gmail.com)

## License

Copyright © 2026 Kiaro Sama. Released under the [GNU General Public License v3.0 or later](LICENSE).

## Donate

If this project helps you, donations are appreciated.

| Currency | Network | Address |
| --- | --- | --- |
| Bitcoin (BTC) | Bitcoin | `bc1qmth5m03pu5hujw5xw5jmywam3jj3sqwqupesdt` |
| USDT, BNB, USDC, etc. | BEP20 | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
| USDT, TRX, USDC, etc. | TRC20 | `TWBA3xFTqgZAeAYMxqo85xWnzvty3DcAhw` |
| Ethereum (ETH) | ERC20 | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
| TON | TON | `UQCN8Umo_OfOWqImZetQsrNStPcmLkMAKajFyiCOhso23NDb` |
| Litecoin (LTC) | LTC | `ltc1qntqnnrunadurnw4cshv3qgspywrueyyeyngwuy` |
| Solana (SOL) | Solana | `7B2wkczUjmkDhETwQuknBL8sUsbuV7nErxc317TmQuwR` |
| Polygon (POL) | Polygon | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |

GitHub Sponsors: [KiaroSama](https://github.com/sponsors/KiaroSama).
