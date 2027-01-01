# Bundled writing and voice skills

The [voice router](../references/target-voice.md) uses local native skills. Read all four on every editorial pass; apply language- and content-specific rules only where appropriate. Each directory retains the applicable source license and notices. The immutable source links below identify the reviewed versions, not a runtime download requirement.

| Skill | Location | Pinned upstream | Bundled files |
| --- | --- | --- | --- |
| Persian | `skills/persian/` | [Mojtaba-Alehosseini/persian-skill v1.1.0](https://github.com/Mojtaba-Alehosseini/persian-skill/tree/d7bab9cb741baa74e50c1aaba66d25b5c4280f79) (MIT) | Skill, license, adapted notice, original upstream notice, all prose references and local TSV term banks. |
| Persian Writing | `skills/persian-writing/` | [ali2000hos/persian-writing v2.1.1](https://github.com/ali2000hos/persian-writing/tree/b27f8ea70f9811bbab77e748d0e28f5bbfb3e0e9) (MIT; fonts separately OFL) | Skill, license, upstream third-party notices, all prose references, RTL rule and TSV banks. |
| Avoid AI Writing | `skills/avoid-ai-writing/` | [conorbronsdon/avoid-ai-writing v3.43.0](https://github.com/conorbronsdon/avoid-ai-writing/tree/4bb8904c437c0cdaa54c40e40f37c4860a93b674) (MIT) | Skill, license, notice, local pattern rulebook, local full-guide adaptation, detector categories and examples. |
| UX Writing | `skills/ux-writing/` | [batuhankarasakal/Skills, ux-writing](https://github.com/batuhankarasakal/Skills/tree/36b162c1db8272ccd529eab8fb6636c07c2740ba/skills/ux-writing) (MIT) | Local skill wrapper, original guide body, license, agent metadata and examples. |
| Humanizer | `skills/revayat-subtitle/voice/humanizer/` | [blader/humanizer](https://github.com/blader/humanizer) (`5.0.2`, MIT) | Skill, `references/full-guide.md`, and license. |
| Great Russian | `skills/revayat-subtitle/voice/great-russian/` | [frolin/great-russian-skill at c9ba866](https://github.com/frolin/great-russian-skill/tree/c9ba8661768927c21b7ba5608e63dce832c568b5) (MIT) | Skill, license, and references. |

[REQUIRED.txt](REQUIRED.txt) inventories the complete static editorial payload for the four native companions. Persian and Persian Writing's entry points, selected subtitle-relevant reference commands and local term data have Revayat adaptations; Avoid AI Writing's local rules and guide are adapted; UX Writing's guide body comes from the pinned source. Preserve the original upstream notices, including notices for material adapted by Persian Writing from other MIT projects. Fonts and external dictionaries mentioned by those notices are **not** redistributed in these four directories. No external dictionary, generic document-conversion tools, network cleanup service, upstream executable scripts, redundant universal/portable aggregations or extra fonts are required or bundled for subtitle translation.

Generic upstream script and document examples remain background reading, not executable Revayat instructions. Mechanical subtitle linting and lookup use the native Rust CLI. Do not download or run upstream helpers. For an ordinary installation the four companions are siblings of the main skill; for an explicit standalone destination they are copied beneath `voice/native/` to keep the bundle self-contained. Plugin installers ship all four at `skills/<name>/`.

Update the immutable source references, applicable notices, REQUIRED.txt, and packaging/voice policy tests together when a companion changes. Revayat's subtitle workflow and source fidelity take precedence over generic editing instructions.
