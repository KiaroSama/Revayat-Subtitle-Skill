# Review spoken Persian subtitles

Use this for a Persian target alongside the four bundled native skills (`skills/persian`, `skills/persian-writing`, `skills/avoid-ai-writing`, and `skills/ux-writing`). Stage 1 uses it to draft and self-check; Stage 3 applies both passes independently. Use the same checks on the candidate and final edition in Stages 5 and 6. A good read-aloud cannot settle an unclear source line.

## Pass 1: Compare with the source

Read the full scene and identify the speaker and addressee. Use the original when you understand it, and check the locked glossary and `<work>/story.md` for the relationship and what each character knows at this point. A note in the story file cannot override what the source says.

Check each cue for the action and who is doing it. Preserve tense, negation, conditions, quantities, references and the force of the line. Keep the joke, threat, hesitation or insult at its original intensity. Preserve profanity, sexual language and slurs without censoring or escalating them. Keep Japanese honorifics as spoken, including changes or omissions that signal a shift in the relationship. Check signs, lyrics and narration against their own source and register. Record uncertainty by source ID and cue ID and leave it pending.

## Pass 2: Read the Persian on its own

Close the source and read the Persian aloud in scene order. Everyday dialogue should sound like something that speaker would say to that person in that moment. Use natural Persian word order and contractions where they fit. Delete stiff filler added by the translation; keep repetitions, interruptions and pauses that matter to the scene. Do not spell every sound phonetically or give every character the same slang. Use formal or literary Persian when the speaker, relationship or medium calls for it, such as a formal address, written notice, poem or narrated passage.

| Situation | What to listen for |
| --- | --- |
| Friends talking at home | A direct, familiar line without written-language phrasing. |
| A student addressing a teacher | Natural spoken Persian with the source's degree of respect. |
| An announcement read aloud | A formal voice if the announcement is formal in the source. |
| Book reading, prophecy, narration, royal court, mentor, deadpan AI | **Intentional formal or literary Persian.** Never blindly colloquialize these cues. |

Before rewriting any formal line into spoken Persian, check the speaker's role and scene context. Only rewrite abrupt, translator-caused written forms in casual dialogue; preserve deliberate literary, prophetic, book-reading, broadcast, mentor, royal, or AI register.

These examples assume ordinary dialogue. Keep formal language when it carries meaning, such as a courtly form of address.

‏⁧Bookish: «می‌خواهم به منزل بروم.» Spoken: «می‌خوام برم خونه.»⁩

‏⁧Stiff: «چه کاری انجام می‌دهی؟» Spoken: «چیکار می‌کنی؟»⁩

‏⁧Indirect: «آیا می‌توانی به من بگویی چه شد؟» Spoken: «می‌تونی بگی چی شد؟»⁩

‏⁧Keep the distinction between familiar «تو» and respectful «شما». Check the speaker's relationship to the addressee before changing either. Fix common colloquial typos and broken spacing (for example «نیتسم» → «نیستم», «راجب» → «راجع به», «حدأقل» → «حداقل», «بی شعوری» → «بی‌شعوری», «بزودی» → «به‌زودی», and stray kashida endings like «عشق‌ـه» → «عشقه»). Never leave written verb forms («می‌خواهم»، «می‌شود»، «این‌ها») in casual dialogue unless the character speaks formally.⁩

After rewriting a line, check it against the source again. Fix anything that shifted during the read-aloud pass. Run `revayat-subtitle lint --check --style "TARGET_TEXT"` on a UTF-8 export of readable cue text. Check [Persian typography](persian-typography.md) for ZWNJ, Persian letters, quotation scope and mixed-script punctuation. Treat the lint results as suggestions to review by cue ID.

## Pass 3: Check pacing and typography

Read the cue within its available screen time. Break long lines at a natural pause and remove translator-added filler without cutting meaning. Preserve approved timings and mark cues that still cannot be read comfortably. Keep punctuation in logical order without hidden direction controls and follow the ZWNJ rules in the typography guide.

Inspect the PNG evidence for joining, direction, font fallback, punctuation, visible emphasis and readable line breaks. Follow the [Stage 5 recheck and review ledger](multi-agent-workflow.md#stage-5-file-re-check--issue-fixer-agent) for current-build evidence. A clean image cannot establish source fidelity or natural dialogue; a neutral background cannot establish playback sync.
