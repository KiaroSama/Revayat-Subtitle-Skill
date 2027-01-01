#![forbid(unsafe_code)]

use anyhow::{Result, anyhow, ensure};
use revayat_cli::install::{distribution, transaction};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use policy::{root, text};
#[path = "support/policy.rs"]
mod policy;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SKILL: &str = "skills/revayat-subtitle";
const PLUGINS: &[&str] = &[
    "plugin.json",
    ".antigravity-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    ".codex-plugin/plugin.json",
    ".copilot-plugin/plugin.json",
    ".cursor-plugin/plugin.json",
    ".devin-plugin/plugin.json",
    ".kimi-plugin/plugin.json",
    ".muse-plugin/plugin.json",
    "gemini-extension.json",
    "package.json",
];
const CATALOGS: &[&str] = &[
    ".agents/plugins/marketplace.json",
    ".claude-plugin/marketplace.json",
    ".cursor-plugin/marketplace.json",
    ".github/plugin/marketplace.json",
    ".muse-plugin/marketplace.json",
];
fn manifest(relative: &str) -> Result<Value> {
    Ok(serde_json::from_str(&text(relative)?)?)
}

fn release_metadata(data: &Value) {
    assert_eq!(data["name"], "revayat-subtitle");
    assert_eq!(data["version"], VERSION);
    assert_eq!(data["license"], "GPL-3.0-or-later");
    assert!(
        data["repository"]
            .as_str()
            .is_some_and(|s| s.ends_with("/Revayat-Subtitle-Skill"))
    );
    assert_eq!(
        data["description"],
        manifest("plugin.json").unwrap()["description"]
    );
    assert_eq!(data["homepage"], data["repository"]);
    assert!(
        data["author"]["name"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert!(
        data["author"]["email"]
            .as_str()
            .is_some_and(|s| s.contains('@'))
    );
}

#[test]
fn declared_schema_urls_follow_host_contracts() -> Result<()> {
    let schemas = [
        (
            "plugin.json",
            "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
        ),
        (
            ".antigravity-plugin/plugin.json",
            "https://antigravity.google/schemas/v1/plugin.json",
        ),
        (
            ".claude-plugin/marketplace.json",
            "https://code.claude.com/schemas/marketplace.json",
        ),
    ];
    for path in PLUGINS.iter().chain(CATALOGS) {
        let expected = schemas
            .iter()
            .find_map(|(candidate, schema)| (candidate == path).then_some(*schema));
        assert_eq!(manifest(path)?["$schema"].as_str(), expected, "{path}");
    }
    Ok(())
}

macro_rules! manifests {
    ($($name:ident => $path:literal),+ $(,)?) => {$(
        #[test] fn $name() -> Result<()> { release_metadata(&manifest($path)?); Ok(()) }
    )+};
}
manifests! {
    portable_plugin_version => "plugin.json", antigravity_plugin_version => ".antigravity-plugin/plugin.json",
    claude_plugin_version => ".claude-plugin/plugin.json", codex_plugin_version => ".codex-plugin/plugin.json",
    cursor_plugin_version => ".cursor-plugin/plugin.json",
    copilot_plugin_version => ".copilot-plugin/plugin.json",
    devin_plugin_version => ".devin-plugin/plugin.json",
    kimi_plugin_version => ".kimi-plugin/plugin.json",
    muse_plugin_version => ".muse-plugin/plugin.json",
    gemini_extension_version => "gemini-extension.json",
    pi_package_version => "package.json",
}

fn catalog(path: &str) -> Result<Value> {
    let data = manifest(path)?;
    let entries = data["plugins"].as_array().expect("marketplace entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["version"], VERSION);
    assert_eq!(entries[0]["name"], "revayat-subtitle");
    assert_eq!(
        entries[0]["description"],
        manifest("plugin.json")?["description"]
    );
    Ok(entries[0].clone())
}

#[test]
fn claude_marketplace_points_to_local_release() -> Result<()> {
    let item = catalog(".claude-plugin/marketplace.json")?;
    release_metadata(&item);
    assert_eq!(item["source"], "./");
    Ok(())
}

#[test]
fn cursor_marketplace_points_to_local_release() -> Result<()> {
    let item = catalog(".cursor-plugin/marketplace.json")?;
    release_metadata(&item);
    assert_eq!(item["source"], "./");
    Ok(())
}

#[test]
fn copilot_and_muse_catalogs_point_to_local_release() -> Result<()> {
    for path in [
        ".github/plugin/marketplace.json",
        ".muse-plugin/marketplace.json",
    ] {
        let item = catalog(path)?;
        release_metadata(&item);
        assert_eq!(item["source"], "./");
    }
    Ok(())
}

#[test]
fn additional_hosts_discover_both_skills_without_mcp_servers() -> Result<()> {
    let muse = manifest(".muse-plugin/plugin.json")?;
    let skills = muse["capabilities"]["skills"]
        .as_array()
        .expect("Muse skills");
    assert_eq!(skills.len(), 6);
    for (skill, name) in skills.iter().zip([
        "revayat-subtitle",
        "revayat-subtitle-sync",
        "persian",
        "persian-writing",
        "ux-writing",
        "avoid-ai-writing",
    ]) {
        assert_eq!(skill["id"], name);
        assert_eq!(skill["path"], format!("skills/{name}/SKILL.md"));
    }
    assert_eq!(
        manifest("package.json")?["pi"]["skills"],
        serde_json::json!(["./skills"])
    );
    assert_eq!(manifest("mcp.json")?["mcpServers"], serde_json::json!({}));
    let hermes = text(".hermes-plugin/plugin.yaml")?;
    assert!(
        hermes
            .lines()
            .any(|line| line == format!("version: \"{VERSION}\""))
    );
    Ok(())
}

#[test]
fn agents_marketplace_points_to_git_release() -> Result<()> {
    let item = catalog(".agents/plugins/marketplace.json")?;
    assert_eq!(item["source"]["source"], "url");
    assert!(item["source"]["url"].as_str().is_some_and(
        |s| s.starts_with("https://github.com/") && s.ends_with("/Revayat-Subtitle-Skill.git")
    ));
    assert_eq!(item["policy"]["installation"], "AVAILABLE");
    assert_eq!(item["policy"]["authentication"], "ON_USE");
    Ok(())
}

fn registered(value: &Value) -> Vec<&str> {
    match value {
        Value::Null => Vec::new(),
        Value::String(path) => vec![path],
        Value::Array(list) => list
            .iter()
            .map(|v| v.as_str().expect("registered path"))
            .collect(),
        _ => panic!("invalid registration: {value}"),
    }
}

#[test]
fn every_registered_component_is_inside_checkout() -> Result<()> {
    let checkout = fs::canonicalize(root())?;
    for plugin in PLUGINS {
        let data = manifest(plugin)?;
        for path in registered(&data["skills"])
            .into_iter()
            .chain(registered(&data["commands"]))
        {
            let relative = path
                .strip_prefix("./")
                .ok_or_else(|| anyhow!("missing relative prefix: {path}"))?;
            assert!(
                !relative.contains(['\\', ':']) && !relative.split('/').any(|part| part == "..")
            );
            assert!(fs::canonicalize(checkout.join(relative))?.starts_with(&checkout));
        }
    }
    Ok(())
}

#[test]
fn registered_skill_directories_contain_skill_documents() -> Result<()> {
    for plugin in PLUGINS {
        let data = manifest(plugin)?;
        for path in registered(&data["skills"]) {
            let base = root().join(path);
            if path == "./skills/" {
                for skill in ["revayat-subtitle", "revayat-subtitle-sync"] {
                    assert!(base.join(skill).join("SKILL.md").is_file());
                }
            } else {
                assert!(base.join("SKILL.md").is_file(), "{plugin}: {path}");
            }
        }
    }
    Ok(())
}

#[test]
fn only_claude_and_cursor_register_slash_commands() -> Result<()> {
    let expected = [
        "./commands/translate-subtitles.md",
        "./commands/revayat-subtitle-qa.md",
        "./commands/revayat-subtitle-resume.md",
        "./commands/revayat-subtitle-sync.md",
    ];
    for plugin in PLUGINS {
        let data = manifest(plugin)?;
        let commands = registered(&data["commands"]);
        if [".claude-plugin/plugin.json", ".cursor-plugin/plugin.json"].contains(plugin) {
            assert_eq!(commands, expected);
        } else {
            assert!(commands.is_empty(), "{plugin}");
        }
        for relative in commands {
            assert!(root().join(relative).is_file());
        }
    }
    Ok(())
}

fn install_bundle(plugin: bool) -> Result<(tempfile::TempDir, PathBuf)> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("project/skills/revayat-subtitle");
    let plan = transaction::plan_install(
        &root(),
        std::slice::from_ref(&target),
        plugin,
        false,
        Some(&temp.path().join("recovery")),
        !plugin,
    )?;
    transaction::execute_plan(plan, temp.path())?;
    Ok((temp, target))
}

#[test]
fn standard_install_includes_both_skills_and_bundled_voice_and_ffmpeg_assets() -> Result<()> {
    let (_temp, target) = install_bundle(false)?;
    for asset in [
        "SKILL.md",
        "voice/humanizer/SKILL.md",
        "voice/great-russian/SKILL.md",
        "ffmpeg/SKILL.md",
        "ffmpeg/references/sync-and-probing.md",
        "sync/workflow.md",
    ] {
        assert_eq!(
            fs::read(target.join(asset))?,
            fs::read(root().join(SKILL).join(asset))?,
            "{asset}"
        );
    }
    assert!(
        target
            .with_file_name("revayat-subtitle-sync")
            .join("SKILL.md")
            .is_file()
    );
    Ok(())
}

#[test]
fn plugin_install_includes_all_manifests_commands_and_nested_skills() -> Result<()> {
    let (_temp, target) = install_bundle(true)?;
    for path in PLUGINS.iter().chain(CATALOGS) {
        assert_eq!(fs::read(target.join(path))?, fs::read(root().join(path))?);
    }
    for path in [
        ".hermes-plugin/INSTALL.md",
        ".hermes-plugin/plugin.yaml",
        ".opencode/INSTALL.md",
        ".opencode/opencode.json",
        ".pi/extensions/INSTALL.md",
        "dev.kiro/INSTRUCTIONS.md",
        "mcp.json",
        "commands/translate-subtitles.md",
        "commands/revayat-subtitle-qa.md",
        "commands/revayat-subtitle-resume.md",
        "commands/revayat-subtitle-sync.md",
        "skills/revayat-subtitle/SKILL.md",
        "skills/revayat-subtitle-sync/SKILL.md",
        "skills/revayat-subtitle/ffmpeg/SKILL.md",
        "skills/persian/SKILL.md",
        "skills/persian-writing/SKILL.md",
        "skills/ux-writing/SKILL.md",
        "skills/avoid-ai-writing/SKILL.md",
    ] {
        assert_eq!(fs::read(target.join(path))?, fs::read(root().join(path))?);
    }
    assert!(!target.join(".opencode/plugins").exists());
    Ok(())
}

#[test]
fn writing_dependency_closure_survives_all_local_install_modes() -> Result<()> {
    let required = text("skills/revayat-subtitle/voice/REQUIRED.txt")?;
    let (_standard_home, standard) = install_bundle(false)?;
    let (_plugin_home, plugin) = install_bundle(true)?;
    let custom_home = tempfile::tempdir()?;
    let custom = custom_home.path().join("custom standalone");
    let recovery = custom_home.path().join("recovery");
    let plan = transaction::plan_install(
        &root(),
        std::slice::from_ref(&custom),
        false,
        false,
        Some(&recovery),
        false,
    )?;
    assert_eq!(plan.targets.len(), 1);
    transaction::execute_plan(plan, custom_home.path())?;
    for relative in required.lines() {
        let (name, file) = relative.split_once('/').expect("skill-relative path");
        let expected = fs::read(root().join("skills").join(relative))?;
        assert_eq!(fs::read(plugin.join("skills").join(relative))?, expected);
        assert_eq!(fs::read(standard.with_file_name(name).join(file))?, expected);
        assert_eq!(fs::read(custom.join("voice/native").join(relative))?, expected);
    }
    for main in [standard, plugin.join(SKILL), custom] {
        assert_eq!(
            fs::read_to_string(main.join("voice/REQUIRED.txt"))?,
            required
        );
    }
    Ok(())
}

#[test]
fn writing_dependency_preflight_refuses_incomplete_full_bundles() -> Result<()> {
    let (_temp, source) = install_bundle(true)?;
    for relative in [
        "skills/revayat-subtitle/voice/REQUIRED.txt",
        "skills/revayat-subtitle/voice/SOURCES.md",
        "skills/revayat-subtitle/references/target-voice.md",
        "skills/revayat-subtitle/references/multi-agent-workflow.md",
        "skills/persian/SKILL.md",
        "skills/persian-writing/THIRD_PARTY_NOTICES.md",
        "skills/avoid-ai-writing/references/patterns.md",
        "skills/ux-writing/references/full-guide.md",
        "skills/persian/scripts/data/idioms.tsv",
    ] {
        let file = source.join(relative);
        let bytes = fs::read(&file)?;
        fs::remove_file(&file)?;
        for (plugin, include_sync) in [(true, false), (false, true), (false, false)] {
            assert!(
                distribution::payloads(&source, plugin, include_sync).is_err(),
                "{relative} must be required in every full local distribution"
            );
        }
        fs::write(&file, bytes)?;
    }
    let registry = source.join("skills/revayat-subtitle/voice/REQUIRED.txt");
    let bytes = fs::read(&registry)?;
    fs::write(&registry, b"")?;
    assert!(distribution::payloads(&source, true, false).is_err());
    fs::write(&registry, bytes)?;
    assert!(distribution::payloads(&source, true, false).is_ok());
    Ok(())
}

#[test]
fn p065_older_plugin_payload() -> Result<()> {
    let (_temp, source) = install_bundle(true)?;
    let stage = tempfile::tempdir()?;
    let destination = stage.path().join("dest");
    let recovery = stage.path().join("recovery");
    fs::create_dir_all(source.join("integrations/opencode"))?;
    fs::write(
        source.join("integrations/opencode/index.ts"),
        b"export default {};\n",
    )?;
    fs::write(source.join("package.json"), br#"{"name":"revayat-subtitle","exports":"./integrations/opencode/index.ts","pi":{"skills":["./skills"]}}"#)?;
    fs::write(
        source.join(".opencode/opencode.json"),
        br#"{"plugins":["../"]}"#,
    )?;
    let plan = |plugin| {
        transaction::plan_install(
            &source,
            std::slice::from_ref(&destination),
            plugin,
            false,
            Some(&recovery),
            false,
        )
    };
    let error = plan(true).expect_err("preflight must reject the retired entry point");
    assert!(error.to_string().contains("matching installer"));
    assert!(error.to_string().contains("omit --plugin"));
    assert!(!destination.exists() && !recovery.exists());
    transaction::execute_plan(plan(false)?, stage.path())?;
    assert_eq!(
        fs::read(destination.join("SKILL.md"))?,
        fs::read(source.join(SKILL).join("SKILL.md"))?
    );
    Ok(())
}

fn discovery(path: &str, data: &Value, bundle: &Path) -> Result<()> {
    let required = [
        "revayat-subtitle",
        "revayat-subtitle-sync",
        "persian",
        "persian-writing",
        "ux-writing",
        "avoid-ai-writing",
    ];
    ensure!(
        !data.to_string().contains("integrations/opencode"),
        "Retired registration in {path}"
    );
    match path {
        "package.json" => ensure!(
            data["pi"]["skills"] == serde_json::json!(["./skills"]),
            "Missing Pi discovery"
        ),
        ".opencode/opencode.json" => ensure!(
            data["skills"] == serde_json::json!(["./skills"]) && data.get("plugins").is_none(),
            "Missing native OpenCode discovery"
        ),
        ".codex-plugin/plugin.json" => {
            ensure!(data["skills"] == "./skills/", "Missing Codex skill root")
        }
        ".muse-plugin/plugin.json" => {
            let routes = data["capabilities"]["skills"]
                .as_array()
                .ok_or_else(|| anyhow!("Missing Muse skills"))?;
            for name in required {
                let expected = format!("skills/{name}/SKILL.md");
                ensure!(
                    routes
                        .iter()
                        .any(|route| route["id"] == name && route["path"] == expected),
                    "Missing Muse route {name}"
                );
            }
        }
        "plugin.json" | "gemini-extension.json" => (),
        _ => {
            let paths = registered(&data["skills"]);
            for name in required {
                let expected = format!("./skills/{name}");
                ensure!(
                    paths.contains(&expected.as_str()),
                    "Missing skill {name} in {path}"
                );
            }
            for relative in paths {
                let relative = relative
                    .strip_prefix("./")
                    .ok_or_else(|| anyhow!("Nonlocal skill in {path}"))?;
                ensure!(
                    revayat_cli::install::files::manifest_name(relative)
                        && bundle.join(relative).join("SKILL.md").is_file(),
                    "Missing skill {relative} in {path}"
                );
            }
        }
    }
    for name in required {
        ensure!(
            bundle.join(format!("skills/{name}/SKILL.md")).is_file(),
            "Missing bundled skill {name}"
        );
    }
    Ok(())
}

#[test]
fn p087_native_discovery_contract() -> Result<()> {
    let (_temp, installed) = install_bundle(true)?;
    for bundle in [root(), installed.clone()] {
        for relative in PLUGINS.iter().copied().chain([".opencode/opencode.json"]) {
            let data = serde_json::from_slice(&fs::read(bundle.join(relative))?)?;
            discovery(relative, &data, &bundle)?;
        }
        assert!(
            fs::read_to_string(bundle.join(".hermes-plugin/plugin.yaml"))?
                .lines()
                .any(|line| line == format!("version: \"{VERSION}\""))
        );
    }
    let mut pi = manifest("package.json")?;
    pi["pi"] = Value::Null;
    assert!(discovery("package.json", &pi, &installed).is_err());
    let mut open = manifest(".opencode/opencode.json")?;
    open["skills"] = serde_json::json!(["./integrations/opencode/index.ts"]);
    assert!(discovery(".opencode/opencode.json", &open, &installed).is_err());
    let mut claude = manifest(".claude-plugin/plugin.json")?;
    claude["skills"]
        .as_array_mut()
        .expect("skills")
        .push(serde_json::json!("./skills/missing"));
    assert!(discovery(".claude-plugin/plugin.json", &claude, &installed).is_err());
    Ok(())
}

fn inventory_matches(actual: &[&str], expected: &[&str]) -> bool {
    let distinct = actual.iter().copied().collect::<BTreeSet<_>>();
    actual.len() == distinct.len() && distinct == expected.iter().copied().collect()
}

#[test]
fn p118_manifest_enumeration() -> Result<()> {
    let ci = text(".github/workflows/ci.yml")?;
    let release = text(".github/workflows/release.yml")?;
    let inventory = |workflow: &str, expected: &[&str]| {
        workflow.lines().any(|line| {
            line.trim()
                .strip_prefix("for manifest in ")
                .and_then(|list| list.strip_suffix("; do"))
                .is_some_and(|list| {
                    inventory_matches(&list.split_whitespace().collect::<Vec<_>>(), expected)
                })
        })
    };
    assert!(inventory(&ci, PLUGINS) && inventory(&release, PLUGINS));
    assert!(inventory(&ci, CATALOGS));
    assert!(release.contains("marketplaces=$(git ls-files -- ':(glob)**/marketplace.json')"));
    assert!(release.contains("done <<< \"$marketplaces\""));
    let tracked = std::process::Command::new("git")
        .current_dir(root())
        .args([
            "ls-files",
            "--",
            ":(glob)**/marketplace.json",
            ":(glob)**/plugin.json",
            "package.json",
            "gemini-extension.json",
        ])
        .output()?;
    assert!(tracked.status.success());
    let tracked = String::from_utf8(tracked.stdout)?;
    let expected = PLUGINS.iter().chain(CATALOGS).copied().collect::<Vec<_>>();
    assert!(inventory_matches(
        &tracked.lines().collect::<Vec<_>>(),
        &expected
    ));
    let tree = distribution::payloads(&root(), true, false)?;
    let metadata = tree[distribution::NAME]
        .iter()
        .filter_map(|(_, path)| {
            let path = path.to_string_lossy().replace('\\', "/");
            (!path.starts_with("skills/")
                && !path.starts_with("commands/")
                && (path.ends_with(".json") || path.ends_with(".yaml")))
            .then_some(path)
        })
        .collect::<Vec<_>>();
    let packaged = expected
        .iter()
        .copied()
        .chain([
            "mcp.json",
            ".opencode/opencode.json",
            ".hermes-plugin/plugin.yaml",
        ])
        .collect::<Vec<_>>();
    assert!(inventory_matches(
        &metadata.iter().map(String::as_str).collect::<Vec<_>>(),
        &packaged
    ));
    assert!(!inventory_matches(&PLUGINS[1..], PLUGINS));
    assert!(!inventory_matches(
        &[PLUGINS, &[PLUGINS[0]]].concat(),
        PLUGINS
    ));
    assert!(!inventory_matches(
        &[CATALOGS, &[".unknown/marketplace.json"]].concat(),
        CATALOGS
    ));
    Ok(())
}

#[test]
fn sync_docs_require_individual_dialogue_alignment() -> Result<()> {
    for path in [
        "skills/revayat-subtitle-sync/SKILL.md",
        "skills/revayat-subtitle/references/audio-sync.md",
    ] {
        let doc = text(path)?;
        for evidence in [
            "--diagnostics",
            "waveform.bars",
            "advanced_ms",
            "extended_ms",
        ] {
            assert!(doc.contains(evidence), "{path} is missing {evidence}");
        }
    }
    for path in ["sync/workflow.md", "references/audio-sync.md"] {
        let doc = text(&format!("{SKILL}/{path}"))?;
        assert!(doc.contains("cue-by-cue alignment"), "{path}");
        assert!(
            doc.contains("pan=mono|c0=FC,aresample=async=1:first_pts=0"),
            "{path}"
        );
    }
    Ok(())
}
#[test]
fn distribution_manifest_does_not_ship_language_wrappers() -> Result<()> {
    let payloads = distribution::payloads(&root(), true, true)?;
    let manifest = distribution::distribution_manifest(&payloads["revayat-subtitle"])?;
    let files = manifest["files"].as_object().expect("distribution files");
    assert!(files.contains_key("skills/revayat-subtitle/voice/humanizer/SKILL.md"));
    assert!(!files.keys().any(|path| script(Path::new(path))));
    Ok(())
}

#[test]
fn main_skill_version_matches_the_workspace_release() -> Result<()> {
    let skill = text(&format!("{SKILL}/SKILL.md"))?;
    let front_matter = skill.split("---").nth(1).expect("skill front matter");
    assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    assert!(
        front_matter
            .lines()
            .any(|line| line.trim() == format!("version: \"{VERSION}\""))
    );
    Ok(())
}

#[test]
fn skill_front_matter_names_are_unique() -> Result<()> {
    let mut names = BTreeSet::new();
    for entry in walkdir::WalkDir::new(root().join("skills")) {
        let entry = entry?;
        if !entry.file_type().is_file() || entry.file_name() != "SKILL.md" {
            continue;
        }
        let contents = fs::read_to_string(entry.path())?;
        let mut lines = contents.lines();
        assert_eq!(lines.next(), Some("---"), "{}", entry.path().display());
        let name = lines
            .take_while(|line| *line != "---")
            .find_map(|line| line.strip_prefix("name:"))
            .map(|value| value.trim().trim_matches(['\'', '"']))
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow!("missing skill name: {}", entry.path().display()))?;
        assert!(
            names.insert(name.to_owned()),
            "duplicate skill name: {name}"
        );
    }
    Ok(())
}

fn script(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["py", "ps1", "sh"]
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
        })
}

fn no_scripts(path: &str) -> Result<()> {
    for entry in walkdir::WalkDir::new(root().join(path)) {
        let entry = entry?;
        assert!(
            !entry.file_type().is_file() || !script(entry.path()),
            "legacy script: {}",
            entry.path().display()
        );
    }
    Ok(())
}

#[test]
fn crates_have_no_python_or_shell_scripts() -> Result<()> {
    no_scripts("crates")
}
#[test]
fn imported_ffmpeg_skill_has_no_scripts() -> Result<()> {
    no_scripts("skills/revayat-subtitle/ffmpeg")
}
