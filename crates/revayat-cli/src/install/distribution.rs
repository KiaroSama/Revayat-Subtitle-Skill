use super::files::{
    MAX_BYTES, MAX_ENTRIES, MAX_FILE, fingerprint, invalid, linked, manifest_name, metadata,
    read_json, read_limited, safe_path, validate_manifest,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

pub const NAME: &str = "revayat-subtitle";
pub const SYNC: &str = "revayat-subtitle-sync";
pub const WRITING_SKILLS: &[&str] = &[
    "persian",
    "persian-writing",
    "ux-writing",
    "avoid-ai-writing",
];
const WRITING_REGISTRY: &str =
    include_str!("../../../../skills/revayat-subtitle/voice/REQUIRED.txt");
pub const NATIVE_SKILLS: &[&str] = &[
    NAME,
    SYNC,
    "persian",
    "persian-writing",
    "ux-writing",
    "avoid-ai-writing",
];
pub const AGENTS: &[&str] = &[
    "claude",
    "codex",
    "cursor",
    "kiro",
    "cline",
    "hermes",
    "opencode",
    "antigravity",
    "antigravity-cli",
];
const PLUGIN_FILES: &[&str] = &[
    "plugin.json",
    "package.json",
    "mcp.json",
    "gemini-extension.json",
    ".codex-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    ".claude-plugin/marketplace.json",
    ".cursor-plugin/plugin.json",
    ".cursor-plugin/marketplace.json",
    ".agents/plugins/marketplace.json",
    ".antigravity-plugin/plugin.json",
    ".copilot-plugin/plugin.json",
    ".devin-plugin/plugin.json",
    ".github/plugin/marketplace.json",
    ".hermes-plugin/INSTALL.md",
    ".hermes-plugin/plugin.yaml",
    ".kimi-plugin/plugin.json",
    ".muse-plugin/plugin.json",
    ".muse-plugin/marketplace.json",
    ".opencode/INSTALL.md",
    ".opencode/opencode.json",
    ".pi/extensions/INSTALL.md",
    "dev.kiro/INSTRUCTIONS.md",
];
pub type Payload = Vec<(PathBuf, PathBuf)>;

pub fn destination(agent: &str, scope: &str, base: &Path) -> Option<PathBuf> {
    if !matches!(scope, "user" | "project") {
        return None;
    }
    let folder = match (agent, scope == "user") {
        ("claude", _) => ".claude",
        ("cursor", _) => ".cursor",
        ("kiro", _) => ".kiro",
        ("cline", _) => ".cline",
        ("hermes", _) => ".hermes",
        ("opencode", true) => ".config/opencode",
        ("opencode", false) => ".opencode",
        ("antigravity", true) => ".gemini/antigravity",
        ("antigravity-cli", true) => ".gemini/antigravity-cli",
        ("codex" | "antigravity" | "antigravity-cli", _) => ".agents",
        _ => return None,
    };
    Some(base.join(folder).join("skills").join(NAME))
}

pub fn protected(root: &Path) -> Vec<PathBuf> {
    [
        "skills",
        "commands",
        "bin",
        "LICENSE",
        ".codex-plugin",
        ".claude-plugin",
        ".cursor-plugin",
        ".antigravity-plugin",
        ".agents/plugins",
        "plugin.json",
    ]
    .into_iter()
    .chain(PLUGIN_FILES.iter().copied())
    .map(|path| root.join(path))
    .collect()
}

pub fn distribution_files(files: &[PathBuf]) -> io::Result<()> {
    for file in files {
        if !safe_path(file, false)?.is_file() {
            return Err(invalid("Distribution contains a missing file"));
        }
    }
    Ok(())
}

fn discover(folder: &Path, extensions: &[&str]) -> io::Result<Vec<PathBuf>> {
    let folder = safe_path(folder, true)?;
    let mut files = Vec::new();
    for (i, entry) in walkdir::WalkDir::new(folder)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .enumerate()
    {
        if i >= 10_000 {
            return Err(invalid("Distribution exceeds its entry limit"));
        }
        let entry = entry.map_err(io::Error::other)?;
        let meta = entry.path().symlink_metadata()?;
        if linked(&meta) || !(meta.is_dir() || meta.is_file()) {
            return Err(invalid(
                "Distribution contains a link or unsupported file type",
            ));
        }
        let extension = entry.path().extension().and_then(|s| s.to_str());
        let legal = entry
            .file_name()
            .to_str()
            .is_some_and(|n| matches!(n, "LICENSE" | "NOTICE"));
        if meta.is_file()
            && (legal
                || extension.is_some_and(|ext| {
                    extensions
                        .iter()
                        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
                }))
        {
            files.push(entry.into_path());
        }
    }
    Ok(files)
}

pub fn skill_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let skill = root.join("skills").join(NAME);
    distribution_files(&[skill.join("SKILL.md")])?;
    discover(
        &skill,
        &[
            "md", "yaml", "yml", "tsv", "json", "ttf", "otf", "txt", "jxl", "png", "svg",
        ],
    )
}

fn place(files: Vec<PathBuf>, source_root: &Path, prefix: &Path) -> io::Result<Payload> {
    files
        .into_iter()
        .map(|source| {
            let relative = prefix.join(source.strip_prefix(source_root).map_err(io::Error::other)?);
            Ok((source, relative))
        })
        .collect()
}

fn validate_native_payload(root: &Path, payload: &Payload) -> io::Result<()> {
    let package = read_json(&root.join("package.json"))?;
    let opencode = read_json(&root.join(".opencode/opencode.json"))?;
    if ["main", "exports"]
        .iter()
        .any(|key| package.get(key).is_some())
        || ["plugin", "plugins"]
            .iter()
            .any(|key| opencode.get(key).is_some())
    {
        return Err(invalid(
            "This OpenCode plugin requires its matching installer. Use that installer or omit --plugin for a skills-only installation",
        ));
    }
    if package["pi"]["skills"] != json!(["./skills"])
        || opencode["skills"] != json!(["./skills"])
        || NATIVE_SKILLS.iter().any(|skill| {
            let entry = Path::new("skills").join(skill).join("SKILL.md");
            !payload.iter().any(|(_, file)| *file == entry)
        })
    {
        return Err(invalid(
            "Plugin payload needs native Pi and OpenCode skill declarations and all bundled skill entry points",
        ));
    }
    Ok(())
}

// Full subtitle distributions must carry every static guide dependency.
// The compiled list also prevents a truncated source registry from passing.
fn validate_writing_source(root: &Path) -> io::Result<()> {
    for relative in [
        "references/target-voice.md",
        "references/multi-agent-workflow.md",
        "voice/SOURCES.md",
    ] {
        distribution_files(&[root.join("skills").join(NAME).join(relative)])
            .map_err(|_| invalid(&format!("Missing writing workflow dependency: {relative}")))?;
    }
    let registry = root.join("skills/revayat-subtitle/voice/REQUIRED.txt");
    distribution_files(std::slice::from_ref(&registry))
        .map_err(|_| invalid("Missing writing skill dependency registry"))?;
    if read_limited(&registry, WRITING_REGISTRY.len() as u64)? != WRITING_REGISTRY.as_bytes() {
        return Err(invalid(
            "Writing skill dependency registry does not match this distribution",
        ));
    }
    for relative in WRITING_REGISTRY.lines() {
        let file = root.join("skills").join(relative);
        distribution_files(&[file]).map_err(|_| {
            invalid(&format!("Missing or invalid writing skill dependency: {relative}"))
        })?;
    }
    Ok(())
}

pub fn payloads(
    root: &Path,
    plugin: bool,
    include_sync: bool,
) -> io::Result<BTreeMap<String, Payload>> {
    let root = safe_path(root, true)?;
    let skill = root.join("skills").join(NAME);
    let sync = root.join("skills").join(SYNC);
    // A real subtitle bundle has the voice router or source registry. Keep the
    // installer component usable for deliberately minimal transaction fixtures.
    let complete = plugin
        || skill.join("references/target-voice.md").exists()
        || skill.join("voice/SOURCES.md").exists()
        || skill.join("voice/REQUIRED.txt").exists()
        || skill.join("references/multi-agent-workflow.md").exists()
        || WRITING_SKILLS
            .iter()
            .any(|name| root.join("skills").join(name).exists());
    if complete {
        validate_writing_source(&root)?;
    }
    let mut main = place(
        skill_files(&root)?,
        &skill,
        if plugin {
            Path::new("skills/revayat-subtitle")
        } else {
            Path::new("")
        },
    )?;
    let mut result = BTreeMap::new();
    if plugin || include_sync {
        distribution_files(&[sync.join("SKILL.md")])?;
        let sync_files = discover(&sync, &["md", "yaml", "yml", "txt"])?;
        if plugin {
            main.extend(place(
                sync_files,
                &sync,
                Path::new("skills/revayat-subtitle-sync"),
            )?);
        } else {
            result.insert(SYNC.into(), place(sync_files, &sync, Path::new(""))?);
        }
    }
    if complete {
        for name in WRITING_SKILLS {
            let dir = root.join("skills").join(name);
            let files = discover(&dir, &["md", "yaml", "yml", "tsv", "json", "txt"])?;
            if plugin {
                main.extend(place(files, &dir, &Path::new("skills").join(name))?);
            } else if include_sync {
                result.insert((*name).into(), place(files, &dir, Path::new(""))?);
            } else {
                // An explicit standalone destination remains one target, but
                // its voice router resolves these nested companion guides.
                main.extend(place(files, &dir, &Path::new("voice/native").join(name))?);
            }
        }
    }
    if plugin {
        let files: Vec<_> = PLUGIN_FILES
            .iter()
            .chain([&"LICENSE"])
            .map(|p| root.join(p))
            .collect();
        distribution_files(&files)?;
        main.extend(place(files, &root, Path::new(""))?);
        let commands = discover(&root.join("commands"), &["md"])?;
        if commands.is_empty() {
            return Err(invalid("Plugin distribution has no commands"));
        }
        main.extend(place(commands, &root, Path::new(""))?);
        validate_native_payload(&root, &main)?;
    }
    {
        let name = format!("{NAME}{}", std::env::consts::EXE_SUFFIX);
        let relative = PathBuf::from("bin").join(&name);
        let binary = root.join(&relative);
        if let Some(meta) = metadata(&binary)? {
            if meta.len() > MAX_FILE {
                return Err(invalid("Distribution binary exceeds its byte limit"));
            }
            distribution_files(std::slice::from_ref(&binary))?;
            main.push((binary, relative));
        }
    }
    result.insert(NAME.into(), main);
    Ok(result)
}

#[cfg(unix)]
fn bundled_binary(relative: &Path) -> bool {
    relative.parent() == Some(Path::new("bin"))
        && relative
            .file_name()
            .and_then(|leaf| leaf.to_str())
            .is_some_and(|leaf| matches!(leaf, NAME | "subsync"))
}

pub(super) fn legacy_binary_modes_match(current: &Value, expected: &Value) -> bool {
    #[cfg(unix)]
    if expected.get("executables").is_none() {
        // Bundled binaries were always installed as 0755, even before modes were recorded.
        return [NAME, "subsync"].iter().all(|name| {
            let path = format!("bin/{name}");
            current["files"].get(&path).is_none() || current["executables"][&path] == 0o111
        });
    }
    #[cfg(not(unix))]
    let _ = (current, expected);
    true
}

pub(super) fn set_binary_permissions(file: &std::fs::File, relative: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if bundled_binary(relative) {
            file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
    }
    #[cfg(not(unix))]
    let _ = (file, relative);
    Ok(())
}

pub fn distribution_manifest(files: &[(PathBuf, PathBuf)]) -> io::Result<Value> {
    let mut expected = BTreeMap::new();
    let mut directories = BTreeSet::new();
    let mut total = 0;
    #[cfg(unix)]
    let mut executables = BTreeMap::new();
    for (source, relative) in files {
        let name = relative
            .to_str()
            .ok_or_else(|| invalid("Distribution path is not UTF-8"))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        if !manifest_name(&name) || expected.contains_key(&name) {
            return Err(invalid("Invalid or duplicate distribution relative path"));
        }
        for parent in relative
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            directories.insert(
                parent
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/"),
            );
        }
        if expected.len() + 1 + directories.len() > MAX_ENTRIES {
            return Err(invalid(
                "Distribution exceeds its complete-tree entry limit",
            ));
        }
        let size = std::fs::symlink_metadata(source)?.len();
        if size > MAX_FILE || size > MAX_BYTES - total {
            return Err(invalid("Distribution exceeds its complete-tree byte limit"));
        }
        let fingerprint = fingerprint(source)?;
        total += fingerprint[0]
            .as_u64()
            .ok_or_else(|| invalid("Invalid distribution fingerprint"))?;
        if total > MAX_BYTES {
            return Err(invalid("Distribution exceeds its complete-tree byte limit"));
        }
        #[cfg(unix)]
        if bundled_binary(relative) {
            executables.insert(name.clone(), 0o111);
        }
        expected.insert(name, fingerprint);
    }
    let manifest = json!({"files": expected, "directories": directories});
    #[cfg(unix)]
    let manifest = {
        let mut manifest = manifest;
        manifest["executables"] = json!(executables);
        manifest
    };
    validate_manifest(&manifest)?;
    Ok(manifest)
}
