#![forbid(unsafe_code)]

use anyhow::Result;
use policy::{root, text};
use std::collections::BTreeSet;

#[path = "support/policy.rs"]
mod policy;

const SKILL: &str = "skills/revayat-subtitle";
const WORKFLOW: &str = "skills/revayat-subtitle/references/multi-agent-workflow.md";
const STAGES: &[&str] = &[
    "Initial Translation",
    "Typesetting & Layout",
    "Editorial Review",
    "Translation Applier & Edition Builder",
    "File Re-Check & Issue Fixer",
    "Final Review & Delivery",
];
const MATRIX: &[(&str, &str)] = &[
    ("ubuntu-24.04", "x86_64-unknown-linux-gnu"),
    ("ubuntu-24.04-arm", "aarch64-unknown-linux-gnu"),
    ("windows-2025", "x86_64-pc-windows-msvc"),
    ("windows-11-arm", "aarch64-pc-windows-msvc"),
];

fn workflow(name: &str) -> Result<String> {
    text(&format!(".github/workflows/{name}.yml"))
}

fn stages(path: &str) -> Result<()> {
    let data = text(path)?.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut rest = data.as_str();
    for stage in STAGES {
        rest = rest
            .split_once(stage)
            .unwrap_or_else(|| panic!("missing or misordered {stage} in {path}"))
            .1;
    }
    Ok(())
}

#[test]
fn skill_lists_stages_in_order() -> Result<()> {
    stages("skills/revayat-subtitle/SKILL.md")
}
#[test]
fn workflow_reference_lists_stages_in_order() -> Result<()> {
    stages("skills/revayat-subtitle/references/workflow.md")
}
#[test]
fn translation_command_lists_stages_in_order() -> Result<()> {
    stages("commands/translate-subtitles.md")
}
#[test]
fn agent_reference_lists_stages_in_order() -> Result<()> {
    stages(WORKFLOW)
}

#[test]
fn every_stage_has_a_copy_ready_role_prompt() -> Result<()> {
    let workflow = text(WORKFLOW)?;
    let body = workflow
        .split_once("## Copy-ready prompts")
        .expect("copyable prompts")
        .1;
    let sections: Vec<_> = body.split("### Stage ").skip(1).collect();
    assert_eq!(sections.len(), STAGES.len());
    for (i, (section, stage)) in sections.iter().zip(STAGES).enumerate() {
        assert!(section.starts_with(&format!("{}: {stage} Agent", i + 1)));
        let prompt = section
            .split_once("```text")
            .and_then(|(_, body)| body.split_once("```"))
            .expect("fenced role prompt")
            .0;
        assert!(
            prompt.contains(&format!("You are the {stage} Agent")) && prompt.contains("{{EPISODE")
        );
        assert!(
            prompt.contains("{{ACTIVITY_LOG}}"),
            "missing activity log in stage {}",
            i + 1
        );
    }
    Ok(())
}

#[test]
fn editor_prompt_preserves_logical_punctuation_without_hidden_controls() -> Result<()> {
    let workflow = text(WORKFLOW)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(workflow.contains("logical order without hidden direction controls"));
    assert!(!workflow.contains("put RLM"));
    Ok(())
}

#[test]
fn review_prompts_require_bold_italic_preservation_and_no_untranslated_cues() -> Result<()> {
    let data = text(WORKFLOW)?;
    for section in data
        .split("### Stage ")
        .filter(|s| s.starts_with(['3', '6']))
    {
        assert!(section.contains("zero untranslated cues"));
        assert!(section.contains("bold/italic"));
    }
    assert_eq!(data.matches("zero untranslated cues").count(), 3);
    Ok(())
}

#[test]
fn workflow_keeps_bundled_b_koodak_font() -> Result<()> {
    assert!(text(WORKFLOW)?.contains("B Koodak (assets/fonts/BKOODB.TTF)"));
    assert!(root().join(SKILL).join("assets/fonts/BKOODB.TTF").is_file());
    Ok(())
}

#[test]
fn editorial_review_requires_canon_source_checks_before_delivery() -> Result<()> {
    let docs = text(WORKFLOW)?;
    assert!(docs.contains("online canon sources from stage 3"));
    assert!(docs.contains("proper nouns, titles, franchise lore"));
    for stage in [1, 3] {
        let section = docs
            .split(&format!("### Stage {stage}:"))
            .nth(1)
            .expect("agent stage");
        assert!(
            section
                .split("### Stage ")
                .next()
                .expect("stage body")
                .contains("revayat-subtitle lookup --json"),
            "missing terminology lookup in stage {stage}"
        );
    }
    Ok(())
}

#[test]
fn every_editorial_role_loads_the_local_four_guide_gate() -> Result<()> {
    let workflow = text(WORKFLOW)?;
    let body = workflow.split_once("## Copy-ready prompts").unwrap().1;
    let sections = body.split("### Stage ").skip(1).collect::<Vec<_>>();
    assert_eq!(sections.len(), STAGES.len());
    for section in sections {
        let prompt = section
            .split_once("```text")
            .and_then(|(_, body)| body.split_once("```"))
            .expect("role prompt")
            .0;
        for marker in [
            "Load all four bundled writing guides",
            "persian, persian-writing, avoid-ai-writing, ux-writing",
            "target-voice.md",
            "local material leaves this editorial handoff pending",
            "{{ACTIVITY_LOG}}",
        ] {
            assert!(prompt.contains(marker), "missing voice gate: {marker}");
        }
    }
    let router = text("skills/revayat-subtitle/references/target-voice.md")?;
    for name in ["persian", "persian-writing", "avoid-ai-writing", "ux-writing"] {
        assert!(router.contains(&format!("../../{name}/SKILL.md")));
        assert!(router.contains(&format!("voice/native/{name}/SKILL.md")));
    }
    assert!(router.contains("English-calibrated"));
    assert!(router.contains("do not rewrite ordinary dialogue or lyrics"));
    Ok(())
}

#[test]
fn voice_reference_and_bundled_humanizer_agree_at_v5() -> Result<()> {
    assert!(text(WORKFLOW)?.contains("voice/humanizer/SKILL.md (v5.0.2)"));
    assert!(
        text("skills/revayat-subtitle/voice/humanizer/SKILL.md")?.contains("version: \"5.0.2\"")
    );
    Ok(())
}

#[test]
fn main_skill_links_to_the_imported_ffmpeg_instructions() -> Result<()> {
    assert!(text("skills/revayat-subtitle/SKILL.md")?.contains("(ffmpeg/SKILL.md)"));
    let imported = text("skills/revayat-subtitle/ffmpeg/SKILL.md")?;
    assert!(
        imported.starts_with("---\nname: ffmpeg\n")
            || imported.starts_with("---\r\nname: ffmpeg\r\n")
    );
    assert!(
        imported.contains("revayat-subtitle sync")
            && imported.contains("references/sync-and-probing.md")
    );
    Ok(())
}

fn field<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    let line = line.trim().trim_start_matches("- ");
    let value = line.strip_prefix(field)?.strip_prefix(':')?;
    Some(value.split(" #").next()?.trim().trim_matches(['\'', '"']))
}

fn supported_matrix(path: &str) -> Result<()> {
    let data = workflow(path)?;
    let mut seen = Vec::new();
    let mut runner = None;
    for line in data.lines() {
        if let Some(found) = field(line, "runner") {
            runner = Some(found);
        }
        if let Some(target) = field(line, "target") {
            seen.push((runner.take().expect("runner before target"), target));
        }
        if let Some(run) = field(line, "runs-on") {
            assert!(
                run == "${{ matrix.runner }}" || MATRIX.iter().any(|(runner, _)| *runner == run),
                "unsupported runner {run} in {path}"
            );
        }
    }
    assert_eq!(seen.len(), MATRIX.len());
    assert_eq!(
        seen.into_iter().collect::<BTreeSet<_>>(),
        MATRIX.iter().copied().collect()
    );
    let lower = data.to_ascii_lowercase();
    for forbidden in [
        "macos",
        "apple-darwin",
        "i686",
        "i586",
        "armv7",
        "win-x86",
        "win32",
        "setup-python",
        "pytest",
        "python ",
        "python3 ",
    ] {
        assert!(!lower.contains(forbidden), "{path} contains {forbidden}");
    }
    Ok(())
}

#[test]
fn ci_only_builds_the_four_supported_rust_targets() -> Result<()> {
    supported_matrix("ci")
}

#[test]
fn ci_executes_tests_and_provisions_media_on_every_supported_host() -> Result<()> {
    let ci = workflow("ci")?;
    let step = ci
        .split_once("- name: Test Rust workspace with FFmpeg and libass\n")
        .expect("Rust workspace test step")
        .1;
    let mut step = step.lines().take_while(|line| line.starts_with("        "));
    assert!(
        !step
            .clone()
            .any(|line| line.trim_start().starts_with("if:"))
    );
    assert!(step.any(|line| line.trim() == "cargo test --workspace --locked --no-fail-fast"));
    assert!(
        !ci.lines()
            .any(|line| line.trim_start().starts_with("test:"))
    );
    assert!(ci.contains("if: runner.os == 'Linux'"));
    assert!(ci.contains("if: runner.os == 'Windows'"));
    assert!(ci.contains("REVAYAT_REQUIRE_FFMPEG: '1'"));
    Ok(())
}
#[test]
fn release_only_builds_the_four_supported_rust_targets() -> Result<()> {
    supported_matrix("release")
}

fn pinned(name: &str) -> Result<()> {
    let data = workflow(name)?;
    let actions: Vec<_> = data
        .lines()
        .filter_map(|line| field(line, "uses"))
        .collect();
    assert!(!actions.is_empty(), "{name} has no action references");
    for action in actions {
        if action.starts_with("./") {
            assert!(root().join(action).is_file());
            continue;
        }
        let (_, pin) = action
            .rsplit_once('@')
            .unwrap_or_else(|| panic!("missing SHA for {action}"));
        assert!(
            pin.len() == 40 && pin.bytes().all(|b| b.is_ascii_hexdigit()),
            "unpinned action: {action}"
        );
    }
    Ok(())
}

#[test]
fn ci_actions_are_pinned() -> Result<()> {
    pinned("ci")
}
#[test]
fn release_actions_are_pinned() -> Result<()> {
    pinned("release")
}
#[test]
fn codeql_actions_are_pinned() -> Result<()> {
    pinned("codeql")
}

#[test]
fn ci_enforces_hosted_coverage_and_manual_dispatch_without_path_filters() -> Result<()> {
    let ci = workflow("ci")?;
    let triggers = ci
        .split_once("\non:")
        .expect("event triggers")
        .1
        .split_once("\npermissions:")
        .expect("permissions")
        .0;
    for event in ["workflow_dispatch", "workflow_call"] {
        assert!(
            triggers.lines().any(|line| line == format!("  {event}:")),
            "missing {event}"
        );
    }
    assert!(!triggers.contains("  push:"));
    assert!(ci.contains("if [[ $RUNNER_OS != Linux || $RUNNER_ARCH != X64 ]]; then"));
    assert!(ci.contains("100 * covered <= 85 * total"));
    assert!(ci.contains("cargo llvm-cov --workspace --locked"));
    assert!(workflow("gitleaks")?.contains("\n  push:\n  pull_request:"));
    for forbidden in ["paths:", "paths-ignore:", "pull_request_target:"] {
        assert!(!triggers.contains(forbidden));
    }
    assert!(ci.contains("uses: ./.github/workflows/workflow-lint.yml"));
    assert!(ci.contains("persist-credentials: false"));
    Ok(())
}

#[test]
fn workflow_lint_cannot_run_with_pr_target_privileges() -> Result<()> {
    let data = workflow("workflow-lint")?;
    assert!(data.contains("workflow_call:"));
    assert!(data.contains("persist-credentials: false"));
    assert!(!data.contains("pull_request_target:"));
    pinned("workflow-lint")
}

#[test]
fn release_validation_is_scoped_to_its_run() -> Result<()> {
    assert!(workflow("ci")?.contains("inputs.validation_id || ''"));
    let release = workflow("release")?;
    for token in [
        "validation_id: ${{ github.run_id }}",
        "  secret_scan:\n    permissions:\n      contents: read\n    uses: ./.github/workflows/gitleaks.yml",
        "  build:\n    name: Build release (${{ matrix.name }})\n    needs: [validate, secret_scan]",
        "  sign_and_publish:\n    name: Sign and publish release\n    needs: [build, secret_scan]",
        "cancel-in-progress: false",
    ] {
        assert!(release.contains(token), "missing release control: {token}");
    }
    let scan = workflow("gitleaks")?;
    assert!(scan.contains("\n  workflow_call:"));
    assert!(scan.contains("workflow_dispatch|workflow_call)\n              log_opts+=' --all'"));
    Ok(())
}

#[test]
fn release_binds_tag_to_workspace_plugins_and_one_binary_per_target() -> Result<()> {
    let release = workflow("release")?;
    assert!(!release.contains("--bin subsync"));
    assert!(!release.contains("release-assets/subsync-"));
    for required in [
        "release_version=\"${TAG#v}\"",
        "refs/tags/$TAG",
        "docs/brand/Logo.png",
        "cargo metadata --no-deps --locked --format-version 1",
        "all(.[]; .version == $version)",
        "'.version == $version' \"$manifest\"",
        "\"$binary\" --version",
        "git ls-files -- ':(glob)**/marketplace.json'",
        "if has(\"version\") then .version == $version else true end",
        ".plugins | type == \"array\" and length > 0 and all(.[]; .version == $version)",
    ] {
        assert!(
            release.contains(required),
            "missing version gate: {required}"
        );
    }
    Ok(())
}

#[test]
fn codeql_covers_rust_and_actions_and_shares_a_dependabot_pin_group() -> Result<()> {
    let codeql = workflow("codeql")?;
    assert!(
        codeql.contains("language: [rust, actions]")
            && codeql.contains("languages: ${{ matrix.language }}")
    );
    let pin = |action| {
        codeql
            .lines()
            .filter_map(|line| field(line, "uses"))
            .find_map(|line| line.strip_prefix(action))
    };
    let init = pin("github/codeql-action/init@").expect("init pin");
    assert_eq!(pin("github/codeql-action/analyze@"), Some(init));
    assert!(text(".github/dependabot.yml")?.contains("'github/codeql-action/*'"));
    Ok(())
}

fn badges(path: &str) -> Result<()> {
    let contents = text(path)?;
    let first = contents
        .lines()
        .filter(|line| line.starts_with("[!["))
        .take(3);
    let mut names = Vec::new();
    for line in first {
        let (_, rest) = line
            .split_once("](https://kiarosama.github.io/Revayat-Subtitle-Skill/")
            .expect("Pages badge");
        let (name, target) = rest.split_once(")](").expect("badge link");
        let workflow = if name == "gitleaks.svg" {
            "gitleaks"
        } else {
            "ci"
        };
        assert_eq!(
            target,
            format!(
                "https://github.com/KiaroSama/Revayat-Subtitle-Skill/actions/workflows/{workflow}.yml)"
            )
        );
        names.push(name);
    }
    assert_eq!(names, ["ci.svg", "coverage.svg", "gitleaks.svg"]);
    pinned("badges")?;
    let urls: Vec<_> = contents
        .lines()
        .filter_map(|line| line.split_once("(https://img.shields.io/").map(|(_, s)| s))
        .collect();
    assert!(
        (12..=16).contains(&(urls.len() + names.len())),
        "{path}: {} badges",
        urls.len()
    );
    let mut colors = BTreeSet::new();
    for badge in &urls {
        let (url, link) = badge.split_once(")](").expect("badge destination");
        assert!(!link.trim_end_matches(')').is_empty());
        // The donation badge has a fixed URL in the publishing policy.
        assert!(url.contains("style=flat-square") || url == "badge/Support-donations-d04a9a");
        let color = url
            .split_once("color=")
            .map(|(_, s)| s.split('&').next().unwrap_or(s))
            .or_else(|| url.split('?').next()?.rsplit_once('-').map(|(_, c)| c))
            .expect("hex color");
        assert!(color.len() == 6 && color.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(
            colors.insert(color.to_ascii_lowercase()),
            "duplicate badge color {color}"
        );
    }
    assert!(urls.iter().any(|url| url.contains("/Rust-1.101.0-8b5cf6")));
    assert!(
        urls.iter()
            .any(|url| url.contains("/Platform-") && url.contains("0891b2"))
    );
    assert!(
        urls.iter()
            .any(|url| url.contains("repo-size/") && url.contains("ca8a04"))
    );
    assert_eq!(
        urls.last(),
        Some(&"badge/Support-donations-d04a9a)](#donate)")
    );
    Ok(())
}

#[test]
fn english_readme_badges_are_distinct_and_synchronized() -> Result<()> {
    badges("README.md")
}
#[test]
fn persian_readme_badges_are_distinct_and_synchronized() -> Result<()> {
    let readme = text("README.fa.md")?;
    assert!(readme.contains("<a id=\"releases-and-tags\"></a>\n\n## "));
    assert!(readme.lines().any(|line| {
        line.contains("/github/v/tag/") && line.ends_with(")](#releases-and-tags)")
    }));
    badges("README.fa.md")
}

fn readme_tail(path: &str) -> Result<()> {
    let data = text(path)?;
    let headings: Vec<_> = data
        .lines()
        .filter(|line| line.starts_with("## "))
        .collect();
    assert!(headings.ends_with(&["## Author", "## License", "## Donate"]));
    Ok(())
}

#[test]
fn english_readme_keeps_required_ending_sections() -> Result<()> {
    readme_tail("README.md")
}
#[test]
fn persian_readme_keeps_required_ending_sections() -> Result<()> {
    readme_tail("README.fa.md")
}

#[test]
fn generated_build_and_private_state_paths_are_ignored() -> Result<()> {
    let ignore = text(".gitignore")?;
    let universal = [
        "/.ai/",
        "/.specify/",
        "/specs/",
        "/secrets.md",
        "/explain-AI.md",
        "/reference.md",
        "/CLAUDE.md",
        "/AGENTS.md",
        "/.agents/",
        "/.claude/",
        "/.kiro/",
        "/.codex/",
        "/.cursor/",
        "/.cline/",
        "/graphify-out/",
        "/.codebase-memory/",
        "/plans/",
        ".ignoreme",
        "**/.ignoreme",
    ];
    assert!(ignore.lines().take(universal.len()).eq(universal));
    let rust = ["# Rust", "/target/", "**/target/", "/bin/"];
    let entries: Vec<_> = ignore.lines().collect();
    assert!(entries.windows(rust.len()).any(|block| block == rust));
    assert!(!ignore.lines().any(|entry| entry.starts_with("/rust/*")));
    Ok(())
}

#[test]
fn p080_verify_filtered_coverage() -> Result<()> {
    let ci = workflow("ci")?;
    assert!(ci.contains("100 * covered <= 85 * total"));
    assert!(ci.contains("steps.coverage.outputs.state"));
    assert!(ci.contains("85.00100000%"));
    assert!(workflow("badges")?.contains("85.00100000%"));
    Ok(())
}

#[test]
fn p081_badge_attempt_identity() -> Result<()> {
    assert!(workflow("ci")?.contains("/attempts/$GITHUB_RUN_ATTEMPT"));
    let page = workflow("badges")?;
    for signal in [
        ".run_attempt",
        "belongs_to_attempt",
        "value=unavailable",
        "select(.context == \"coverage\")",
    ] {
        assert!(page.contains(signal));
    }
    Ok(())
}

#[test]
fn p089_release_asset_identity() -> Result<()> {
    let release = workflow("release")?;
    for rule in [
        "$remote.Count -ne $assets.Count",
        "$match.Count -ne 1",
        "$match[0].digest -cne $digest",
        "No changes made.",
    ] {
        assert!(release.contains(rule));
    }
    assert!(!release.contains("--clobber"));
    Ok(())
}

#[test]
fn p119_badge_contract() -> Result<()> {
    for path in ["README.md", "README.fa.md"] {
        badges(path)?;
    }
    let page = workflow("badges")?;
    for guarantee in [
        "aria-label",
        "<title>",
        "passing color=1a7f37",
        "failing color=cf222e",
        "for label in CI Gitleaks",
    ] {
        assert!(page.contains(guarantee));
    }
    Ok(())
}

#[test]
fn p121_controlled_reference_updates() -> Result<()> {
    let ci = workflow("ci")?;
    for hint in [
        "download the pinned sync baseline",
        "Sync baseline digest mismatch",
        "Sync invocation failed",
        "Synthetic subtitle changed",
        "Changed timing rows:",
    ] {
        assert!(ci.contains(hint));
    }
    Ok(())
}

#[test]
fn p126_coverage_location_labels() -> Result<()> {
    let ci = workflow("ci")?;
    assert!(ci.contains("zero-count location:"));
    assert!(ci.contains("sort -u >"));
    assert!(ci.contains(".totals.functions"));
    assert!(!ci.contains("uncovered: "));
    Ok(())
}

#[test]
fn p066_score_instructions() -> Result<()> {
    let guide = text("evaluation/README.md")?;
    assert!(guide.contains("revayat-subtitle score --answers my-answers.json"));
    for doc in [guide, text("evaluation/rubric.md")?] {
        assert!(!doc.contains("score.py") && !doc.contains("tests/check.py"));
    }
    Ok(())
}

#[test]
fn p067_waveform_command_docs() -> Result<()> {
    for path in [
        "commands/revayat-subtitle-sync.md",
        "skills/revayat-subtitle/ffmpeg/SKILL.md",
        "skills/revayat-subtitle/references/audio-sync.md",
    ] {
        let doc = text(path)?;
        let mut count = 0;
        for example in doc
            .lines()
            .filter(|line| line.trim_start().starts_with("revayat-subtitle sync "))
        {
            let value = |flag| {
                example
                    .split_once(flag)
                    .unwrap()
                    .1
                    .split('"')
                    .nth(1)
                    .unwrap()
            };
            assert_ne!(value("--json-report "), value("--diagnostics "));
            count += 1;
        }
        assert!(count > 0);
    }
    assert!(
        text("skills/revayat-subtitle/references/audio-sync.md")?.contains("--diagnostics-dir")
    );
    Ok(())
}

#[test]
fn p068_recipe_doc_drift() -> Result<()> {
    let recipe = revayat_core::workflow::RECIPE_VERSION;
    for name in ["workflow", "subtitle-formats"] {
        assert!(
            text(&format!("{SKILL}/references/{name}.md"))?.contains(&format!(
                "Generation recipe {} and normalization {}",
                recipe.generation, recipe.normalization
            ))
        );
    }
    assert!(text("crates/revayat-core/README.md")?.contains(&format!(
        "Generation recipe `{}` and normalization recipe `{}`",
        recipe.generation, recipe.normalization
    )));
    Ok(())
}
