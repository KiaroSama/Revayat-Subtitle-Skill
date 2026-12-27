# Voice by output language

Use `project.json.target_language` for every editorial batch, including resumed batches and worker assignments. `prepare` defaults to `fa`. For a region or script variant, match the primary subtag case-insensitively: `fa-IR` uses `persian` + `persian-writing`, `ru-RU` uses `great-russian`, and `en-GB` uses `humanizer`. The source and chat languages do not select a guide.

| Target | Bundled skill | Claude plugin key |
| --- | --- | --- |
| `fa` | [persian](../../persian/SKILL.md) | `revayat-subtitle:persian` |
| `fa` | [persian-writing](../../persian-writing/SKILL.md) | `revayat-subtitle:persian-writing` |
| `ru` | [great-russian](../voice/great-russian/SKILL.md) | `revayat-subtitle:great-russian` |
| `en` | [humanizer](../voice/humanizer/SKILL.md) | `revayat-subtitle:humanizer` |

Always load BOTH mandatory cross-cutting writing skills from this repository alongside the target language guide during every translation, review, and copy-edit pass:

| Mandatory companion | Bundled skill | Role |
| --- | --- | --- |
| Anti-AI prose audit | [avoid-ai-writing](../../avoid-ai-writing/SKILL.md) | Removes AI writing tells, filler, formulaic openers, and stiff transitions across dialogue, docs, and notes. |
| UI & sign microcopy | [ux-writing](../../ux-writing/SKILL.md) | Keeps CLI messages, docs, menus, and readable on-screen UI/system signs clear, concise, and consistent. |

All four core skills (`persian`, `persian-writing`, `avoid-ai-writing`, `ux-writing`) ship natively inside top-level `skills/` so translation never depends on external installations. If the host does not expose a plugin key, read the linked `SKILL.md` directly. If an expected guide is missing, report it and use the subtitle policy without claiming you applied the guide. For other targets, use the subtitle policy and the researched conventions of that language.

Draft for meaning, then edit for natural spoken rhythm and the character's register. For everyday anime dialogue in Persian, prefer natural colloquial spoken Persian (گفتاری و محاوره‌ای) matched to the speaker and relationship rather than stiff bookish prose. Do **not** blindly colloquialize intentional formal or literary lines (book readings, prophecies, narration, broadcasts, royal court, mentors, or deadpan AI speakers); judge register by scene and speaker role before changing verb forms. Use the guides on editable dialogue or display text only. Preserve cue IDs, timings, tags, vector paths, glossary entries, deliberate repetition, and the speaker's intent. Do not paste draft variants, editorial commentary, or headings into the worksheet. If polishing changes meaning or intensity, return to the source before accepting the wording. Apply [Persian typography](persian-typography.md) to Persian spans, including Persian inside a different target.

Never run a prose linter on raw ASS/SRT syntax or let it modify protected spans. Use `revayat-subtitle lint` (media-aware for `.ass` and `.srt`) and `revayat-subtitle lookup` for native mechanical checks. Do not install another plugin, call an external editing service, or upload subtitle text to apply these guides.
