# Voice by output language

Use `project.json.target_language` for every editorial batch, including resumed batches and worker assignments. `prepare` defaults to `fa`. For a region or script variant, match the primary subtag case-insensitively: `fa-IR` uses `persian` + `persian-writing`, `ru-RU` uses `great-russian`, and `en-GB` uses `humanizer`. The source and chat languages do not select a guide.

| Target | Bundled skill | Claude plugin key |
| --- | --- | --- |
| `fa` | [persian](../../persian/SKILL.md) | `revayat-subtitle:persian` |
| `fa` | [persian-writing](../../persian-writing/SKILL.md) | `revayat-subtitle:persian-writing` |
| `ru` | [great-russian](../voice/great-russian/SKILL.md) | `revayat-subtitle:great-russian` |
| `en` | [humanizer](../voice/humanizer/SKILL.md) | `revayat-subtitle:humanizer` |

Load all four mandatory writing companions for **every** target and every editorial batch, including resumed work, parallel workers, layout text edits, and independent review. Use the local sibling entry points in a plugin or ordinary agent installation; for a standalone custom destination, the same guide directories are embedded below `SKILL_DIR/voice/native/`.

| Required guide | Sibling entry point (relative to this file) | Custom destination |
| --- | --- | --- |
| Persian | [persian](../../persian/SKILL.md) | `../voice/native/persian/SKILL.md` |
| Persian Writing | [persian-writing](../../persian-writing/SKILL.md) | `../voice/native/persian-writing/SKILL.md` |
| Avoid AI Writing | [avoid-ai-writing](../../avoid-ai-writing/SKILL.md) | `../voice/native/avoid-ai-writing/SKILL.md` |
| UX Writing | [ux-writing](../../ux-writing/SKILL.md) | `../voice/native/ux-writing/SKILL.md` |

Read the four guides and relevant locally bundled references, plus the target-specific guide above. If a host exposes plugin keys, the native directories still hold the complete material. Record the four resolved guide paths and applicable checks in the activity log before drafting or accepting any editorial handoff, then record the actual findings and corrections by cue ID. If a required guide or reference is missing, leave the affected editorial handoff pending, disclose the missing local file, and continue only independent mechanical preparation; do not claim it was applied or fetch/install anything automatically.

Use both Persian guides for Persian spans, even inside another target, not as rules for non-Persian prose. Avoid AI Writing is English-calibrated: use relevant manual prose judgment, never English lexical bans or detector scores for Persian. UX Writing is for source UI, system text, labels, titles and readable signs; do not rewrite ordinary dialogue or lyrics as interface copy. Read all four even where a specific rule is not applicable. Revayat's source fidelity, character register, timing, cue IDs, deliberate repetition, tags and protected spans always take precedence.

Draft for meaning, then edit for natural spoken rhythm and the character's register. For everyday anime dialogue in Persian, prefer natural colloquial spoken Persian (گفتاری و محاوره‌ای) matched to the speaker and relationship rather than stiff bookish prose. Do **not** blindly colloquialize intentional formal or literary lines (book readings, prophecies, narration, broadcasts, royal court, mentors, or deadpan AI speakers); judge register by scene and speaker role before changing verb forms. Use the guides on editable dialogue or display text only. Preserve cue IDs, timings, tags, vector paths, glossary entries, deliberate repetition, and the speaker's intent. Do not paste draft variants, editorial commentary, or headings into the worksheet. If polishing changes meaning or intensity, return to the source before accepting the wording. Apply [Persian typography](persian-typography.md) to Persian spans, including Persian inside a different target.

Never run a generic prose linter on raw ASS/SRT syntax or let it modify protected spans. Use `revayat-subtitle lint` (media-aware for `.ass` and `.srt`) and `revayat-subtitle lookup` for native mechanical checks. For a custom destination, use `--data-dir "SKILL_DIR/voice/native/persian/scripts/data"` if the native lookup does not locate its local banks. Do not install another plugin, call an external editing service, or upload subtitle text to apply these guides.
