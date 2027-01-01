# Optional parallel translation and editing

This optional procedure splits cue assignments within a role in the mandatory
[six-stage workflow](multi-agent-workflow.md). Use it only when the host supports
subagents and the user has agreed to parallel work for this batch. Each worker
follows [voice by output language](target-voice.md), loads all four local writing guides, records paths and actual checks, and leaves the handoff pending if required material is missing. The same fidelity and review rules apply to translations and subtitle corrections.

## Ask before dispatch

Before editorial work, ask once: **“Would you like multiple subagents to translate
or edit separate parts in parallel? This can reduce elapsed time on large batches,
but may use more tokens and needs a final consistency review.”**

In Persian: **«می‌خواهی ترجمه یا اصلاح این مجموعه را چند ساب‌ایجنت به‌صورت موازی
انجام بدهند؟ برای کارهای بزرگ می‌تواند سریع‌تر باشد، ولی ممکن است توکن بیشتری
مصرف کند و در پایان به یکدست‌سازی نیاز دارد.»**

Do not ask again if the user already decided for this batch or supplied an explicit
standing preference. Record consent/decline and any worker/cost limit in the activity
log. No answer is not consent: continue authorized sequential work without dispatch.
If the host has no subagents, explain that limitation and use the sequential workflow.
Do not pretend separate prompts, fictional workers or parallel API calls are subagents.
Never install a provider, upload subtitles or change host settings to enable this mode.

## Divide the work without shared writes

The coordinator completes inventory, series research, glossary and release/episode
assignment first. Prefer assigning a whole episode with all its candidates to one
worker. For a long single episode, use disjoint cue ranges with explicit source IDs;
include donor cues in the assignment so candidate content is neither lost nor counted
twice. Neighboring source cues are read-only context, not additional assigned output.

Give each worker:

- Exact assigned source/cue IDs, immutable source text/hashes and output language.
- The same locked glossary and its revision/hash, character voice and language profile.
- A read-only `<work>/story.md` snapshot with its raw-byte SHA-256 and surrounding
  dialogue, including any resolved speaker or referent notes.
- Any approved neighboring Persian cues as read-only style context, clearly
  separated from source evidence and never re-emitted as assigned output.
- A unique result file and a unique activity-log filename; the required review schema.
- The complete preservation, Japanese-honorific, no-censorship, markup and uncertainty rules.

Choose a bounded worker count from actual host slots, the user's limit and context
cost. Two workers are a reasonable starting point for a large batch. Workers must
not spawn further workers or overwrite each other's results. Small batches may be
faster sequentially; do not promise a measured speedup without measurement.

Only the coordinator writes shared worksheets, project configuration, story and glossary.
Workers return proposed row decisions in their own files. They never edit originals,
published subtitles, shared approvals or another worker's range. Font choices remain
the user's decision; workers report a font issue to the coordinator instead of asking
the user independently or silently removing/replacing fonts.

## Worker handoff contract

Every assignment names the series, episode, source language, target, source identity,
glossary revision, assigned IDs, context-only IDs, result path and log path. Require
exactly one result for each assigned cue and no results for context-only cues.
Keep original IDs/text and all worksheet fields intact. Use the existing actions and
reasons; an unresolved meaning stays pending instead of receiving invented approval.

Each worker records its real progress, reviewed ID ranges, counts, uncertainties and
errors in its own UTF-8 UTC activity log. Keep logs beside the translated subtitle
files once that directory exists; temporary work-folder logs are moved there before
delivery. Do not concurrently append to one shared file. Do not log full subtitle
bodies, private reasoning or unperformed checks.

## Swap drafts for independent review

The coordinator gives each worker a snapshot receipt before dispatch, with
`assignment_id`, `generation`, `source_sha256`, `glossary_sha256` and
`story_sha256`. The worker returns the receipt with the exact draft and adds its
raw-byte `draft_sha256`. This receipt is a coordinator
record; keep the CLI's version-1 assignment/result JSON unchanged.

Once drafting ends for an assignment, swap its finished draft and read-only
snapshots to a worker who did not draft those cues, or have the independent Stage
3 reviewer take it. Give the reviewer neighboring cues without assigning them a
second time. The review result goes to a separate file and cites the same
snapshot receipt. Review meaning against the original, then read the target on
its own. For Persian, use [the two-pass review](persian-review.md). Reviewers
propose repairs and cite cue IDs; they do not change one another's drafts.

## Integrate and review

The coordinator checks assignment generation and all receipt hashes before
accepting a review. If any source, glossary or story snapshot changed, identify
the affected ranges, stop or reconcile superseded workers, issue a new generation
and re-review affected drafts before integrating. Reject any result for an older
generation. Never mix evidence from different snapshots within one assignment.

Before importing a worker result, the coordinator checks source identity and glossary
revision, exact ID coverage, unchanged source text, valid decisions/fields, and absence
of overlapping or extra rows. Reject stale, malformed, incomplete or conflicting
results. The normal build validation remains mandatory after integration. Use the read-only
`handoff --work WORK --assignment FILE --result FILE` command for version-1
revision/coverage checks; repeat assignment/result options for separate workers.
See [workflow.md](workflow.md#read-only-status-and-editorial-handoffs) for exact
fields/caps. Exit 0 is mechanically complete, 1 is valid pending, 2 is invalid/stale.
`coordinator_review_required: true` always remains: this command never dispatches,
imports, merges, grants consent or manufactures editorial/image approval.

Resolve new terminology centrally. If a glossary decision changes, notify affected
workers and re-review affected returned cues against the new revision; do not silently
mix revisions. Review chunk boundaries, speaker references, negation, honorifics,
names, tone, signs/lyrics and donor links across the complete edition.

Read every returned cue against its source before accepting it and perform the final
whole-episode fluency/continuity pass. Worker success messages are not quality evidence.
The coordinator accepts worker proposals and owns integration. Stages 4 to 6 own
building, visual checks and packaging as specified in the six-stage workflow.
The coordinator keeps the master activity log with the outcome and worker coverage.
The subtitle ZIP still contains only one subtitle per episode unless the user asks
for logs or other extra files.

## Failure and resume

If a worker fails, keep completed validated ranges, record the missing IDs and retry
only that assignment or finish it sequentially. Stop/reconcile duplicate or abandoned
workers before reassignment. On resume, verify the assignment generation and
snapshot receipt against current inputs and saved results; never assume an
interrupted worker finished. Resolve all assigned ranges
and stop owned workers before final delivery. Partial work is reported as partial.
