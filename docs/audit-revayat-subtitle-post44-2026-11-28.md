# Revayat Subtitle post-integration recheck

Date: 2026-11-28. Audited main:
`c187b6174d35d505cc1290ec4c4360f234a9675f`, tree
`99d41d546287ab7fe40351d0e8708f0ed0814d37`.

## Scope and result

PR #44 was merged by the owner at 14:11:51 UTC. Comparing its tested head
`d5a8896338cc7f20937f1f975765362f80f85589` with audited main shows unchanged
runtime source, workspace-root manifests/lockfile, tests, toolchain and workflows.
The follow-up removes the redundant member lockfile and updates documentation.

**No new reproducible runtime defect was confirmed in this finite pass.**
The same-phrase late recovery and recovered-onset repairs remain integrated.
The new finding below concerns release-verification wording, not a broken
signature or a missing runtime correction. It does not justify changing timing
thresholds, recipe versions, signing behavior, published refs or old fixes.

## D44-01: distinguish release signatures from Git tag signatures

Priority: P3. The integration note called the release's 16 assets signed and
called `v2.0.0..v3.0.5` signed tags. That conflates different objects and could
make a reviewer expect `git verify-tag` to authenticate these release tags.

The seven published tag refs were inspected:

- `v3.0.0` points directly to a commit and is a lightweight tag.
- `v2.0.0` and `v3.0.1` through `v3.0.5` are six annotated, unsigned tags.
  Each `git verify-tag --raw TAG` returns `error: no signature found`.
- GitHub independently reports `verified: false`, `reason: unsigned` for
  [v3.0.5 tag object 011a5608422f732c18590c5a7a0512783b1e599c](https://api.github.com/repos/KiaroSama/Revayat-Subtitle-Skill/git/tags/011a5608422f732c18590c5a7a0512783b1e599c).

[Release v3.0.5](https://github.com/KiaroSama/Revayat-Subtitle-Skill/releases/tag/v3.0.5)
was published at 11:46:00 UTC from `8293a4f6d04d2760f1815b94f7430aed91d29381`.
Its 16 assets are eight binaries, `SHA256SUMS.txt`, five detached `.sig` files,
one public Ed25519 key and one public code-signing certificate. Signatures and
verification keys are not additional signed executables or Git tag signatures.

Actual release validation in this recheck:

- All 16 downloaded files match GitHub's reported size and SHA-256 digest.
- All eight binaries match the authenticated checksum manifest.
- All five Ed25519 signatures verify with the repository's public key: the
  checksum manifest and the four Linux binaries.
- The certificate bytes match the committed certificate. The release PEM key
  uses CRLF while the Linux checkout uses LF; parsed DER is identical, with
  SHA-256 `3fd1e89ee4a3a3fa3bc5839e329846a2417d507b41d6f6da4e2cef4f6acf1860`.
  An initial byte-only PEM comparison was an oracle error, not a product defect.
- [Hosted signing job 140967840463](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/46140640577/job/140967840463)
  passed Windows Authenticode/tamper checks and created an attestation for eight
  subjects. This is hosted evidence; no independent local Windows trust or
  attestation verification is claimed.

The fix states the actual asset composition and calls the refs release tags.
It preserves their identities and the recorded integration disposition. Future
release verification should follow [the signing guide](signing/README.md), with
Git tag signing treated as a separate requirement if the owner adopts it.
Acceptance is accurate wording and matching object/asset evidence; permanent
tests that merely assert a sentence are unnecessary.

PR #44's fixes are newer than this release and correctly remain under
`Unreleased`. Neither the release badge nor a package's source version proves
that those newer fixes are in the published v3.0.5 binaries.

## Fresh current-main gates

Local optimized build, formatting and Clippy with warnings denied passed.
The full locked workspace suite passed with required FFmpeg/libass:
**1298 passed, zero failed/ignored, 68 test-result sections**. Local dev/test
debug information was disabled to fit the scratch disk; no tests were skipped.

[Current-main CI 46153406633](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/46153406633)
checked out `c187b6174d35d505cc1290ec4c4360f234a9675f` itself on all four hosts.
Totals below were summed from the complete downloaded logs.

| Native target | Passed | Failed | Ignored | Job |
| --- | ---: | ---: | ---: | --- |
| Linux x64 | 1298 | 0 | 0 | [141004725197](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/46153406633/job/141004725197) |
| Linux ARM64 | 1298 | 0 | 0 | [141004725245](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/46153406633/job/141004725245) |
| Windows x64 | 1266 | 0 | 0 | [141004725146](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/46153406633/job/141004725146) |
| Windows ARM64 | 1266 | 0 | 0 | [141004725166](https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/runs/46153406633/job/141004725166) |

Every log has 68 test-result sections, including all seven covered-drift and five
recovered-onset tests. Measured/filtered-out counts are zero. All 11 current-main
checks succeeded, including `CI required`, CodeQL and Gitleaks, on first attempts.
Windows ARM64 uses native ARM64 Rust and verified x64 FFmpeg under emulation.
The documentation PR must carry its own final-head checks; these main results
are not substituted for them. See that PR's final verification receipt.

## Additional practical contracts

| Fresh public-command scope | Executions | Result |
| --- | ---: | --- |
| Audio timing/option/format/backend matrix | 96 | Successful; byte-identical outputs and normalized reports across standalone, in-process and supervised modes |
| Invalid audio/configuration/subtitle inputs | 42 | Correct refusals; source preserved and output/report unpublished |
| Prepare/build/render/QA/package/status/conversion/import | 25 | 11 successes, two pending-status results and 12 protective refusals |
| CLI help/doctor and installation planning/refusals | 39 | All expected outcomes; no dry-run destination/recovery writes |

These **202 executions** are scenarios, not new unique Rust test definitions.
The earlier 36-case and 132-case timing matrices remain prior evidence and were
not relabeled as fresh runs. Frozen optimized binaries used in the independent
scenarios have identical runtime source to current main; fresh source gates
and exact-main hosted execution were verified separately.

Audio cases include zero/short/joined/equal-start/overlap groups, off-grid and
maximum permitted movement limits, disabled movement, FPS search and finite
split penalties. Invalid bounds, nonfinite numbers, malformed subtitles and
out-of-range WAV rates are refused across all three modes.

The authored public delivery generated three real FFmpeg/libass PNGs. Each was
opened before review notes; QA then passed and the ZIP contained exactly
`Sub/S01E01.ass` with the edition's bytes. Changed images/receipts, existing
destinations, stale editions, unrendered new editions and an unsafe ZIP member
were correctly refused. Original/imported source and every old-edition file
remained unchanged. `sync_verified` stayed false. Recipes remain `20/17`.

Installation planning exercised all nine host names, deduplicated project
targets, custom/plugin destinations and invalid/protected/link/file paths.
Full workspace tests separately execute actual installation transactions,
interruption recovery, account locking and preservation controls.

## Closure and limits

About already describes the Rust implementation; all 20 topic slots are used,
including `rust`. Dynamic tag and release badges remain separate and correct.
Dependabot and SHA-pinned workflows have no new demonstrated gap. The redundant
lockfile removal is valid: Cargo uses the workspace-root lockfile.

No runtime repair, recipe bump, dependency churn or further exploratory loop is
warranted by these passing cases. Optional diagnostics, licensed speech
benchmarks and GPU profiling remain explicit optional decisions. Mechanical
timing/render checks do not establish ideal semantic placement for arbitrary
media, and authored fixtures are not a full translated production delivery.

The auditor publishes a documentation correction PR only, leaving merge/close
and any owner-authorized history maintenance to the follow-up workflow.

## Primary references

- [Git tag verification](https://git-scm.com/docs/git-verify-tag).
- [GitHub tag objects and verification reasons](https://docs.github.com/en/rest/git/tags).
- [Cargo workspace/root-lock semantics](https://doc.rust-lang.org/cargo/reference/workspaces.html).
- [Spec Kit's configured process chain](https://github.github.com/spec-kit/reference/agentic-sdd.html).
- [Merged PR #44 and its original acceptance evidence](https://github.com/KiaroSama/Revayat-Subtitle-Skill/pull/44).
