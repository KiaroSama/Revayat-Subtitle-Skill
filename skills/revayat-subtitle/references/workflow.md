# Working files and commands

Use the Rust `revayat-subtitle` CLI. Rendering requires FFmpeg with libass.
All text output is UTF-8; ASS uses logical Unicode, SRT numbering is regenerated,
and source timestamps stay unchanged unless explicitly reviewed.
ASS output has 10 ms precision: SRT donor times are floored, original/reviewed/emitted
values are recorded, and a conversion that collapses duration is refused.

After intake, follow the [mandatory six-stage workflow and copy-ready prompts](multi-agent-workflow.md):
Initial Translation, Typesetting & Layout, Editorial Review, Translation Applier
& Edition Builder, File Re-Check & Issue Fixer, then Final Review & Delivery.
Use this reference for the worksheet, handoff and delivery contracts at every stage.
Before dispatch, the coordinator prepares the read-only `<work>/story.md`
[snapshot](glossary-and-voice.md#keep-a-story-record) for continuity. Keep it out of
the subtitle ZIP. For Persian dialogue, apply the [two-pass review](persian-review.md).

## Import and resume

```text
revayat-subtitle doctor
revayat-subtitle prepare "season.zip" --work "work/season02" --series "Series title" --season 2 --glossary "previous/glossary.json"
```

Use `--target-language LANG` only for an explicitly requested non-Persian target.
`prepare` requires a new work directory. To resume, read its existing `project.json`,
`glossary.json`, and worksheets, then continue the pending decisions. Do not import
over them. Input limits: 1,000 subtitles, 16 MiB per subtitle, 256 MiB combined,
10,000 ZIP members. ZIP paths and symlinks are checked and no archive is extracted
into arbitrary paths. Encrypted/legacy archives need a separately authorized import.
Traversal stops at 100,000 entries, a source at 100,000 cues, and a workspace at
250,000 cues or 512 MiB of expanded source/worksheet data. Editable JSON is limited
to 64 MiB per file and rejects duplicate keys, non-finite numbers and wrong types.
The same serialized-byte limit applies before a JSON write is published; escaped
text can exceed it even when the source subtitle fits. Such imports fail without
publishing a partial workspace. Encodings must be bytes-to-text codecs; `base64`,
`rot13` and compression transforms are refused during preflight. Artifact reads
accept regular files, with a bounded read and descriptor-type recheck.

`sources/` contains byte-identical copies, named by stable IDs. Worksheets contain
every Dialogue/SRT cue, including empty cues; hidden ASS Comment events are counted
in the inventory and removed without translation. Strict parsing fails on malformed
input instead of silently dropping unknown rows. Fix a separately preserved copy
and import again when a file needs a structural repair.

## Read-only status and editorial handoffs

```text
revayat-subtitle status --work "WORK"
revayat-subtitle handoff --work "WORK" --assignment "assignment.json" --result "proposal.json"
```

Both return version-1 JSON without subtitle bodies: exit 0 means mechanically
complete, 1 means valid pending work, and 2 means malformed or stale input.
`status` validates immutable sources and exact worksheet coverage, reports the
first pending source/cue, glossary and assignment gaps, and checks the edition
matching canonical current input. Missing renders/reviews are pending; changed
current evidence is invalid. Older edition identities are listed stale, not
rewritten or treated as approval. Source revision drift is an error, not a stale
edition to select. At most 1,000 edition directories and 1 MiB report output.

`handoff` accepts repeatable assignment/result files matched by assignment ID,
never positional order. Assignment fields: `version: 1`, ASCII `id` (1–80 chars),
`source`, optional current `episode`, `source_sha256`, exact raw-byte
`glossary_sha256`, `assigned_ids`, and `context_ids`. Result fields: `version: 1`,
`assignment_id`, matching hashes, worksheet-shaped `rows`, `status` (`complete`
or `pending`), optional canonical relative `activity_log` reference (data only,
not opened or executed). Every assigned ID occurs exactly once; context-only,
extra, duplicate, overlapping and stale proposals refuse. Unknown envelope or
proposal fields refuse. Files are capped at 16 MiB, 1,000 files per kind,
100,000 rows per file and 250,000 assigned rows total. Shape-valid unresolved
rows remain pending. `coordinator_review_required` is always true and
`linguistic_quality_certified` is always false. No dispatch, import, merge,
consent change or visual signoff occurs. Project/worksheet/edition bytes stay
unchanged; ordinary operational logging is the only allowed write.

JSON saves stage complete UTF-8 bytes, flush/fsync, close and exact readback
before atomic replacement and final readback. Pre-replacement failures retain
old state; after-effect failures report changed or unknown truthfully. POSIX
parent-directory sync is attempted, Windows has no universal directory-sync
promise. These acknowledgements are not multi-file or power-loss certification
and do not cover external editors' writes.

## Episode map

Edit only the configuration fields in `project.json`; preserve source identities,
paths, hashes and encodings. `episodes` starts empty to prevent guessed numbering.

```json
{
  "font_policy": "keep",
  "episodes": [
    {
      "id": "S02E01",
      "base": "s0001",
      "alternates": ["s0002"],
      "comparison": "ASS provides timed signs; the SRT resolves two dialogue mistranslations."
    },
    {
      "id": "S02OVA01",
      "base": "s0003",
      "alternates": [],
      "comparison": "Only candidate; complete dialogue and timing reviewed."
    }
  ]
}
```

This is an example of fields to edit, **not a replacement project file**. Every
source is assigned exactly once. Use `remove` instead of `keep` only for requested
embedded-font removal. If embedded fonts exist and no choice was supplied for the
batch, ask the user and record the answer before delivery. ASS is the default even
for SRT-only input. For requested SRT delivery from an SRT base, pass
`--output-format srt` at import or set `project.json.output_format` to `srt` before
review and build. The builder refuses SRT from an ASS base because it would lose
presentation. The workspace format keeps `status` and `build` on the same edition.
The builder adapts ordinary SRT italic, bold, underline and strike markup for ASS.
More complex donor markup is refused for deliberate adaptation.

## Glossary

`glossary.json` holds `series`, `research`, `terms`, and `terms_reviewed`.
Research entries contain a real `url` and a `note` about the verified identity or
name. Terms contain `source`, `target`, `locked: true`, and optionally `aliases`,
`kind`, `source_url`, and `note`. Preserve these in following seasons.
Set `terms_reviewed` only after research and review. The builder checks that the
record is present; verifying the sources and applying names throughout the text
are the agent's responsibility. See [glossary-and-voice.md](glossary-and-voice.md)
for research, honorifics and sequel continuity. No fabricated URLs or signoffs.

## Every worksheet row

Keep `id` and `source_text` unchanged. Read all lines, fill `text` where needed,
choose an action, and set `reviewed: true` only afterwards.

| Action | Meaning |
| --- | --- |
| `edit` | Keep this cue using the complete reviewed `text`, including retained markup. |
| `preserve` | Keep the original nonlinguistic effect, symbol or already-correct literal. |
| `credit` | Remove verified promotion; a specific `note` is required. |
| `empty` | Remove a truly empty cue; prose and drawings prevent this action. |
| `alternate` | Omit duplicate candidate content; provide a `note` and `links` to retained cues. |

Links use `s0001:c000023`; a split/merged alternative can link to several retained
cues. To borrow a better translation while retaining ASS presentation, put the
improved wording in the base cue and mark the redundant donor `alternate`.
To retain content missing from the base, use `edit`/`preserve` on the donor cue.
Do not concatenate entire releases. Review timing and avoid duplicate retained speech.

`start_ms`/`end_ms` are integers; retiming requires `timing_note`. Changing protected
tags/drawings requires `structure_note` plus visual inspection. An explanation is
an audit record, not a correctness certificate. ASS physical line breaks use
literal `\N`; actual newline characters would corrupt its event format.

## Build, visual evidence and deliver

```text
revayat-subtitle build --work "work/season02"
revayat-subtitle render --build "BUILD" --episode S02E01 --all-cues
revayat-subtitle render --build "BUILD" --episode S02OVA01 --video "ova.mkv" --fonts-dir "fonts"
```

Build paths are derived from project, worksheet and glossary content. Keep the
build under its original workspace: render/package recheck that workspace. A changed
edit creates a new build; use that new path, not the old one. Repeated identical
builds are read back and checked, so accidental output edits are refused.

The generation recipe is part of the edition identity, separate from reviewed-input
identity. Schema-1 workspaces remain readable; rebuild and rerender legacy editions
with the current recipe. Old editions/decisions stay intact; image approvals are
not copied to changed output. Provenance retains input-root/member origins without
private absolute paths, emitted cue indices and effective timing.

Each episode render writes a new PNG directory and `renders/EPISODE.json`.
Its `receipt.json` binds sampler/renderer fingerprints, provided font files,
background, sample cue IDs and actual decoded images. Keep it immutable; review
only the editable notes/flags. Default samples cover reset styles, inline fonts,
mixed direction, changed structure and every animated event's phases, even when
its override commands match another event. Use `--all-cues` for
complete cue coverage. Equal pixels at different samples are allowed; reused paths
or hardlinked image files are not. System fallback fonts still need visual review.
Generation recipe 22 and normalization 19 require new render approval. The sampler version is 13.
ASS preserves incoming read order within connected overlap groups and sorts only
independent groups chronologically. Base cues precede retained donors in declared
candidate order; provenance follows the physical emitted rows even with repeated
cue IDs. Default ASS sampling includes earliest/latest onsets and the longest-ending
cue, not merely the first and last file rows. This is representative coverage, not
inspection of every overlapping instant; use `--all-cues` for complete cue sampling.
Legacy `Banner`/`Scroll` effects receive event-specific phases; layer/margin changes
also distinguish sample layouts. Rebuild in the same workspace after upgrading:
old source decisions and editions remain, but changed output needs fresh images
and review. Existing approvals never transfer to a changed edition.
Stage 5 reviewers open each image and record the verdict in the [review ledger](multi-agent-workflow.md#ledger-and-handoff).
After accepting a frame, set `reviewed` to `true` and write a real observation in
`note`. Only the independent review can reapprove changed outputs after a repair.
Keep timestamps and hashes unchanged. Each FFmpeg child has a 45-second
bound; a timeout kills its owned process tree and blocks the command. A failed
render preserves earlier evidence and any diagnostic images; it never marks success.

```text
revayat-subtitle package --build "BUILD" --out "out/Sub.zip"
```

The ZIP must not already exist. It contains only `Sub/SxxEyy.ass` or `.srt`, and
OVA equivalents. Logs, source candidates, review JSON and glossary stay outside it.
Attach `BUILD/glossary.json` separately for continuity. `sync_verified: true`
means every episode has a matching [sync receipt](audio-sync.md#attach-sync-evidence-to-an-edition).
Generated frames and sync receipts do not replace playback review.

Run `revayat-subtitle qa --build "BUILD"` for the same checks without creating a ZIP.
The CLI does not check `story.md`, snapshot receipts or `review-ledger.tsv`.
The coordinator checks those records before handoff; Stage 6 independently
confirms the ledger against current evidence before packaging.
Every agent must also keep its own activity log beside the translated files,
as required by `SKILL.md`; the helper execution logs below do not replace it.

## Logging and limits

Standard commands write `logs/revayat-subtitle_YYYY-MM-DD_HH-mm-ss_UTC.log`
under the project root for a binary in `bin/`, otherwise beside the executable.
Help, version and legacy `subsync` skip this log. Collisions receive a suffix. Entries are UTC `[timestamp] [LEVEL]
 [COMPONENT] Message`. `REVAYAT_LOG_DIR` overrides the directory; a read-only
installation falls back to stderr. Logs include progress, error types and exit
status, not subtitle bodies. `REVAYAT_LOG_LEVEL` accepts DEBUG, INFO (default),
WARNING, ERROR or CRITICAL; invalid values fail clearly. No automatic deletion is enabled;
review logs for local path information before sharing and remove old logs as needed.

Tool output is bounded to 16 MiB by default, with separate wall/idle deadlines and
whole-tree ownership. Rendering has a 900-second episode budget, 5,000-frame limit
and 2 GiB image budget. PNG validation accepts the generated noninterlaced 8-bit
RGB/RGBA profile, at most 64 MiB, 16 million pixels and 8,192 pixels per dimension.
Provided fonts are limited to 128 files/64 MiB total/32 MiB each; videos to 16 GiB.
Split oversized jobs deliberately; a limit refusal does not approve partial output.

The six roles hand off work in sequence. Parallel assignments within a role still
require the user's batch consent. Follow [parallel-editorial.md](parallel-editorial.md)
for disjoint ranges, separate worker logs and glossary revision checks.

Semantic editing and image inspection need a capable agent with filesystem, shell,
web search and image-viewing access. Missing capabilities leave the relevant stage
unverified. Malformed/legacy formats, incompatible video cuts, complex cross-format
markup, different ASS canvases and conflicting embedded font sets require explicit
reconciliation; the helpers fail clearly instead of flattening or losing content.
