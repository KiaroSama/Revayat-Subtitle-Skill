# Bundled writing and voice skills

The [voice router](../references/target-voice.md) uses these MIT-licensed native skills shipped directly inside this repository (zero external runtime dependency, zero bundled `.py`/`.js`/`.sh`/`.ps1` scripts — mechanical Persian linting and lookup run through the pure-Rust `revayat-subtitle` CLI). Each skill directory retains its own `LICENSE`, and `skills/persian` also retains its upstream `NOTICE`.

| Skill | Location | Pinned upstream | Bundled files |
| --- | --- | --- | --- |
| Persian | `skills/persian/` | [Mojtaba-Alehosseini/persian-skill](https://github.com/Mojtaba-Alehosseini/persian-skill) (`1.1.0`, MIT) | Skill, license, notice, references, and `scripts/data/{glossary,idioms}.tsv`. |
| Persian Writing | `skills/persian-writing/` | `persian-writing` (`2.1.1`, MIT) | Skill, license, references, and `scripts/data/{glossary,idioms}.tsv`. |
| Avoid AI Writing | `skills/avoid-ai-writing/` | [conorbronsdon/avoid-ai-writing](https://github.com/conorbronsdon/avoid-ai-writing) (`3.43.0`, MIT) | Skill, license, `references/`, `detector/CATEGORIES.md`, and `examples/`. |
| UX Writing | `skills/ux-writing/` | [batuhankarasakal/Skills](https://github.com/batuhankarasakal/Skills) (`ux-writing`, MIT) | Skill, license, `agents/openai.yaml`, `references/full-guide.md`, and `examples/`. |
| Humanizer | `skills/revayat-subtitle/voice/humanizer/` | [blader/humanizer](https://github.com/blader/humanizer) (`5.0.2`, MIT) | Skill, `references/full-guide.md`, and license. |
| Great Russian | `skills/revayat-subtitle/voice/great-russian/` | [frolin/great-russian-skill at c9ba866](https://github.com/frolin/great-russian-skill/tree/c9ba8661768927c21b7ba5608e63dce832c568b5) (MIT) | Skill, license, and references. |

Update this table, all plugin manifests, and the Rust installer allowlist together whenever a bundled skill changes. Revayat's subtitle workflow takes precedence over generic editing instructions.
