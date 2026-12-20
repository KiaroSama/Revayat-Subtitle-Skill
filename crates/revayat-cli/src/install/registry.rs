use super::{files::*, journal::*};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

pub const CAPACITY: usize = 1000;
pub const LEGACY_CAPACITY: usize = CAPACITY + 1;
const KEY: &str = "registry.key";
const REGISTRY: &str = "pending.json";
const STAGED_REGISTRY: &str = "pending.json.new";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryEntry {
    pub path: PathBuf,
    pub transaction_id: Identity,
    pub digests: Vec<String>,
    pub active: bool,
}

#[derive(Debug)]
pub struct InstallRegistry {
    pub records: Vec<RegistryEntry>,
}

impl InstallRegistry {
    pub fn load(root: &Path) -> io::Result<Self> {
        let path = safe_path(&root.join(REGISTRY), false)?;
        let current = existing(&path)?.then(|| read_json(&path)).transpose()?;
        let records = match (key(root)?, current) {
            (Some(key), Some(value)) if !value.is_array() => signed_records(value, &key)?,
            (Some(key), _) => {
                let pending = safe_path(&root.join(STAGED_REGISTRY), false)?;
                if !existing(&pending)? {
                    return Err(authentication());
                }
                let bytes = read_limited(&pending, MAX_FILE)?;
                let records = signed_records(serde_json::from_slice(&bytes)?, &key)?;
                let registry = Self::from_records(records)?;
                finish_publication(root)?;
                return Ok(registry);
            }
            (None, Some(value)) if value.is_array() => value,
            (None, None) => {
                return Ok(Self {
                    records: Vec::new(),
                });
            }
            (None, Some(_)) => return Err(authentication()),
        };
        Self::from_records(records)
    }

    fn from_records(records: Value) -> io::Result<Self> {
        let schema = || invalid("Installation pending registry is invalid; preserve state");
        if !records
            .as_array()
            .is_some_and(|r| r.len() <= LEGACY_CAPACITY)
        {
            return Err(schema());
        }
        let records: Vec<RegistryEntry> = serde_json::from_value(records).map_err(|_| schema())?;
        let mut seen = HashSet::with_capacity(records.len());
        for entry in &records {
            if !canonical(&entry.path)
                || !seen.insert(path_key(&entry.path))
                || !valid_identity(&json!(entry.transaction_id))
                || !(1..=2).contains(&entry.digests.len())
                || !entry.digests.iter().all(|s| is_hex(s, 64))
            {
                return Err(schema());
            }
        }
        Ok(Self { records })
    }

    fn save(&self, root: &Path) -> io::Result<()> {
        let records = serde_json::to_value(&self.records)?;
        let existing_key = key(root)?;
        let key = match existing_key {
            Some(key) => key,
            None => {
                let mut key = [0; 32];
                getrandom::fill(&mut key).map_err(io::Error::other)?;
                key
            }
        };
        let hmac = hex::encode(mac(&key, &records)?.finalize().into_bytes());
        let data = json_bytes(&json!({"records": records, "hmac": hmac}))?;
        if existing_key.is_none() {
            write_bytes(&root.join(STAGED_REGISTRY), &data, true)?;
            write_bytes(&root.join(KEY), &key, false)?;
            finish_publication(root)
        } else {
            write_bytes(&root.join(REGISTRY), &data, true)
        }
    }

    fn entry_index(&self, journal: &Path) -> io::Result<usize> {
        self.records
            .iter()
            .position(|row| row.path == journal)
            .ok_or_else(changed)
    }

    fn verify(&self, journal: &Path) -> io::Result<(usize, String, Vec<u8>)> {
        let journal = safe_path(journal, false)?;
        let i = self.entry_index(&journal)?;
        let parent = journal.parent().ok_or_else(changed)?;
        let bytes = read_limited(&journal, MAX_FILE)?;
        let observed = digest(&bytes);
        let entry = &self.records[i];
        if identity(parent)? != entry.transaction_id || !entry.digests.contains(&observed) {
            return Err(changed());
        }
        Ok((i, observed, bytes))
    }

    fn load_journal(&self, journal: &Path, home: &Path) -> io::Result<Value> {
        let (_, _, bytes) = self.verify(journal)?;
        validate_journal(
            &safe_path(journal, false)?,
            home,
            serde_json::from_slice(&bytes)?,
        )
    }

    fn can_retire(
        &self,
        entry: &RegistryEntry,
        home: &Path,
        seen: &mut HashSet<PathBuf>,
    ) -> io::Result<bool> {
        if !existing(&safe_path(&entry.path, false)?)? {
            return Ok(!entry.active);
        }
        let data = self.load_journal(&entry.path, home)?;
        if data["state"] == "committed" {
            let mut protected = false;
            for record in records(&data)? {
                let target = path(&record["target"])?;
                if seen.insert(path_key(target)) && existing(target).unwrap_or(true) {
                    protected = true;
                }
            }
            return Ok(!entry.active && !protected);
        }
        Ok(!entry.active && data["state"] == "restored" && !disposals_pending(&data)?)
    }

    fn evict_one(&mut self, home: &Path, preserve: Option<&Path>) -> bool {
        let mut seen = HashSet::new();
        let mut oldest = None;
        // Read newest first to retain the committed row that governs each live target.
        for (index, row) in self.records.iter().enumerate().rev() {
            if self.can_retire(row, home, &mut seen).unwrap_or(false)
                && preserve != Some(row.path.as_path())
            {
                oldest = Some(index);
            }
        }
        if let Some(index) = oldest {
            self.records.remove(index);
        }
        oldest.is_some()
    }
}

fn changed() -> io::Error {
    invalid("Unregistered or changed installation transaction instructions; preserve state")
}

fn authentication() -> io::Error {
    invalid("Installation pending registry authentication failed; preserve state")
}

fn signed_records(mut value: Value, key: &[u8; 32]) -> io::Result<Value> {
    if !object_fields(&value, &["records", "hmac"]) {
        return Err(authentication());
    }
    let tag = value["hmac"]
        .as_str()
        .filter(|s| is_hex(s, 64))
        .ok_or_else(authentication)?;
    mac(key, &value["records"])?
        .verify_slice(&hex::decode(tag).map_err(io::Error::other)?)
        .map_err(|_| authentication())?;
    Ok(value["records"].take())
}

fn finish_publication(root: &Path) -> io::Result<()> {
    let pending = safe_path(&root.join(STAGED_REGISTRY), false)?;
    let published = safe_path(&root.join(REGISTRY), false)?;
    fs::rename(pending, published)?;
    sync_directory(root)
}

fn key(root: &Path) -> io::Result<Option<[u8; 32]>> {
    let path = safe_path(&root.join(KEY), false)?;
    if !existing(&path)? {
        return Ok(None);
    }
    read_limited(&path, 32)?
        .try_into()
        .map(Some)
        .map_err(|_| invalid("Installation registry authentication key is invalid"))
}

fn mac(key: &[u8], records: &Value) -> io::Result<Hmac<Sha256>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(io::Error::other)?;
    mac.update(b"revayat-install-registry-v1\0");
    mac.update(&serde_json::to_vec(records)?);
    Ok(mac)
}

pub fn registry(root: &Path) -> io::Result<Vec<RegistryEntry>> {
    Ok(InstallRegistry::load(root)?.records)
}

pub fn registered(root: &Path, journal: &Path) -> io::Result<RegistryEntry> {
    let registry = InstallRegistry::load(root)?;
    Ok(registry.records[registry.verify(journal)?.0].clone())
}

pub fn load_registered(root: &Path, journal: &Path, home: &Path) -> io::Result<Value> {
    InstallRegistry::load(root)?.load_journal(journal, home)
}

pub(super) fn check_capacity(root: &Path, home: &Path) -> io::Result<()> {
    let mut registry = InstallRegistry::load(root)?;
    while registry.records.len() >= CAPACITY {
        if !registry.evict_one(home, None) {
            return Err(invalid(
                "Installation pending registry is full; recover active transactions first",
            ));
        }
    }
    Ok(())
}

pub fn register(root: &Path, journal: &Path) -> io::Result<()> {
    let journal = safe_path(journal, false)?;
    let home = root
        .parent()
        .ok_or_else(|| invalid("Missing installation account home"))?;
    let mut registry = InstallRegistry::load(root)?;
    if registry.entry_index(&journal).is_ok() {
        return Err(invalid("Installation transaction is already registered"));
    }
    while registry.records.len() >= CAPACITY {
        if !registry.evict_one(home, None) {
            return Err(invalid(
                "Installation pending registry is full; recover active transactions first",
            ));
        }
    }
    let parent = journal
        .parent()
        .ok_or_else(|| invalid("Missing transaction parent"))?;
    let transaction_id = identity(parent)?;
    let bytes = read_limited(&journal, MAX_FILE)?;
    validate_journal(&journal, home, serde_json::from_slice(&bytes)?)?;
    registry.records.push(RegistryEntry {
        transaction_id,
        path: journal,
        digests: vec![digest(&bytes)],
        active: true,
    });
    registry.save(root)
}

pub fn save_journal(root: &Path, journal: &Path, data: &Value) -> io::Result<()> {
    let mut registry = InstallRegistry::load(root)?;
    let (i, old, _) = registry.verify(journal)?;
    let bytes = json_bytes(data)?;
    let new = digest(&bytes);
    registry.records[i].digests = if old == new {
        vec![old.clone()]
    } else {
        vec![old.clone(), new.clone()]
    };
    registry.save(root)?;
    let outcome = write_bytes(journal, &bytes, true);
    // An uncertain replacement can leave either exact revision on disk.
    if outcome.is_ok()
        && let Ok(observed) = read_limited(journal, MAX_FILE).map(|bytes| digest(&bytes))
        && (observed == old || observed == new)
    {
        registry.records[i].digests = vec![observed];
        let _ = registry.save(root);
    }
    outcome
}

pub fn unregister(root: &Path, journal: &Path, home: &Path) -> io::Result<()> {
    let journal = safe_path(journal, false)?;
    let mut registry = InstallRegistry::load(root)?;
    let (i, _, bytes) = registry.verify(&journal)?;
    let data = validate_journal(&journal, home, serde_json::from_slice(&bytes)?)?;
    let complete =
        data["state"] == "committed" || data["state"] == "restored" && !disposals_pending(&data)?;
    registry.records[i].active = !complete;
    while registry.records.len() > CAPACITY
        && (registry.evict_one(home, Some(&journal)) || registry.evict_one(home, None))
    {}
    registry.save(root)
}

pub fn refuse_pending(root: &Path, targets: &[&Path], home: &Path) -> io::Result<()> {
    let registry = InstallRegistry::load(root)?;
    let completed = pending_completion(&registry, targets, home)?;
    reconcile_completed(registry, root, home, completed)
}

pub(super) fn pending_completion(
    registry: &InstallRegistry,
    targets: &[&Path],
    home: &Path,
) -> io::Result<Vec<usize>> {
    let mut completed = Vec::new();
    for (index, entry) in registry
        .records
        .iter()
        .enumerate()
        .filter(|(_, row)| row.active)
    {
        let data = registry.load_journal(&entry.path, home)?;
        if data["state"] == "committed" || data["state"] == "restored" {
            if data["state"] == "committed" || !disposals_pending(&data)? {
                completed.push(index);
            }
        } else {
            for record in records(&data)? {
                let previous = path(&record["target"])?;
                if targets.iter().any(|target| overlaps(target, previous)) {
                    return Err(invalid(&format!(
                        "Interrupted installation needs explicit --recover: {}",
                        entry.path.display()
                    )));
                }
            }
        }
    }
    Ok(completed)
}

pub(super) fn reconcile_completed(
    mut registry: InstallRegistry,
    root: &Path,
    home: &Path,
    completed: Vec<usize>,
) -> io::Result<()> {
    if completed.is_empty() {
        return Ok(());
    }
    for index in completed {
        registry.records[index].active = false;
    }
    while registry.records.len() > CAPACITY && registry.evict_one(home, None) {}
    registry.save(root)
}

pub(super) fn installed_manifests(
    registry: &InstallRegistry,
    targets: &[&Path],
    home: &Path,
) -> io::Result<Vec<(Value, Value)>> {
    let mut missing: HashMap<_, _> = targets
        .iter()
        .enumerate()
        .map(|(index, target)| (path_key(target), index))
        .collect();
    let mut resolved = vec![None; targets.len()];
    for entry in registry.records.iter().rev() {
        if missing.is_empty() {
            break;
        }
        if !existing(&safe_path(&entry.path, false)?)? {
            continue;
        }
        let data = registry.load_journal(&entry.path, home)?;
        if data["state"] != "committed" {
            continue;
        }
        for record in records(&data)? {
            if let Some(index) = missing.remove(&path_key(path(&record["target"])?)) {
                resolved[index] = Some((record["stage_id"].clone(), record["new"].clone()));
            }
        }
    }
    resolved
        .into_iter()
        .map(|record| match record {
            Some((_, manifest)) if manifest.is_null() => Err(invalid(
                "The latest installation transaction already removed this target",
            )),
            Some(record) => Ok(record),
            None => Err(invalid(
                "No authenticated installation history for this target; preserve it",
            )),
        })
        .collect()
}
