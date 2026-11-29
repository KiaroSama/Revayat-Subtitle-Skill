use super::{TEXT_LIMIT, core_error, write_json};
use crate::cli::{LintArgs, LookupArgs};
use anyhow::{Result, anyhow, ensure};
use revayat_core::{
    lookup as terminology, persian_lint,
    runtime::{diagnostic::redact, files},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

fn read_text(path: &Path) -> Result<String> {
    if path != Path::new("-") {
        return Ok(read_text_file(path)?.0);
    }
    let bytes = {
        let mut bytes = Vec::new();
        io::stdin()
            .lock()
            .take(TEXT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= TEXT_LIMIT,
            "Stdin exceeds the supported byte limit"
        );
        bytes
    };
    Ok(String::from_utf8(bytes)?)
}

fn is_windows_reserved_device_name(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.starts_with(r"\\.\") {
        return true;
    }
    let Some(name) = path.file_name().and_then(|part| part.to_str()) else {
        return false;
    };
    let trimmed = name.trim_end_matches([' ', '.']);
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    let lower = stem.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "conin$"
            | "conout$"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

fn is_inline_query_error(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        ErrorKind::NotFound
            | ErrorKind::InvalidFilename
            | ErrorKind::NotADirectory
            | ErrorKind::InvalidInput
    ) {
        return true;
    }
    #[cfg(windows)]
    {
        // ERROR_BAD_NETPATH (53), ERROR_INVALID_NAME (123), ERROR_BAD_PATHNAME (161).
        matches!(error.raw_os_error(), Some(53 | 123 | 161))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn read_text_file(path: &Path) -> Result<(String, fs::Metadata)> {
    ensure!(
        !(cfg!(windows) && is_windows_reserved_device_name(path)),
        "Text input must not name a Windows device: {}",
        path.display()
    );
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        !files::is_link_reparse(&metadata, path)?,
        "Text input must not be a link or reparse point: {}",
        path.display()
    );
    ensure!(
        !metadata.is_dir(),
        "Text input is a directory: {}",
        path.display()
    );
    let (bytes, metadata) =
        files::read_limited_with_metadata(path, TEXT_LIMIT).map_err(core_error)?;
    Ok((String::from_utf8(bytes)?, metadata))
}

fn replace_text(path: &Path, text: &str, permissions: fs::Permissions) -> Result<()> {
    ensure!(
        !permissions.readonly(),
        "Refusing to overwrite read-only file: {}",
        path.display()
    );
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tempfile = tempfile::NamedTempFile::new_in(parent)?;
    tempfile.write_all(text.as_bytes())?;
    tempfile.as_file().set_permissions(permissions)?;
    tempfile.as_file().sync_all()?;
    let current = fs::symlink_metadata(path)?;
    ensure!(
        !files::is_link_reparse(&current, path)? && !current.is_dir(),
        "Text input changed before replacing: {}",
        path.display()
    );
    tempfile.persist(path)?;
    revayat_core::publication::sync_directory_path(parent)?;
    Ok(())
}

pub(super) fn lint(args: LintArgs) -> Result<i32> {
    let stdin = PathBuf::from("-");
    let inputs = if args.files.is_empty() {
        std::slice::from_ref(&stdin)
    } else {
        &args.files
    };
    ensure!(
        !args.in_place || !inputs.iter().any(|path| path == &stdin),
        "--in-place requires file paths, not stdin"
    );
    ensure!(
        inputs.iter().filter(|path| *path == &stdin).count() <= 1,
        "Stdin can be read only once"
    );
    ensure!(
        !(args.fix && !args.in_place && inputs.len() > 1),
        "lint --fix with multiple files requires --in-place"
    );
    let mut reports = Vec::new();
    let mut has_findings = false;
    for path in inputs {
        let (text, permissions) = if path == &stdin {
            (read_text(path)?, None)
        } else {
            let (text, metadata) = read_text_file(path)?;
            (text, args.in_place.then(|| metadata.permissions()))
        };
        let normalized = persian_lint::normalize_str(&text, &args.digits).map_err(core_error)?;
        let fixed = &normalized.text;
        let stats = &normalized.stats;
        let total = stats.values().sum::<usize>();
        let suggestions =
            persian_lint::suggestions_str(if args.fix { fixed } else { &text }, args.style)
                .map_err(core_error)?;
        if args.fix {
            if let Some(permissions) = permissions {
                if *fixed != text {
                    replace_text(path, fixed, permissions)?;
                }
                let _ = writeln!(
                    io::stderr().lock(),
                    "fixed: {} ({total} changes)",
                    redact(&path.to_string_lossy())
                );
            } else {
                io::stdout().lock().write_all(fixed.as_bytes())?;
            }
            if !suggestions.is_empty() {
                let _ = writeln!(
                    io::stderr().lock(),
                    "\n{} item(s) need judgment (run --check for details)",
                    suggestions.len()
                );
            }
            continue;
        }
        let changes = persian_lint::line_changes(json!(text), json!(fixed)).map_err(core_error)?;
        has_findings |= total > 0 || !suggestions.is_empty();
        if args.json {
            let mut report =
                json!({"stats": stats, "changes": changes, "suggestions": suggestions});
            if inputs.len() > 1 {
                report["file"] = json!(path.to_string_lossy());
            }
            reports.push(report);
        } else {
            let mut stdout = io::stdout().lock();
            if inputs.len() > 1 {
                writeln!(stdout, "{}:", redact(&path.to_string_lossy()))?;
            }
            lint_report(&mut stdout, stats, total, &changes, &suggestions)?;
        }
    }
    if args.json {
        if let [report] = reports.as_slice() {
            write_json(report)?;
        } else {
            write_json(&Value::Array(reports))?;
        }
    }
    io::stdout().lock().flush()?;
    Ok(i32::from(has_findings))
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn lint_report(
    out: &mut impl Write,
    stats: &BTreeMap<String, usize>,
    total: usize,
    changes: &Value,
    suggestions: &[Value],
) -> io::Result<()> {
    if total == 0 && suggestions.is_empty() {
        return writeln!(out, "clean - no mechanics issues found.");
    }
    let changes = changes.as_array().map_or(&[][..], Vec::as_slice);
    writeln!(
        out,
        "persian_lint: {total} auto-fixable change(s) across {} line(s)\n",
        changes.len()
    )?;
    let mut rules: Vec<_> = stats.iter().collect();
    rules.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    for (rule, n) in rules {
        writeln!(out, "  {n:>4}  {rule}")?;
    }
    for change in changes.iter().take(40) {
        writeln!(
            out,
            "\n  line {}:\n    - {}\n    + {}",
            change["line"],
            field(change, "before"),
            field(change, "after")
        )?;
    }
    if !suggestions.is_empty() {
        writeln!(
            out,
            "\n  {} suggestion(s) needing human judgment:",
            suggestions.len()
        )?;
        for suggestion in suggestions.iter().take(30) {
            writeln!(
                out,
                "    ? {}: ...{}...  {}",
                field(suggestion, "type"),
                field(suggestion, "context"),
                field(suggestion, "hint")
            )?;
        }
    }
    Ok(())
}

const BANKS: [(&str, &str, &str); 2] = [
    ("idioms", "idioms.tsv", "IDIOMS"),
    ("glossary", "glossary.tsv", "GLOSSARY / COLLOCATIONS"),
];

fn packaged_roots(launcher: Option<&Path>) -> Vec<&Path> {
    let mut roots = Vec::new();
    if let Some(dir) = launcher {
        roots.push(dir);
        if dir
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("bin"))
            && let Some(parent) = dir.parent()
        {
            roots.push(parent);
        }
    }
    roots
}

fn bundled_data_in_roots<'a>(roots: impl IntoIterator<Item = &'a Path>) -> Option<PathBuf> {
    roots
        .into_iter()
        .flat_map(|root| [root.join("skills/revayat-subtitle"), root.to_owned()])
        .flat_map(|root| {
            [
                root.join("voice/persian/scripts/data"),
                root.join("voice/persian/data"),
            ]
        })
        .find(|path| {
            path.is_dir()
                && BANKS.iter().any(|(_, filename, _)| {
                    // An empty auto-discovery directory must not mask a later bank.
                    // Existing invalid entries still reach lookup_dir's strict checks.
                    !matches!(fs::symlink_metadata(path.join(filename)), Err(error) if error.kind() == ErrorKind::NotFound)
                })
        })
}

fn bundled_data() -> Option<PathBuf> {
    let executable = env::current_exe().ok();
    #[cfg(debug_assertions)]
    let roots = packaged_roots(executable.as_deref().and_then(Path::parent))
        .into_iter()
        .chain(Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().take(3));
    #[cfg(not(debug_assertions))]
    let roots = packaged_roots(executable.as_deref().and_then(Path::parent));
    bundled_data_in_roots(roots)
}

fn lookup_dir(text: &str, reverse: bool, directory: Option<&Path>) -> Result<Value> {
    let directory = directory.map(Path::canonicalize).transpose()?;
    if let Some(path) = &directory {
        ensure!(path.is_dir(), "--data-dir requires a directory");
    }
    let mut result = serde_json::Map::new();
    for (label, filename, _) in BANKS {
        let path = directory.as_ref().map(|path| path.join(filename));
        let bank = match path.as_deref() {
            None => Some(filename),
            Some(path) => match fs::symlink_metadata(path) {
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
                Ok(metadata) => {
                    ensure!(
                        metadata.is_file() && !files::is_link_reparse(&metadata, path)?,
                        "Lookup bank {filename} must be a regular file, not a link"
                    );
                    Some(
                        path.to_str()
                            .ok_or_else(|| anyhow!("Lookup data path is not valid UTF-8"))?,
                    )
                }
            },
        };
        let records = bank
            .map(|bank| terminology::lookup_str(text, reverse, bank))
            .transpose()
            .map_err(core_error)?
            .unwrap_or_default()
            .into_iter()
            .map(|row| json!({"en": row.en, "fa": row.fa, "note": row.note}))
            .collect();
        result.insert(label.into(), Value::Array(records));
    }
    Ok(Value::Object(result))
}

pub(super) fn lookup(args: LookupArgs) -> Result<i32> {
    let text = match (args.file, args.file_or_query) {
        (Some(path), _) => read_text(&path)?,
        (None, None) => read_text(Path::new("-"))?,
        (None, Some(input)) if input == "-" => read_text(Path::new("-"))?,
        (None, Some(input))
            if cfg!(windows) && is_windows_reserved_device_name(Path::new(&input)) =>
        {
            input
        }
        (None, Some(input)) => match fs::symlink_metadata(&input) {
            Ok(metadata) if metadata.is_dir() => input,
            Ok(_) => read_text(Path::new(&input))?,
            Err(error) if is_inline_query_error(&error) => input,
            Err(error) => return Err(error.into()),
        },
    };
    let data_dir = args.data_dir.or_else(bundled_data);
    let report = lookup_dir(&text, args.reverse, data_dir.as_deref())?;
    if args.json {
        write_json(&report)?;
        return Ok(0);
    }
    let total: usize = report
        .as_object()
        .into_iter()
        .flat_map(|banks| banks.values())
        .filter_map(Value::as_array)
        .map(Vec::len)
        .sum();
    let mut stdout = io::stdout().lock();
    if total == 0 {
        writeln!(stdout, "(no idiom / glossary terms found in source)")?;
    } else {
        let noun = if total == 1 { "entry" } else { "entries" };
        writeln!(stdout, "# Terminology brief ({total} {noun})\n")?;
        for (label, _, title) in BANKS {
            let Some(rows) = report[label].as_array().filter(|rows| !rows.is_empty()) else {
                continue;
            };
            writeln!(stdout, "## {title}")?;
            for row in rows {
                let note = field(row, "note");
                write!(stdout, "- {}  ->  {}", field(row, "en"), field(row, "fa"))?;
                if !note.is_empty() {
                    write!(stdout, "   ({note})")?;
                }
                writeln!(stdout)?;
            }
            writeln!(stdout)?;
        }
    }
    stdout.flush()?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::{bundled_data_in_roots, is_windows_reserved_device_name, packaged_roots};
    use std::{fs, path::Path};

    #[test]
    fn windows_reserved_device_detector_matches_devices_and_allows_normal_paths() {
        for name in [
            "con", "CON", "nul.txt", "aux.", "prn ", "com1", "LPT9.srt", r"\\.\CON",
        ] {
            assert!(
                is_windows_reserved_device_name(Path::new(name)),
                "expected reserved device match for {name}"
            );
        }
        for safe in [
            "console.txt",
            "nullify",
            "docs",
            r"\\?\C:\subtitles\ep01.srt",
        ] {
            assert!(
                !is_windows_reserved_device_name(Path::new(safe)),
                "did not expect reserved device match for {safe}"
            );
        }
    }

    #[test]
    fn packaged_lookup_bank_search_ignores_unbundled_ancestors() {
        let root = tempfile::tempdir().expect("temp dir");
        let decoy = root.path().join("voice/persian/data/idioms.tsv");
        fs::create_dir_all(decoy.parent().expect("parent")).expect("create decoy dir");
        fs::write(&decoy, "decoy\tبدل\t\n").expect("write decoy");
        let isolated = root.path().join("tools");
        fs::create_dir_all(&isolated).expect("create isolated dir");
        assert!(bundled_data_in_roots(packaged_roots(Some(&isolated))).is_none());

        let bin_dir = root.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        assert_eq!(
            bundled_data_in_roots(packaged_roots(Some(&bin_dir))),
            Some(root.path().join("voice/persian/data"))
        );
    }
}
