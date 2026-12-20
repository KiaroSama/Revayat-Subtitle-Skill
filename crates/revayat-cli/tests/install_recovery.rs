#![forbid(unsafe_code)]

#[path = "support/install_home.rs"]
mod install_home;

use anyhow::{Result, ensure};
use install_home::Home;
use revayat_cli::install::{files, journal, recovery, registry, transaction};
use serde_json::{Value, json};
use std::{fs, io, path::PathBuf};

struct Interrupted {
    _lock: fs::File,
    h: Home,
    owner: PathBuf,
    journal: PathBuf,
    target: PathBuf,
    stage: PathBuf,
    backup: PathBuf,
    disposal: PathBuf,
    data: Value,
}

impl Interrupted {
    fn new(published: bool) -> Result<Self> {
        let h = Home::new()?;
        let (owner, lock) = files::lock_owner(&h.home)?;
        let id = "0123456789abcdef0123456789abcdef";
        let tx = h.holding.join(format!("transaction-{id}"));
        let target = h.home.join("host").join("skill");
        let stage = tx.join("new-0000");
        let backup = tx.join("old-0000");
        let disposal = tx.join("dispose-0000");
        let journal = tx.join("journal.json");
        fs::create_dir_all(backup.join("empty"))?;
        fs::write(backup.join("SKILL.md"), b"old\r\n")?;
        let host = target.parent().expect("host parent");
        fs::create_dir(host)?;
        fs::create_dir(host.join("unrelated-empty"))?;
        let new = if published { &target } else { &stage };
        fs::create_dir(new)?;
        fs::write(new.join("SKILL.md"), b"new")?;
        let ancestors: serde_json::Map<String, Value> = tx
            .ancestors()
            .chain(host.ancestors())
            .map(|p| Ok((p.to_string_lossy().into_owned(), json!(files::identity(p)?))))
            .collect::<io::Result<_>>()?;
        let data = json!({"version":1,"id":id,"owner":files::safe_path(&h.home, true)?,"recovery":h.holding,"state":"staged",
            "records":[{"target":target,"stage":stage,"backup":backup,"disposal":disposal,
                "previous_id":files::identity(&backup)?,"stage_id":files::identity(new)?,
                "old":files::tree_manifest(&backup)?,"new":files::tree_manifest(new)?,
                "phase":if published {"published"} else {"old-moved"}}],"ancestors":ancestors});
        files::write_json(&journal, &data)?;
        registry::register(&owner, &journal)?;
        Ok(Self {
            h,
            owner,
            _lock: lock,
            journal,
            target,
            stage,
            backup,
            disposal,
            data,
        })
    }

    fn recover(&self) -> io::Result<bool> {
        recovery::recover_owned(&self.journal, &self.h.holding, &self.owner, &self.h.home)
    }

    fn old_is_restored(&self) -> Result<()> {
        assert_eq!(fs::read(self.target.join("SKILL.md"))?, b"old\r\n");
        assert!(self.target.join("empty").is_dir());
        assert!(self.target.with_file_name("unrelated-empty").is_dir());
        assert!(!self.backup.exists());
        assert!(!self.stage.exists());
        assert!(!self.disposal.exists());
        assert_eq!(
            journal::load_journal(&self.journal, &self.h.home)?["state"],
            "restored"
        );
        Ok(())
    }
}

#[test]
fn p056_protect_recovery_content() -> Result<()> {
    let tx = Interrupted::new(false)?;
    let changed = tx.stage.join("SKILL.md");
    fs::write(&changed, b"edit")?;
    let error = tx.recover().expect_err("changed completed stage");
    assert!(error.to_string().contains(&*tx.stage.to_string_lossy()));
    assert_eq!(fs::read(&changed)?, b"edit");
    assert!(tx.backup.is_dir());
    assert!(registry::registered(&tx.owner, &tx.journal)?.active);
    fs::write(changed, b"new")?;
    assert!(tx.recover()?);
    assert!(tx.recover()?);
    tx.old_is_restored()?;

    let mut partial = Interrupted::new(false)?;
    partial.data["records"][0]["phase"] = json!("staging");
    registry::save_journal(&partial.owner, &partial.journal, &partial.data)?;
    fs::remove_file(partial.stage.join("SKILL.md"))?;
    assert!(partial.recover()?);
    partial.old_is_restored()?;

    let mut cleanup = Interrupted::new(true)?;
    fs::rename(&cleanup.target, &cleanup.disposal)?;
    fs::rename(&cleanup.backup, &cleanup.target)?;
    cleanup.data["state"] = json!("restored");
    cleanup.data["records"][0]["phase"] = json!("restored");
    registry::save_journal(&cleanup.owner, &cleanup.journal, &cleanup.data)?;
    let extra = cleanup.disposal.join("user-edit");
    fs::write(&extra, b"keep")?;
    assert!(
        cleanup
            .recover()
            .expect_err("foreign disposal contents")
            .to_string()
            .contains(&*cleanup.disposal.to_string_lossy())
    );
    assert_eq!(fs::read(&extra)?, b"keep");
    assert!(registry::registered(&cleanup.owner, &cleanup.journal)?.active);
    fs::remove_file(extra)?;
    fs::remove_file(cleanup.disposal.join("SKILL.md"))?;
    assert!(cleanup.recover()?);
    cleanup.old_is_restored()
}

#[test]
fn recovery_after_old_move_restores_bytes_and_empty_directories() -> Result<()> {
    let tx = Interrupted::new(false)?;
    assert!(!tx.target.exists());
    assert!(tx.recover()?);
    tx.old_is_restored()
}

#[test]
fn recovery_after_publication_restores_old_and_reclaims_new() -> Result<()> {
    let tx = Interrupted::new(true)?;
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"new");
    assert!(tx.recover()?);
    tx.old_is_restored()
}

#[test]
fn interrupted_quarantine_move_is_restartable() -> Result<()> {
    let tx = Interrupted::new(true)?;
    let interrupted =
        recovery::restore_with(&tx.journal, &tx.owner, &tx.h.home, true, |from, to| {
            files::move_owned(from, to)?;
            Err(io::Error::other("interrupted after rename"))
        });
    assert_eq!(
        interrupted.expect_err("failure injection").to_string(),
        "interrupted after rename"
    );
    assert!(!tx.target.exists());
    assert!(tx.disposal.is_dir());
    assert!(tx.recover()?);
    tx.old_is_restored()
}

#[test]
fn foreign_recovery_root_refuses_without_moving_trees() -> Result<()> {
    let tx = Interrupted::new(true)?;
    assert!(
        recovery::recover_owned(&tx.journal, &tx.h.home.join("other"), &tx.owner, &tx.h.home)
            .is_err()
    );
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"old\r\n");
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"new");
    Ok(())
}

#[test]
fn valid_but_rewritten_journal_is_not_authoritative() -> Result<()> {
    let mut tx = Interrupted::new(true)?;
    tx.data["records"][0]["phase"] = json!("new-intent");
    files::write_json(&tx.journal, &tx.data)?;
    assert!(journal::load_journal(&tx.journal, &tx.h.home).is_ok());
    assert!(tx.recover().is_err());
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"new");
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"old\r\n");
    Ok(())
}

#[test]
fn modified_backup_cannot_be_restored() -> Result<()> {
    let tx = Interrupted::new(true)?;
    fs::write(tx.backup.join("SKILL.md"), b"foreign")?;
    assert!(tx.recover().is_err());
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"new");
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"foreign");
    Ok(())
}

#[test]
fn foreign_stage_identity_cannot_be_removed() -> Result<()> {
    let tx = Interrupted::new(false)?;
    fs::rename(&tx.stage, tx.stage.with_extension("owned"))?;
    fs::create_dir(&tx.stage)?;
    fs::write(tx.stage.join("SKILL.md"), b"foreign")?;
    let error = tx
        .recover()
        .expect_err("foreign stage must not be treated as owned");
    assert!(error.to_string().contains("staging identity"));
    assert!(!tx.target.exists());
    assert_eq!(fs::read(tx.stage.join("SKILL.md"))?, b"foreign");
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"old\r\n");
    Ok(())
}

#[test]
fn stage_created_before_identity_was_bound_is_preserved() -> Result<()> {
    let mut tx = Interrupted::new(false)?;
    files::move_owned(&tx.backup, &tx.target)?;
    tx.data["state"] = json!("staging");
    tx.data["records"][0]["phase"] = json!("staging");
    tx.data["records"][0]["stage_id"] = Value::Null;
    registry::save_journal(&tx.owner, &tx.journal, &tx.data)?;
    let error = tx.recover().expect_err("stage without a bound identity");
    assert!(error.to_string().contains("staging identity"));
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"old\r\n");
    assert_eq!(fs::read(tx.stage.join("SKILL.md"))?, b"new");
    Ok(())
}

#[test]
fn malformed_or_unknown_journal_fields_are_refused_at_schema_boundary() -> Result<()> {
    let tx = Interrupted::new(true)?;
    for (field, wrong) in [
        ("version", json!(99)),
        ("state", json!([])),
        ("recovery", json!({})),
    ] {
        let mut data = tx.data.clone();
        data[field] = wrong;
        files::write_json(&tx.journal, &data)?;
        assert!(
            journal::load_journal(&tx.journal, &tx.h.home).is_err(),
            "accepted malformed {field}"
        );
    }
    fs::write(&tx.journal, b"{")?;
    assert!(journal::load_journal(&tx.journal, &tx.h.home).is_err());
    assert!(files::valid_identity(&json!(["1", "f".repeat(32)])));
    assert!(!files::valid_identity(&json!(["1", "f".repeat(33)])));
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"new");
    Ok(())
}

#[test]
fn replaced_live_ancestor_refuses_active_recovery() -> Result<()> {
    let tx = Interrupted::new(false)?;
    let host = tx.target.parent().expect("host parent");
    fs::rename(host, host.with_extension("original"))?;
    fs::create_dir(host)?;
    assert!(tx.recover().is_err());
    assert!(!tx.target.exists());
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"old\r\n");
    Ok(())
}

#[test]
fn pending_interrupted_install_requires_explicit_recovery() -> Result<()> {
    let tx = Interrupted::new(false)?;
    let plan = tx.h.plan(std::slice::from_ref(&tx.target), false)?;
    let error = transaction::execute_owned(plan, &tx.owner, &tx.h.home)
        .expect_err("unfinished transaction must block overlap");
    ensure!(error.to_string().contains("explicit --recover"), "{error}");
    assert!(!tx.target.exists());
    let published = Interrupted::new(true)?;
    let plan = transaction::plan_uninstall(
        &published.h.source,
        std::slice::from_ref(&published.target),
        false,
        Some(&published.h.holding),
        false,
    )?;
    let error = transaction::execute_owned(plan, &published.owner, &published.h.home)
        .expect_err("unfinished publication blocks uninstall");
    ensure!(error.to_string().contains("explicit --recover"), "{error}");
    assert_eq!(fs::read(published.target.join("SKILL.md"))?, b"new");
    Ok(())
}

#[test]
fn recovery_does_not_uninstall_a_committed_transaction() -> Result<()> {
    let mut tx = Interrupted::new(true)?;
    tx.data["state"] = json!("committed");
    registry::save_journal(&tx.owner, &tx.journal, &tx.data)?;
    let error = tx
        .recover()
        .expect_err("committed installs cannot be recovered");
    assert!(error.to_string().contains("does not authorize uninstall"));
    assert_eq!(fs::read(tx.target.join("SKILL.md"))?, b"new");
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"old\r\n");
    Ok(())
}

#[test]
fn recovery_authorizes_only_the_two_digests_at_the_binding_boundary() -> Result<()> {
    let tx = Interrupted::new(false)?;
    let mut next = tx.data.clone();
    next["records"][0]["phase"] = json!("new-intent");
    let pending = tx.owner.join("pending.json");
    let mut signed = files::read_json(&pending)?;
    let current = files::digest(&fs::read(&tx.journal)?);
    let intended = files::digest(&files::json_bytes(&next)?);
    signed["records"][0]["digests"] = json!([current, intended]);
    use hmac::{Hmac, KeyInit, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&fs::read(tx.owner.join("registry.key"))?)?;
    mac.update(b"revayat-install-registry-v1\0");
    mac.update(&serde_json::to_vec(&signed["records"])?);
    signed["hmac"] = json!(hex::encode(mac.finalize().into_bytes()));
    files::write_json(&pending, &signed)?;
    assert_eq!(
        registry::load_registered(&tx.owner, &tx.journal, &tx.h.home)?,
        tx.data
    );
    next["records"][0]["phase"] = json!("staged");
    files::write_json(&tx.journal, &next)?;
    assert!(tx.recover().is_err());
    assert!(!tx.target.exists());
    next["records"][0]["phase"] = json!("new-intent");
    files::write_json(&tx.journal, &next)?;
    assert!(tx.recover()?);
    tx.old_is_restored()
}

#[test]
fn failed_second_restoration_leaves_the_old_backup_retryable() -> Result<()> {
    let tx = Interrupted::new(true)?;
    let error = recovery::restore_with(&tx.journal, &tx.owner, &tx.h.home, true, |from, to| {
        if from == tx.backup {
            Err(io::Error::other("old tree move blocked"))
        } else {
            files::move_owned(from, to)
        }
    })
    .expect_err("old tree move should fail");
    assert_eq!(error.to_string(), "old tree move blocked");
    assert!(!tx.target.exists());
    assert_eq!(fs::read(tx.backup.join("SKILL.md"))?, b"old\r\n");
    assert!(registry::registered(&tx.owner, &tx.journal)?.active);
    assert!(tx.recover()?);
    tx.old_is_restored()
}

#[test]
fn recovery_preflights_every_record_before_moving_any_live_tree() -> Result<()> {
    let mut tx = Interrupted::new(true)?;
    let mut second = tx.data["records"][0].clone();
    let parent = tx.journal.parent().expect("transaction directory");
    let target = tx.target.with_file_name("second skill");
    let backup = parent.join("old-0001");
    fs::create_dir(&target)?;
    fs::create_dir(&backup)?;
    fs::write(target.join("SKILL.md"), b"new second")?;
    fs::write(backup.join("SKILL.md"), b"old second")?;
    second["target"] = json!(target);
    second["stage"] = json!(parent.join("new-0001"));
    second["backup"] = json!(backup);
    second["disposal"] = json!(parent.join("dispose-0001"));
    second["previous_id"] = json!(files::identity(&backup)?);
    second["stage_id"] = json!(files::identity(&target)?);
    second["old"] = files::tree_manifest(&backup)?;
    second["new"] = files::tree_manifest(&target)?;
    tx.data["records"]
        .as_array_mut()
        .expect("journal records")
        .push(second);
    registry::save_journal(&tx.owner, &tx.journal, &tx.data)?;
    fs::write(tx.backup.join("SKILL.md"), b"changed before recovery")?;
    let error = tx
        .recover()
        .expect_err("preflight must reject the bad backup");
    assert!(error.to_string().contains("backup changed"));
    assert_eq!(fs::read(target.join("SKILL.md"))?, b"new second");
    assert_eq!(fs::read(backup.join("SKILL.md"))?, b"old second");
    assert!(!parent.join("dispose-0001").exists());
    Ok(())
}
