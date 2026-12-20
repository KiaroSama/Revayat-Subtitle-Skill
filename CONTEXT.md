# Revayat Subtitle

A subtitle edition for one anime series, using consistent wording across seasons in the chosen language. Persian is the default.

**Target language**: The language requested for the subtitle edition. It is independent of the source and conversation languages.

**Voice guide**: An editorial reference for natural wording in the target language. It does not override cue meaning, timing or presentation.

**Series**: The anime identity shared by its seasons and OVAs. A sequel retains its
established names; a different anime gets a separate glossary.

**Episode**: One regular episode or OVA, identified by season and number.

**Candidate**: One source subtitle release for an episode. Candidates may differ
in translation, timing, signs, effects, completeness, and format.

**Base**: The candidate whose timing and presentation anchor the episode's output.
ASS is preferred when available and usable.

**Cue**: One timed subtitle event, which may contain speech, readable signs,
lyrics, decorative effects, or credits.

**Read order**: The incoming sequence of ASS events, which affects same-layer
composition. Overlapping effective intervals retain that sequence, including
transitive groups; independent groups need not retain one global time order.

**Glossary**: Researched names, places, honorifics, and recurring terms with
locked target spellings and source links.

**Review**: A decision about every cue, including the candidates not selected.

**Edition**: Exactly one subtitle file per episode, delivered inside `Sub/` in a ZIP.

**Reviewed input**: Source identities, editorial decisions and the locked glossary.
Its identity is distinct from the generation recipe used to build an edition.

**Cue provenance**: Source/cue origin, emitted index and original, reviewed and
effective timestamps. ASS conversion floors to 10 ms and refuses collapsed duration.

**Render evidence**: A versioned receipt binding the edition, sampler, renderer,
provided fonts, background and unique images to their sample times and cue IDs.
Editable inspection notes do not redefine that receipt.

**Sync receipt**: An optional versioned JSON record at `sync/<episode_id>.json`
inside the edition. The primary CLI records measurements and input and output SHA-256 digests.
Delivery requires only version 1 and a matching output digest for each supplied receipt. A receipt is stale if its output digest
no longer matches the edition's subtitle. It does not replace playback review.

**Parallel editorial assignment**: A user-consented, disjoint episode or cue range
with immutable source context, glossary revision and separate result/activity log.
The coordinator integrates every cue and owns the final consistency and visual review.

**Story continuity record**: The coordinator's `<work>/story.md`, with scene and
relationship notes that explain register and forms of address. Workers receive
read-only copies. The [Persian review guide](skills/revayat-subtitle/references/persian-review.md)
uses this context for its fidelity pass and its separate spoken-language pass.

**Review ledger**: `<work>/review-ledger.tsv`, the Stage 5 recheck and independent
re-review verdicts for current cue and frame evidence. It records defects by ID
and does not replace the CLI's render records or QA checks.

**Editorial proposal**: A separate worker result bound to exact assignment, source
and raw glossary revisions. Mechanical validation does not import or approve it.

**Resume status**: A read-only report of valid pending/current/stale workspace and
edition evidence, not proof of translation comprehension or visual inspection.

**Installation transaction**: A same-account OS-owned, journaled set of complete
allowlisted replacements with explicit recovery to previous trees or absence;
ambiguous/foreign state is preserved, and committed work is not an interrupted uninstall.
