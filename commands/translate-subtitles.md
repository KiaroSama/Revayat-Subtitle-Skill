---
description: Translate or edit anime subtitles. Persian is the default; specify another target in the request.
argument-hint: <ASS, SRT, ZIP or folder> [series and season]
---

Use `revayat-subtitle` for **$ARGUMENTS**. Resolve the installed skill's `SKILL.md`,
follow its intake checklist and run the [six stages with the supplied prompts](../skills/revayat-subtitle/references/multi-agent-workflow.md)
in order: Initial Translation, Typesetting & Layout, Editorial Review, Translation
Applier & Edition Builder, File Re-Check & Issue Fixer, Final Review & Delivery.
Persian is the default target. Always load all four native writing companions (`persian`, `persian-writing`, `avoid-ai-writing`, and `ux-writing`) via the [local voice router](../skills/revayat-subtitle/references/target-voice.md) on every translation and review pass. Apply only relevant language/content rules, log their resolved paths and actual checks, and leave an affected editorial handoff pending when a required guide is missing. For dialogue, use natural spoken/colloquial Persian (گفتاری و محاوره‌ای) unless
its speaker, relationship or medium calls for another register. Follow the
[Persian fidelity and read-aloud checks](../skills/revayat-subtitle/references/persian-review.md).
For another target, choose its voice guide. Translate
directly from the original when understood. Read every cue of every
candidate, research the anime, reuse the series glossary, keep Japanese honorifics,
ask about retaining/removing embedded fonts when present unless already decided,
and inspect the FFmpeg images. Default ASS output uses bundled `B Koodak` (`assets/fonts/BKOODB.TTF`) unless the user provides a reference episode style; never emit hidden bidi controls (`U+200E`, `U+200F`, `U+202A`–`U+202E`, `U+2066`–`U+2069`) into subtitle files, and keep per-dialogue `{\fe-1}` alongside `Encoding=-1` on Persian/RTL ASS dialogue for Subtitle Edit 4.0.16 compatibility. When synchronizing, dialogue-by-dialogue audio sync is mandatory (never a uniform shift alone), keeping ASS signs/titles frame-locked. Keep the required agent activity log beside the
translated files throughout the task.
The six roles run in sequence. Offer parallel cue assignments within a stage only
with user consent and host support; they do not replace independent review.
Keep continuity in `<work>/story.md` and track Stage 5 approval separately from
repairs in `<work>/review-ledger.tsv`. Return the verified `Sub.zip` and the separate continuity glossary.
