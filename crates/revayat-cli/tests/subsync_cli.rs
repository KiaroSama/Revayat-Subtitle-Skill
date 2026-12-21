#![forbid(unsafe_code)]

use std::process::Command;

#[test]
fn help_and_version_work_after_options() {
    for (flag, expected) in [("--help", "Usage:"), ("-V", env!("CARGO_PKG_VERSION"))] {
        let result = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
            .arg("subsync")
            .args(["--audio-stream=1", flag])
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains(expected));
    }
}

#[test]
fn legacy_option_requires_a_value_before_the_next_flag() {
    for flag in ["--version", "-V", "--help", "-h", "--in=example.srt"] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
        command.args(["subsync", "--out", flag]);
        let result = support::subsync::run(command);
        assert_eq!(result.status.code(), Some(1), "{flag}");
        assert!(result.stdout.is_empty(), "{flag}");
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains("--out requires a value"), "{flag}: {error}");
    }
}

#[allow(dead_code)]
mod support {
    pub mod subsync;
}

#[test]
fn legacy_inline_path_and_signed_number_remain_values() {
    let fixture = support::subsync::Fixture::new();
    fixture.write_subtitle("\n");
    let mut command = fixture.command();
    command.args(["--out=--version", "--max-offset-sec", "-0"]);
    let report = support::subsync::report(support::subsync::run(command));
    assert_eq!(report["subtitle_out"], "--version");
    assert!(fixture.directory.path().join("--version").is_file());
}

#[test]
fn p052_legacy_error_privacy() {
    #[cfg(unix)]
    use std::fs;
    let fixture = support::subsync::Fixture::new();
    fixture.write_subtitle("\n");
    for (unknown, expected) in [
        (
            "--synthetic=https://authored-user:authored-pass@example.invalid file password=sentinel-password Authorization: Bearer sentinel-bearer",
            "unknown option",
        ),
        ("--synthetic-plain", "--synthetic-plain"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
            .args(["subsync", unknown])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.starts_with("subsync: ") && error.contains(expected));
        assert_eq!(error.lines().count(), 1);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let helper = fixture.directory.path().join("ffmpeg");
        let sentinel = format!(
            "authored error https://url-owner:url-secret@example.invalid password=field-secret {} Authorization: Bearer header-secret",
            "é".repeat(2000)
        );
        fs::write(
            &helper,
            format!("#!/bin/sh\nprintf '%s\\n' '{sentinel}' >&2\nexit 1\n"),
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        let mut command = fixture.command_for("--video", &fixture.wav);
        command.arg("--ffmpeg").arg(helper);
        let output = support::subsync::run(command);
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        assert!(error.contains("authored error") && error.contains("[REDACTED]"));
        assert_eq!(error.lines().count(), 1);
        assert_eq!(error.trim_end().chars().count(), "subsync: ".len() + 1024);
        for hidden in ["url-owner", "url-secret", "field-secret", "header-secret"] {
            assert!(!error.contains(hidden));
        }
    }
}

#[test]
fn p116_legacy_parser_parity() {
    let fixture = support::subsync::Fixture::new();
    fixture.write_subtitle("\n");
    let root = fixture.directory.path();
    let cases: &[(&[&str], bool, bool)] = &[
        (&[], true, true),
        (
            &["--max-offset-sec=0", "--max-split-offset-ms", "0"],
            true,
            true,
        ),
        (
            &["--max-offset-sec", "600", "--max-split-offset-ms=60000"],
            true,
            true,
        ),
        (&["--max-offset-sec=-0.1"], false, false),
        (&["--max-offset-sec=600.1"], false, false),
        (&["--max-split-offset-ms=-1"], false, false),
        (&["--max-split-offset-ms=60001"], false, false),
        (
            &[
                "--snap-ms=0",
                "--lead-in-ms=0",
                "--end-adjust-ms=0",
                "--split-penalty=0",
            ],
            true,
            true,
        ),
        (
            &["--snap-ms=5000", "--lead-in-ms=500", "--end-adjust-ms=5000"],
            true,
            true,
        ),
        (&["--lead-in-ms=501"], false, false),
        (&["--snap-ms=5001"], false, false),
        (&["--end-adjust-ms=5001"], false, false),
        (&["--split-penalty=NaN"], false, false),
        (&["--split-penalty=inf"], false, false),
        (&["--split-penalty=-1"], false, false),
        (&["--snap-ms", "100", "--snap-ms", "350"], true, false),
        (&["--snap-ms", "--no-fps-search"], false, false),
    ];
    for (index, (options, legacy_ok, primary_ok)) in cases.iter().enumerate() {
        let mut bytes = Vec::new();
        for (mode, expected) in [("subsync", *legacy_ok), ("sync", *primary_ok)] {
            let path = root.join(format!("{mode}-{index}.srt"));
            let output = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
                .current_dir(root)
                .env("REVAYAT_LOG_DIR", root.join("logs"))
                .args([mode, "--wav"])
                .arg(&fixture.wav)
                .arg("--in")
                .arg(&fixture.subtitle)
                .arg("--out")
                .arg(&path)
                .args(*options)
                .output()
                .unwrap();
            assert_eq!(
                output.status.success(),
                expected,
                "{mode}, {options:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(path.exists(), expected);
            if expected {
                bytes.push(std::fs::read(path).unwrap());
            }
        }
        if bytes.len() == 2 {
            assert_eq!(bytes[0], bytes[1], "{options:?}");
        }
    }
}
