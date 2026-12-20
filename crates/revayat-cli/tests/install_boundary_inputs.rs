#![forbid(unsafe_code)]

#[path = "support/install_home.rs"]
mod install_home;

use anyhow::Result;
use install_home::Home;
use revayat_cli::install::{InstallArgs, distribution, files, install, journal, transaction};
use serde_json::{Value, json};
use std::{fs, io};

#[test]
fn programmatic_install_rejects_invalid_scope_agent_and_recovery_combinations() -> Result<()> {
    let h = Home::new()?;
    let args = || InstallArgs {
        agent: "codex".into(),
        scope: "project".into(),
        path: h.home.clone(),
        source: None,
        destination: None,
        plugin: false,
        force: false,
        dry_run: false,
        recovery_dir: None,
        recover: None,
        uninstall: false,
    };
    for (input, expected) in [
        (
            InstallArgs {
                scope: "unknown".into(),
                ..args()
            },
            "Installation scope",
        ),
        (
            InstallArgs {
                agent: "unknown".into(),
                ..args()
            },
            "Unknown installation agent",
        ),
        (
            InstallArgs {
                plugin: true,
                recovery_dir: Some(h.holding.clone()),
                ..args()
            },
            "requires --destination and --recovery-dir",
        ),
        (
            InstallArgs {
                recover: Some(h.holding.join("transaction.json")),
                dry_run: true,
                recovery_dir: Some(h.holding.clone()),
                ..args()
            },
            "--recover needs --recovery-dir and cannot combine installation flags",
        ),
    ] {
        let error =
            install(&h.source, &h.home, input).expect_err("invalid install requests must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains(expected), "{error}");
        assert_eq!(fs::read_dir(&h.home)?.count(), 0);
        assert!(!h.holding.exists());
    }
    Ok(())
}

#[test]
fn nested_destinations_refuse_the_entire_plan_before_creating_recovery() -> Result<()> {
    let h = Home::new()?;
    let outer = h.home.join(".agents/skills/revayat-subtitle");
    let inner = outer.join("nested-install");
    let error = h
        .plan(&[outer.clone(), inner], false)
        .expect_err("nested destinations overlap");
    assert!(error.to_string().contains("targets overlap each other"));
    assert!(!outer.exists());
    assert!(!h.holding.exists());
    assert_eq!(fs::read_dir(&h.home)?.count(), 0);
    let payloads = distribution::payloads(&h.source, false, false)?;
    assert!(
        transaction::plan_with_payloads(&h.source, &[], false, Some(&h.holding), payloads).is_err()
    );
    assert!(!h.holding.exists());
    Ok(())
}

#[test]
fn file_manifest_refuses_invalid_sizes_and_duplicate_or_escaping_paths() -> Result<()> {
    let h = Home::new()?;
    let authored = h.source.join("skills/revayat-subtitle/SKILL.md");
    let manifest = files::tree_manifest(&h.source.join("skills/revayat-subtitle"))?;
    let expected = fs::read(&authored)?;
    let fingerprint = manifest["files"]["SKILL.md"].clone();
    let cases = [
        (json!({"files":[],"directories":[]}), "entry limit"),
        (
            json!({"files":{"SKILL.md":fingerprint},"directories":["SKILL.md"]}),
            "Duplicate",
        ),
        (
            json!({"files":{"../SKILL.md":fingerprint},"directories":[]}),
            "relative path",
        ),
        (
            json!({"files":{"SKILL.md":[-1, fingerprint[1]]},"directories":[]}),
            "fingerprint",
        ),
        (
            json!({"files":{"SKILL.md":[1,"invalid"]},"directories":[]}),
            "fingerprint",
        ),
        (
            json!({"files":{"SKILL.md":fingerprint},"directories":[],"executables":[]}),
            "execute-bit manifest",
        ),
    ];
    for (case, expected_error) in cases {
        let error = files::validate_manifest(&case).expect_err("malformed manifest must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains(expected_error),
            "{case}: {error}"
        );
    }
    assert_eq!(fs::read(&authored)?, expected);
    Ok(())
}

#[test]
fn disposition_inventory_distinguishes_absent_stage_from_malformed_authority() -> Result<()> {
    let h = Home::new()?;
    let disposed = h.holding.join("disposed");
    let stage = h.holding.join("stage");
    let mut data = json!({"records":[{"disposal":disposed,"stage":stage}]});
    assert!(!journal::disposals_pending(&data)?);
    fs::create_dir_all(&stage)?;
    assert!(journal::disposals_pending(&data)?);
    data["records"][0]["disposal"] = json!("\0");
    assert!(journal::disposals_pending(&data).is_err());
    data["records"] = Value::Null;
    assert!(journal::disposals_pending(&data).is_err());
    assert!(journal::records(&json!({"records":[]})).is_err());
    assert!(stage.is_dir());
    Ok(())
}

#[cfg(unix)]
#[test]
fn manifest_and_force_plan_refuse_non_utf8_relative_paths() -> Result<()> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

    let h = Home::new()?;
    let installed = h.home.join(".agents/skills/revayat-subtitle");
    fs::create_dir_all(&installed)?;
    let non_utf8 = OsString::from_vec(b"donor-\xff.srt".to_vec());
    let authored = installed.join(&non_utf8);
    fs::write(&authored, b"preserve this file")?;
    let error = files::tree_manifest(&installed).expect_err("tree with unrepresentable path");
    assert!(error.to_string().contains("Installation path is not UTF-8"));
    let error = distribution::distribution_manifest(&[(authored.clone(), PathBuf::from(non_utf8))])
        .expect_err("bundle with unrepresentable path");
    assert!(error.to_string().contains("Distribution path is not UTF-8"));
    let plan = h.plan(&[installed], true)?;
    let error = transaction::execute_plan(plan, &h.home).expect_err("unsafe prior tree");
    assert!(
        error.to_string().contains("Installation path is not UTF-8"),
        "{error}"
    );
    assert_eq!(fs::read(&authored)?, b"preserve this file");
    Ok(())
}
