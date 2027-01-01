use super::{TEXT_LIMIT, core_error, write_json};
use crate::cli::{LintArgs, LookupArgs};
use anyhow::{Result, anyhow, ensure};
use revayat_core::{
    lookup as terminology, persian_lint,
    process_control::cancel_requested,
    runtime::{diagnostic::redact, files},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, ErrorKind, Read, Seek, Write},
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

fn read_text_file(path: &Path) -> Result<(String, same_file::Handle, fs::Permissions)> {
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
    let file = same_file::Handle::from_file(files::open_artifact(path)?)?;
    let permissions = file.as_file().metadata()?.permissions();
    let mut bytes = Vec::new();
    file.as_file()
        .take(TEXT_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= TEXT_LIMIT,
        "Text input exceeds the supported byte limit"
    );
    Ok((String::from_utf8(bytes)?, file, permissions))
}

fn check_lint_cancelled() -> Result<()> {
    ensure!(
        !cancel_requested(),
        "Lint cancelled. Remaining inputs were skipped"
    );
    Ok(())
}

fn replace_text(
    path: &Path,
    text: &str,
    original: &str,
    identity: same_file::Handle,
    permissions: fs::Permissions,
    before_replace: impl FnOnce() -> Result<()>,
) -> Result<()> {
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
    tempfile.as_file().set_permissions(permissions.clone())?;
    tempfile.as_file().sync_all()?;
    before_replace()?;
    let (current, current_identity, current_permissions) = read_text_file(path)?;
    ensure!(
        current_identity == identity && current == original && current_permissions == permissions,
        "Text input changed before replacing: {}",
        path.display()
    );
    drop(current_identity);
    drop(identity);
    check_lint_cancelled()?;
    tempfile.persist(path)?;
    revayat_core::publication::sync_directory_path(parent)?;
    Ok(())
}

pub(super) fn lint(args: LintArgs) -> Result<i32> {
    lint_with(args, files::MAX_JSON_BYTES, |_| Ok(()))
}

struct ReportSpool {
    file: fs::File,
    remaining: u64,
}

impl Write for ReportSpool {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other(
                "Lint JSON report exceeds the supported byte limit",
            ));
        }
        let written = self.file.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn lint_with(
    args: LintArgs,
    report_limit: u64,
    before_replace: impl Fn(&Path) -> Result<()>,
) -> Result<i32> {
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
    let multiple = inputs.len() > 1;
    let mut reports = if args.json {
        Some(ReportSpool {
            file: tempfile::tempfile()?,
            remaining: report_limit,
        })
    } else {
        None
    };
    if multiple && let Some(spool) = &mut reports {
        spool.write_all(b"[")?;
    }
    let mut has_findings = false;
    for (index, path) in inputs.iter().enumerate() {
        check_lint_cancelled()?;
        let (text, original_file) = if path == &stdin {
            (read_text(path)?, None)
        } else {
            let (text, identity, permissions) = read_text_file(path)?;
            (text, args.in_place.then_some((identity, permissions)))
        };
        let lint_options = super::lint_media::MediaLintOptions {
            digits: &args.digits,
            strip_kashida: args.strip_kashida,
            keep_kashida: args.keep_kashida,
            unicode_ellipsis: args.unicode_ellipsis,
            keep_ellipsis: args.keep_ellipsis,
        };
        let normalized =
            super::lint_media::normalize(path, &text, &lint_options).map_err(core_error)?;
        let fixed = &normalized.text;
        let stats = &normalized.stats;
        let total = stats.values().sum::<usize>();
        let suggestions =
            super::lint_media::suggestions(path, if args.fix { fixed } else { &text }, args.style)
                .map_err(core_error)?;
        if args.fix {
            if let Some((identity, permissions)) = original_file {
                if *fixed != text {
                    replace_text(path, fixed, &text, identity, permissions, || {
                        before_replace(path)
                    })?;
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
        let changes =
            persian_lint::line_changes(Value::String(text), Value::String(normalized.text))
                .map_err(core_error)?;
        has_findings |= total > 0 || !suggestions.is_empty();
        if let Some(spool) = &mut reports {
            #[derive(serde::Serialize)]
            struct Report<'a> {
                stats: &'a BTreeMap<String, usize>,
                changes: &'a Value,
                suggestions: &'a [Value],
                #[serde(skip_serializing_if = "Option::is_none")]
                file: Option<std::borrow::Cow<'a, str>>,
            }
            if multiple && index != 0 {
                spool.write_all(b",\n")?;
            }
            serde_json::to_writer_pretty(
                spool,
                &Report {
                    stats,
                    changes: &changes,
                    suggestions: &suggestions,
                    file: multiple.then(|| path.to_string_lossy()),
                },
            )?;
        } else {
            let mut stdout = io::stdout().lock();
            if inputs.len() > 1 {
                writeln!(stdout, "{}:", redact(&path.to_string_lossy()))?;
            }
            lint_report(&mut stdout, stats, total, &changes, &suggestions)?;
        }
    }
    if let Some(mut spool) = reports {
        if multiple {
            spool.write_all(b"]")?;
        }
        spool.write_all(b"\n")?;
        spool.file.rewind()?;
        check_lint_cancelled()?;
        io::copy(&mut spool.file, &mut io::stdout().lock())?;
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
    if changes.len() > 40 {
        writeln!(
            out,
            "  {} additional line(s) hidden. Rerun with --json to see all entries.",
            changes.len() - 40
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
        if suggestions.len() > 30 {
            writeln!(
                out,
                "  {} additional suggestion(s) hidden. Rerun with --json to see all entries.",
                suggestions.len() - 30
            )?;
        }
    }
    Ok(())
}

const BANKS: [(&str, &str, &str); 2] = [
    ("idioms", "idioms.tsv", "IDIOMS"),
    ("glossary", "glossary.tsv", "GLOSSARY / COLLOCATIONS"),
];

fn bundled_data_in_roots<'a>(roots: impl IntoIterator<Item = &'a Path>) -> Option<PathBuf> {
    roots
        .into_iter()
        .flat_map(|root| {
            [
                root.join("skills/persian"),
                root.join("skills/persian-writing"),
                root.join("persian"),
                root.join("persian-writing"),
                root.join("voice/native/persian"),
                root.join("voice/native/persian-writing"),
            ]
        })
        .flat_map(|root| [root.join("scripts/data"), root.join("data")])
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
    let roots =
        revayat_core::runtime::assets::packaged_roots(executable.as_deref().and_then(Path::parent))
            .into_iter()
            .chain(Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().take(3));
    #[cfg(not(debug_assertions))]
    let roots =
        revayat_core::runtime::assets::packaged_roots(executable.as_deref().and_then(Path::parent));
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
    use super::{bundled_data_in_roots, is_windows_reserved_device_name, lint_with};
    use crate::cli::LintArgs;
    use anyhow::Result;
    use revayat_core::runtime::assets::packaged_roots;
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process::Command,
    };

    fn lint_args(files: Vec<PathBuf>) -> LintArgs {
        LintArgs {
            check: false,
            fix: true,
            in_place: true,
            json: false,
            style: false,
            digits: "persian".into(),
            strip_kashida: false,
            keep_kashida: false,
            unicode_ellipsis: false,
            keep_ellipsis: false,
            files,
        }
    }

    #[test]
    fn p055_guard_in_place_lint() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("text.txt");
        let transferred = root.path().join("original.txt");
        let original = "كي كی";
        for change in ["bytes", "identity", "permissions", "unchanged"] {
            fs::write(&file, original)?;
            let old_permissions = fs::metadata(&file)?.permissions();
            let result = lint_with(lint_args(vec![file.clone()]), 1000, |path| {
                match change {
                    "bytes" => fs::write(path, "لي كی")?,
                    "identity" => {
                        fs::rename(path, &transferred)?;
                        fs::write(path, original)?;
                    }
                    "permissions" => {
                        let mut permissions = old_permissions.clone();
                        permissions.set_readonly(true);
                        fs::set_permissions(path, permissions)?;
                    }
                    _ => (),
                }
                Ok(())
            });
            if change == "unchanged" {
                assert_eq!(result?, 0);
                assert_eq!(fs::read_to_string(&file)?, "کی کی");
            } else {
                assert!(
                    result
                        .expect_err("replacement must refuse a changed file")
                        .to_string()
                        .contains("changed before replacing")
                );
                assert_eq!(
                    fs::read_to_string(&file)?,
                    if change == "bytes" {
                        "لي كی"
                    } else {
                        original
                    }
                );
                assert_eq!(
                    fs::metadata(&file)?.permissions().readonly(),
                    change == "permissions"
                );
            }
            if change == "identity" {
                fs::remove_file(&transferred)?;
            }
            fs::set_permissions(&file, old_permissions)?;
            assert_eq!(fs::read_dir(root.path())?.count(), 1);
        }
        Ok(())
    }

    #[test]
    fn p082_cancel_lint() -> Result<()> {
        const ROLE: &str = "REVAYAT_TEST_LINT_CANCEL";
        if let Ok(role) = std::env::var(ROLE) {
            let root = tempfile::tempdir()?;
            let files = ["a", "b", "c"].map(|label| root.path().join(label));
            for file in &files {
                fs::write(file, "كي")?;
            }
            if role == "first" {
                revayat_core::process_control::request_cancel();
            }
            let result = lint_with(lint_args(files.to_vec()), 1000, |path| {
                if path == files[1] {
                    revayat_core::process_control::request_cancel();
                }
                Ok(())
            });
            assert!(
                result
                    .expect_err("batch should stop")
                    .to_string()
                    .contains("Remaining inputs were skipped")
            );
            assert_eq!(
                fs::read_to_string(&files[0])?,
                if role == "first" { "كي" } else { "کی" }
            );
            assert_eq!(fs::read_to_string(&files[1])?, "كي");
            assert_eq!(fs::read_to_string(&files[2])?, "كي");
            assert_eq!(fs::read_dir(root.path())?.count(), 3);
            assert_eq!(
                crate::run_from(["revayat-subtitle", "lint", "--check"]),
                130
            );
            return Ok(());
        }
        for role in ["first", "second"] {
            let output = Command::new(env::current_exe()?)
                .arg("p082_cancel_lint")
                .env(ROLE, role)
                .output()?;
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
        Ok(())
    }

    #[test]
    fn p113_spool_budget() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("changes.txt");
        fs::write(&path, "كي\n")?;
        let mut args = lint_args(vec![path.clone(), path]);
        args.fix = false;
        args.in_place = false;
        args.json = true;
        let err = lint_with(args, 10, |_| Ok(())).expect_err("test budget must be enforced");
        assert!(err.to_string().contains("report exceeds"), "{err}");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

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
    fn packaged_lookup_finds_custom_destination_voice_bank() -> Result<()> {
        let root = tempfile::tempdir()?;
        let bin = root.path().join("bin");
        fs::create_dir_all(&bin)?;
        let data = root.path().join("voice/native/persian/scripts/data");
        fs::create_dir_all(&data)?;
        fs::write(data.join("idioms.tsv"), "test\tآزمون\t\n")?;
        assert_eq!(bundled_data_in_roots(packaged_roots(Some(&bin))), Some(data));
        Ok(())
    }

    #[test]
    fn packaged_lookup_bank_search_ignores_unbundled_ancestors() {
        let root = tempfile::tempdir().expect("temp dir");
        let decoy = root.path().join("skills/persian/data/idioms.tsv");
        fs::create_dir_all(decoy.parent().expect("parent")).expect("create decoy dir");
        fs::write(&decoy, "decoy\tبدل\t\n").expect("write decoy");
        let isolated = root.path().join("tools");
        fs::create_dir_all(&isolated).expect("create isolated dir");
        assert!(bundled_data_in_roots(packaged_roots(Some(&isolated))).is_none());

        let bin_dir = root.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        assert_eq!(
            bundled_data_in_roots(packaged_roots(Some(&bin_dir))),
            Some(root.path().join("skills/persian/data"))
        );
    }
}
