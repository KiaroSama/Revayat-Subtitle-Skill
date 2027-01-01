# Persian typography and rendering

Use this for every Persian editing pass and whenever an image shows direction,
punctuation, joining, font or layout problems.

## Logical order before display order

Store ordinary Unicode Persian in reading order. Do not reverse strings, sort
words by script, paste Arabic presentation forms, or apply a visual reshaper to
stored subtitle text. libass performs glyph shaping and visual ordering.

```text
Broken:   رو دیدم. OVA من دیروز
Correct:  من دیروز OVA رو دیدم.
```

Fix the sentence itself when the source was stored in visual order. A direction
mark cannot repair word order. The same applies to Latin names, acronyms, URLs,
dates, measurements and numbers; preserve a meaningful Latin literal.

Deliver logical order without hidden direction controls. **Never** emit
directional marks, embeddings, or isolates (`U+200E`, `U+200F`, `U+202A`–`U+202E`,
`U+2066`–`U+2069`) into `.ass` or `.srt` subtitle files; editors such as Subtitle
Edit can render them as `[RLI]`/`[PDI]` boxes or question marks. Keep the speaker
dash at the beginning and sentence punctuation at the logical end. Preserve ZWNJ
inside words, markup, drawing data and ASS escapes. Check the rendered result
with numbers and Latin names. A player can choose a different base direction for
Latin-leading lines. Use its paragraph controls instead of inserting invisible
characters. For timing-only sync, convert a separate copy to clean existing marks.
Sync itself preserves the source text.

For ordinary Persian ASS dialogue, libass can infer direction using
[Encoding=-1](https://github.com/libass/libass/wiki/Libass%27-ASS-Extensions#encoding-1).
Because Subtitle Edit 4.0.16 resets style `Encoding=-1` to `1` when editing
styles or vertical margins (`SsaStyle.ToRawAss`), emit per-dialogue `{\fe-1}`
alongside the `Encoding=-1` RTL style on converted Persian/RTL dialogue cues so
whole-text RTL ordering and punctuation survive editor roundtrips without hidden
bidi characters. VSFilter rejects this extension. Check the intended player,
particularly for mixed scripts and complex typesetting. SRT relies on player
settings.

## Punctuation and quotation scope

Read the raw logical string and the image. A period shown on the left of RTL
text may already be correctly stored at the end; move punctuation only when its
logical placement is wrong. Preserve meaningful ellipses, interruptions and
dialogue dashes.

Identify exactly which name or phrase each quote encloses before repairing
reversed, unmatched or duplicated quotes. `«نام»` and `«جمله»` suit Persian prose;
balanced `«!متن»` is repaired to `«متن!»` during `convert` and subtitle `lint`,
and malformed or unbalanced guillemets trigger `unbalanced_guillemets`. Whole-cue
subtitle `lint` also repairs LTR-editor remnants on Persian dialogue (leading `:`,
leading `!` moving to `؟!`, mid-line `؟ !کلمه` spanning `\N`, stray single
`.کلمه`, leading cutoff dashes `__`/`_`/`--`/`—`/`–` glued before Persian
letters, and missing space in `زن:۱۲`) while leaving spaced speaker dashes,
mid-sentence dashes, times (`۱۲:۳۰`, `12:30`),
ellipses (`...`), and positioned ASS signs untouched. During `convert`,
non-dialogue/positioned ASS signs stay verbatim and `\q2` cues are never
wrapped; LTR-authored dialogue cues (without `\u{202b}`, `\u{2067}`, `\u{200f}`,
or `{\fe-1}`) move leading `...`, fix `.جمله...` to `...جمله.`, and fix
`جمله؟...`/`جمله!...` to `...جمله؟`/`...جمله!` before wrapping, while
RTL-authored cues and symmetric `...متن...` stay untouched. Because real
fansubs often mix LTR and RTL authoring inside the same file, always audit
every ellipsis (`...`), `!`, `؟`, and `.` cue dialogue-by-dialogue with
`PREV -> CURR -> NEXT` story continuity before final delivery.

Keep conversational spoken glued Persian verbs without ZWNJ (`میشه`, `میده`,
`میگه`, `میدم`, `میگی`, `میخواد`, `میتونه`, `میکنه`, `میره`, `میوفته`,
`میندازه`, `نمیومد`, etc.). Insert ZWNJ only for separated `می ` / `نمی `,
plural `‌ها`, superlatives `‌ترین`, silent-`ه` clitics (`خانه‌ام`, `همه‌شون`,
`خانواده‌ام`), vowel-final `ی` clitics (`سی‌ام`, `کی‌ام`, `قبلی‌ام`), and
formal prose. Both `convert` and subtitle `lint --fix` normalize:

- Consonant or voiced-`ه` + ZWNJ + `ای` -> attached `ی` (`پشتیبان‌ای` ->
  `پشتیبانی`, `جیش‌ای` -> `جیشی`, `راه‌‌ای` -> `راهی`; preserve `خانه‌ای`,
  `دیگه‌ای`, `بازی‌ای`, `عوضی‌ای`).
- Non-silent-`ه` / voiced-`ه` ZWNJ and space clitics (`ممنون‌اَم` -> `ممنونم`,
  `بودم اش`/`بودم‌اش` -> `بودمش`, `همراه اش`/`همراه‌اش` -> `همراهش`,
  `تَه‌اش` -> `تَهش`, `دوغ‌شون` -> `دوغشون`).
- Trailing damma `ُ`: ` و ` for fixed binomes (`چرتُ پرت`, `حلُ فصل`,
  `زرتُ`, `قرضُ`) and conjugated verbs (`نرسیدمُ`, `کردمُ`, `دادمُ`, `شدنُ`,
  `می‌رمُ`), ` رو` after silent-`ه`/`ا`/`ی`, and attached `و` otherwise
  (`دوغ‌شونُ` -> `دوغشونو`, `منُ` -> `منو`, `خودتُ` -> `خودتو`, `فکرشُ` ->
  `فکرشو`).
- Hyphenated Japanese honorifics (`ساتو سان` -> `ساتو-سان`, `آنجی ساما` ->
  `آنجی-ساما`, `لیون سان` -> `لیون-سان`, `اونی‌چان` -> `اونی-چان`,
  `ماریه دونو` -> `ماریه-دونو`, `قدیس‌ساما` -> `قدیس-ساما`, `اونه‌ساما` ->
  `اونه-ساما`).
- Spoken `انقدر`/`اِنقدر`/`این‌قدر`/`اینقدر` -> `انقد` and
  `اونقدر`/`اون‌قدر` -> `اونقد`.
ASCII quotes can remain in code, literal citations or English. Do not replace
inch marks or quotes in style syntax. Check parentheses and brackets with bidi
mirroring in mind.

Normalize Arabic ي/ك to Persian ی/ک in Persian prose when appropriate; use ZWNJ
consistently without changing names or valid colloquial forms. Never run a global
alphabet/punctuation replacement over commands, timestamps, vector paths or fonts.

Before a typography pass, identify protected spans: locked glossary spellings,
Latin names, URLs, version numbers, quantities, ASS overrides and drawing payloads.
Change only the readable Persian prose. Compare polarity, numbers, units and speaker
register against the original after the pass; a typographic fix must preserve them.
Reapplying the same correction must leave the text unchanged. A second changing
pass signals an unstable rule that needs review before building.

This adapts the protected-token and idempotence checks in the MIT-licensed
[Persian skill](https://github.com/Mojtaba-Alehosseini/persian-skill/blob/4264f6ef03f7568bc15b14287a3db09bc815fc31/SKILL.md)
to subtitle structure; its linter and automatic numeral/unit conversions are not
part of this workflow. Source evidence and the approved glossary decide meaning.

## Bold and italic emphasis

Keep intentional source emphasis on the corresponding Persian words. In ASS,
use complete overrides such as `{\i1}...{\i0}` and `{\b1}...{\b0}`. Close every
override block and restore the previous style at the end of the emphasized span.
In SRT, keep `<i>...</i>` and `<b>...</b>` balanced and correctly nested. Flag any
emphasis the target format or player cannot retain; never strip it silently.

## ASS styles and fonts

Default Persian dialogue uses bundled `B Koodak` (`assets/fonts/BKOODB.TTF`),
calibrated from the rendered `852x480` reference so `480p`, `720p`, and `1080p`
scripts produce matching pixels on `1920x1080` video:

| Script `PlayResY` | `Fontsize` | `Outline` / `Shadow` (`SBS: yes`) | `MarginV` | `Bold` | Flashback `OutlineColour` |
| --- | ---: | ---: | ---: | ---: | --- |
| `480` | `50` | `1` | `5` | `0` | `&H00FF7758` (`#5877FF`) |
| `720` | `75` | `1.5` | `8` | `0` | `&H00FF7758` (`#5877FF`) |
| `1080` | `112` | `2.25` | `10` | `0` | `&H00FF7758` (`#5877FF`) |

When `ScaledBorderAndShadow: no`, outline and shadow stay unscaled at `2.25`.
`MarginV` is always clamped to `5..=10`. Flashback dialogue styles use
`OutlineColour=&H00FF7758` and `BackColour=&H00000000`. All referenced Persian
dialogue styles share these calibrated values while preserving `Italic=-1`,
`Alignment=8` on `*_top`, custom encodings, and non-dialogue sign/title styles.
Embedded `[Fonts]` and `[Graphics]` sections are stripped by default unless
`--keep-embedded-fonts` is passed.

Preserve positioning, animation, shadows and drawing data. Translate the readable
text around those controls. If a Persian glyph is missing or its fallback is
wrong, select a suitable font for that readable text and record `structure_note`.
Leave a decorative symbol font alone.

Inherited nonzero `\fsp` tracking can break Arabic joining and visual order even
with a suitable font and complex shaping. When the image demonstrates this, test
`\fsp0` on the affected readable text and record the structural edit.

If mixed text still reorders whole groups across inline style changes, test
libass's `\fe-1` whole-text layout for that cue. VSFilter does not support
this extension: disclose that limitation or adapt the typesetting
for the requested player. Do not apply it to every sign without inspection.

## Physical inspection

Render every output episode with FFmpeg/libass. Open every generated PNG and
inspect joined letters, logical reading order, English spans, numbers, quotes,
punctuation, missing glyphs, clipping, overlap, effects and font fallback. Use more
samples or an actual clip when motion or contrast remains unclear.

Neutral-background images establish presentation only. Matching-video images
also show scene contrast, but neither alone certifies audiovisual synchronization.
Generating images is not the same as looking at them. A missing viewer or renderer
leaves visual QA incomplete. [workflow.md](workflow.md) defines the review records.

## Default ASS font, outline, line wrapping and punctuation anchoring

The only bundled subtitle font is `B Koodak` (`assets/fonts/BKOODB.TTF`).
FFmpeg/libass loads it through `fontsdir`. The default size is `110`, the black
outline and shadow are both `2`, and the left, right, and vertical margins are
all `10`. The Default style is non-bold unless the source ASS Default is bold
or the user overrides it. Preserve inline emphasis.

To keep terminal punctuation on its own line in libass and players such as VLC,
mpv and PotPlayer, the text pipeline balances lines over 42 visible characters
with explicit `\N` breaks. It does not split override blocks or ZWNJ compounds.
Wraps keep detached terminal punctuation with the preceding text. Tag-aware ZWNJ enforcement
normalizes `می‌`/`نمی‌`, `‌ها`/`‌های`, `‌تر`/`‌ترین`, and heh-final enclitics without
altering tags or Latin spans.
