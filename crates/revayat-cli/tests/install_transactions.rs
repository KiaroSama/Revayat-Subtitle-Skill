#![forbid(unsafe_code)]

#[path = "support/install_home.rs"]
mod install_home;

use anyhow::Result;
use install_home::Home;
use revayat_cli::install::{InstallArgs, distribution, files, install, transaction};
use serde_json::{Value, json};
use std::{fs, io, path::Path, time::Duration};

impl Home {
    fn args(&self, agent: &str) -> InstallArgs {
        InstallArgs {
            agent: agent.into(),
            scope: "user".into(),
            path: self.home.clone(),
            source: None,
            destination: None,
            plugin: false,
            force: false,
            dry_run: false,
            recovery_dir: None,
            recover: None,
            uninstall: false,
        }
    }

    fn run(&self, args: InstallArgs) -> Result<Value> {
        Ok(install(&self.source, &self.home, args)?)
    }
}

fn installs_agent(agent: &str, folder: &str) -> Result<()> {
    let h = Home::new()?;
    let output = h.run(h.args(agent))?;
    assert_eq!(output["state"], "installed");
    assert_eq!(output["changes"].as_array().map(Vec::len), Some(2));
    for skill in ["revayat-subtitle", "revayat-subtitle-sync"] {
        assert_eq!(
            fs::read_to_string(
                h.home
                    .join(folder)
                    .join("skills")
                    .join(skill)
                    .join("SKILL.md")
            )?,
            skill
        );
    }
    Ok(())
}

macro_rules! agents {
    ($($test:ident: $agent:literal => $folder:literal),+ $(,)?) => {$ (
        #[test]
        fn $test() -> Result<()> { installs_agent($agent, $folder) }
    )+};
}

agents! {
    claude: "claude" => ".claude", codex: "codex" => ".agents", cursor: "cursor" => ".cursor",
    kiro: "kiro" => ".kiro", cline: "cline" => ".cline", hermes: "hermes" => ".hermes",
    opencode: "opencode" => ".config/opencode", antigravity: "antigravity" => ".gemini/antigravity",
    antigravity_cli: "antigravity-cli" => ".gemini/antigravity-cli",
}

#[test]
fn all_installs_all_nine_existing_user_hosts() -> Result<()> {
    let h = Home::new()?;
    for agent in distribution::AGENTS {
        let target = distribution::destination(agent, "user", &h.home).expect("known host");
        fs::create_dir_all(target.ancestors().nth(2).expect("agent root"))?;
    }
    let report = h.run(h.args("all"))?;
    assert_eq!(report["changes"].as_array().map(Vec::len), Some(18));
    assert_eq!(report["skipped"], json!([]));
    Ok(())
}

#[test]
fn all_skips_absent_user_hosts() -> Result<()> {
    let h = Home::new()?;
    fs::create_dir(h.home.join(".claude"))?;
    let report = h.run(h.args("all"))?;
    assert_eq!(report["changes"].as_array().map(Vec::len), Some(2));
    assert_eq!(report["skipped"].as_array().map(Vec::len), Some(8));
    assert!(!h.home.join(".cursor").exists());
    Ok(())
}

#[test]
fn all_user_install_with_no_hosts_leaves_account_empty() -> Result<()> {
    let h = Home::new()?;
    assert!(h.run(h.args("all")).is_err());
    assert_eq!(fs::read_dir(&h.home)?.count(), 0);
    Ok(())
}

#[test]
fn project_all_deduplicates_shared_agent_discovery() -> Result<()> {
    let h = Home::new()?;
    let mut args = h.args("all");
    args.scope = "project".into();
    let report = h.run(args)?;
    let items = report["changes"].as_array().expect("changes");
    assert_eq!(items.len(), 14);
    assert_eq!(
        items
            .iter()
            .filter(|item| item["target"]
                .as_str()
                .is_some_and(|p| Path::new(p).ends_with(".agents/skills/revayat-subtitle")))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn dry_run_has_no_filesystem_effect() -> Result<()> {
    let h = Home::new()?;
    let mut args = h.args("claude");
    args.dry_run = true;
    let report = h.run(args)?;
    assert_eq!(report["state"], "dry-run");
    assert_eq!(report["targets"].as_array().map(Vec::len), Some(2));
    assert_eq!(fs::read_dir(&h.home)?.count(), 0);
    Ok(())
}

#[test]
fn custom_target_requires_recovery() -> Result<()> {
    let h = Home::new()?;
    let mut args = h.args("claude");
    args.destination = Some(h.home.join("custom"));
    assert!(
        h.run(args).is_err(),
        "install unexpectedly accepted no recovery root"
    );
    assert!(!h.home.join("custom").exists());
    Ok(())
}

#[test]
fn custom_target_ignores_unused_project_path() -> Result<()> {
    let h = Home::new()?;
    let mut args = h.args("claude");
    args.scope = "project".into();
    args.path = h.home.join("not a project");
    let target = h.home.join("custom");
    args.destination = Some(target.clone());
    args.recovery_dir = Some(h.holding.clone());
    assert_eq!(h.run(args)?["state"], "installed");
    assert!(target.join("SKILL.md").is_file());
    Ok(())
}

#[test]
fn p051_install_path_scope() -> Result<()> {
    let h = Home::new()?;
    let command = || {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"));
        cmd.current_dir(&h.source)
            .env("HOME", &h.home)
            .env("USERPROFILE", &h.home)
            .env("REVAYAT_LOG_DIR", h.source.join("logs"))
            .args(["install", "--agent", "claude", "--dry-run"]);
        cmd
    };
    for extra in [&[][..], &["--scope", "user", "--uninstall"]] {
        let output = command().args(["--path", "."]).args(extra).output()?;
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8(output.stderr)?.contains("--scope project"));
        assert!(output.stdout.is_empty());
    }
    for extra in [
        &["--scope", "project"][..],
        &["--scope", "project", "--path", "."][..],
    ] {
        let output = command().args(extra).output()?;
        let report: Value = serde_json::from_slice(&output.stdout)?;
        assert!(output.status.success());
        assert_eq!(
            Path::new(report["targets"][0].as_str().expect("dry-run target")),
            h.source.join(".claude/skills/revayat-subtitle")
        );
    }
    let mut implicit = h.args("claude");
    implicit.path = ".".into();
    implicit.dry_run = true;
    assert_eq!(h.run(implicit)?["state"], "dry-run");
    let output = command()
        .args(["--path", "unused", "--destination"])
        .arg(h.home.join("custom"))
        .arg("--recovery-dir")
        .arg(&h.holding)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_dir(&h.home)?.count(), 0);
    assert!(!h.holding.exists());
    Ok(())
}

#[test]
fn p088_single_binary_payload() -> Result<()> {
    let h = Home::new()?;
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root");
    let actual = distribution::payloads(checkout, true, false)?;
    for (source, relative) in &actual[distribution::NAME] {
        if !relative.starts_with("bin") {
            let copy = h.source.join(relative);
            fs::create_dir_all(copy.parent().expect("fixture parent"))?;
            fs::copy(source, copy)?;
        }
    }
    let main = h.source.join("skills/revayat-subtitle");
    fs::write(main.join("obsolete.py"), b"not a distribution file")?;
    fs::create_dir(h.source.join("bin"))?;
    let suffix = std::env::consts::EXE_SUFFIX;
    let binary = format!("revayat-subtitle{suffix}");
    let binary_path = Path::new("bin").join(&binary);
    for step in 0..=2 {
        if step == 1 {
            fs::write(h.source.join(&binary_path), b"primary")?;
        } else if step == 2 {
            fs::write(h.source.join(format!("bin/subsync{suffix}")), b"retired")?;
        }
        for plugin in [false, true] {
            let target = h
                .home
                .join(format!("installed-{step}-{plugin}"))
                .join(distribution::NAME);
            let plan = transaction::plan_install(
                &h.source,
                std::slice::from_ref(&target),
                plugin,
                false,
                Some(&h.holding),
                !plugin,
            )?;
            transaction::execute_plan(plan, &h.home)?;
            let skill = if plugin {
                target.join("skills/revayat-subtitle")
            } else {
                target.clone()
            };
            for asset in [
                "SKILL.md",
                "LICENSE",
                "assets/fonts/BKOODB.TTF",
                "assets/fonts/NOTICE.txt",
            ] {
                assert_eq!(fs::read(skill.join(asset))?, fs::read(main.join(asset))?);
            }
            for writing in [
                "persian",
                "persian-writing",
                "ux-writing",
                "avoid-ai-writing",
            ] {
                let dst = if plugin {
                    target.join("skills").join(writing)
                } else {
                    target.with_file_name(writing)
                };
                assert_eq!(
                    fs::read(dst.join("SKILL.md"))?,
                    fs::read(h.source.join("skills").join(writing).join("SKILL.md"))?
                );
            }
            assert!(!skill.join("obsolete.py").exists());
            if plugin {
                assert_eq!(
                    fs::read(target.join("LICENSE"))?,
                    fs::read(h.source.join("LICENSE"))?
                );
            }
            let sync = if plugin {
                target.join("skills").join(distribution::SYNC)
            } else {
                target.with_file_name(distribution::SYNC)
            };
            assert_eq!(
                fs::read(sync.join("SKILL.md"))?,
                fs::read(
                    h.source
                        .join("skills")
                        .join(distribution::SYNC)
                        .join("SKILL.md")
                )?
            );
            if step == 0 {
                assert!(!target.join("bin").exists());
            } else {
                assert_eq!(fs::read(target.join(&binary_path))?, b"primary");
                assert_eq!(fs::read_dir(target.join("bin"))?.count(), 1);
            }
        }
    }
    Ok(())
}

#[test]
fn recovery_under_skills_is_refused_before_discovery_changes() -> Result<()> {
    let h = Home::new()?;
    let mut args = h.args("claude");
    args.destination = Some(h.home.join("custom"));
    args.recovery_dir = Some(h.home.join("skills/backup"));
    args.dry_run = true;
    assert!(h.run(args).is_err());
    assert_eq!(fs::read_dir(&h.home)?.count(), 0);
    Ok(())
}

#[test]
fn distribution_destination_overlap_is_refused() -> Result<()> {
    let h = Home::new()?;
    let target = h.source.join("skills/revayat-subtitle");
    assert!(h.plan(std::slice::from_ref(&target), true).is_err());
    assert_eq!(
        fs::read_to_string(target.join("SKILL.md"))?,
        "revayat-subtitle"
    );
    Ok(())
}

#[test]
fn replaced_agent_ancestor_is_not_adopted() -> Result<()> {
    let h = Home::new()?;
    let parent = h.home.join("new-host");
    let target = parent.join("skill");
    let plan = h.plan(std::slice::from_ref(&target), false)?;
    fs::create_dir(&parent)?;
    fs::write(parent.join("user-owned"), b"untouched")?;
    assert!(transaction::execute_plan(plan, &h.home).is_err());
    assert_eq!(fs::read(parent.join("user-owned"))?, b"untouched");
    assert!(!target.exists());
    Ok(())
}

#[test]
fn unsafe_late_target_keeps_earlier_host_uninstalled() -> Result<()> {
    let h = Home::new()?;
    let early = h.home.join("early");
    let late = h.home.join("late");
    fs::write(&late, b"user file")?;
    assert!(h.plan(&[early.clone(), late.clone()], true).is_err());
    assert!(!early.exists());
    assert_eq!(fs::read(late)?, b"user file");
    Ok(())
}

#[test]
fn stdlib_lock_contention_fails_fast_and_does_not_unlink() -> Result<()> {
    let h = Home::new()?;
    let (owner, initial) = files::lock_owner(&h.home)?;
    let lock_path = owner.join("owner.lock");
    let stable = files::identity(&lock_path)?;
    drop(initial);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)?;
    lock.try_lock()?;
    let mut args = h.args("claude");
    args.recovery_dir = Some(h.holding.clone());
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let task = scope.spawn(|| send.send(h.run(args)));
        let attempted = receive.recv_timeout(Duration::from_secs(5));
        drop(lock);
        task.join()
            .expect("installation thread")
            .expect("test receiver");
        let error = attempted
            .expect("installation must fail without waiting for the lock")
            .expect_err("installer must not take the held lock");
        assert!(error.to_string().contains("holds the OS lock"), "{error}");
    });
    assert!(!h.home.join(".claude").exists());
    assert_eq!(h.run(h.args("claude"))?["state"], "installed");
    assert_eq!(files::identity(&lock_path)?, stable);
    Ok(())
}

#[test]
fn force_keeps_discoverable_backup_outside_active_skills() -> Result<()> {
    let h = Home::new()?;
    let target = h.home.join(".claude/skills/revayat-subtitle");
    fs::create_dir_all(target.join("empty"))?;
    fs::write(target.join("SKILL.md"), b"old custom skill\r\n")?;
    fs::write(target.join("custom.bin"), [0, 255, 1])?;
    let mut args = h.args("claude");
    args.force = true;
    let report = h.run(args)?;
    let backup = Path::new(report["changes"][0]["backup"].as_str().expect("old backup"));
    assert!(!backup.starts_with(target.parent().expect("skills parent")));
    assert_eq!(fs::read(backup.join("custom.bin"))?, [0, 255, 1]);
    assert_eq!(fs::read(backup.join("SKILL.md"))?, b"old custom skill\r\n");
    assert!(backup.join("empty").is_dir());
    assert_eq!(
        fs::read_to_string(target.join("SKILL.md"))?,
        "revayat-subtitle"
    );
    Ok(())
}

#[test]
fn no_force_preserves_user_tree_and_force_retries() -> Result<()> {
    let h = Home::new()?;
    let target = h.home.join(".claude/skills/revayat-subtitle");
    fs::create_dir_all(&target)?;
    fs::write(target.join("SKILL.md"), b"local edits")?;
    assert!(h.run(h.args("claude")).is_err());
    assert_eq!(fs::read(target.join("SKILL.md"))?, b"local edits");
    let mut force = h.args("claude");
    force.force = true;
    assert_eq!(h.run(force)?["state"], "installed");
    Ok(())
}

fn link_dir(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new(
            std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()),
        )
        .args(["/d", "/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ))
        }
    }
}

#[test]
fn linked_destination_is_refused_without_touching_referent() -> Result<()> {
    let h = Home::new()?;
    let outside = h.home.join("referent");
    let link = h.home.join("linked");
    fs::create_dir(&outside)?;
    fs::write(outside.join("user"), b"keep")?;
    link_dir(&outside, &link)?;
    assert!(h.plan(&[link], true).is_err());
    assert_eq!(fs::read(outside.join("user"))?, b"keep");
    Ok(())
}

#[test]
fn linked_ancestor_of_missing_destination_is_refused() -> Result<()> {
    let h = Home::new()?;
    let outside = h.home.join("referent");
    let link = h.home.join("linked");
    fs::create_dir(&outside)?;
    link_dir(&outside, &link)?;
    assert!(h.plan(&[link.join("new")], false).is_err());
    assert_eq!(fs::read_dir(outside)?.count(), 0);
    Ok(())
}

#[test]
fn install_distribution_drops_legacy_executables() -> Result<()> {
    let h = Home::new()?;
    let skill = h.source.join("skills/revayat-subtitle");
    for name in ["legacy.py", "legacy.ps1", "legacy.sh", "legacy.PY"] {
        fs::write(skill.join(name), b"legacy")?;
    }
    fs::write(skill.join("terms.tsv"), b"term\tvalue\n")?;
    let manifest = distribution::payloads(&h.source, false, true)?;
    let names: Vec<_> = manifest["revayat-subtitle"]
        .iter()
        .map(|(_, path)| path.as_path())
        .collect();
    assert_eq!(names, [Path::new("SKILL.md"), Path::new("terms.tsv")]);
    Ok(())
}
