//! Validate revision-bound editorial proposals without importing or approving them.

#![forbid(unsafe_code)]

use crate::runtime::files::{local_path, read_json, read_limited};
use crate::status::{WorkspaceState, bounded_report, read_workspace};
use crate::validation;
use crate::workflow::contract::{
    attr_path, io_error, items, iterable, linked, python_type, string, value_error, workspace_path,
};
use crate::workflow::review::reviewed_cues;
use crate::workflow::workspace::{Workspace, digest, pending, source_keys};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use subtitle_document::single_cue;

const MAX_FILE: u64 = 16 * 1024 * 1024;
const ASSIGNMENT: &[&str] = &[
    "version",
    "id",
    "source",
    "episode",
    "source_sha256",
    "glossary_sha256",
    "assigned_ids",
    "context_ids",
];
const RESULT: &[&str] = &[
    "version",
    "assignment_id",
    "source_sha256",
    "glossary_sha256",
    "rows",
    "status",
    "activity_log",
];
const ROW: &[&str] = &[
    "id",
    "source_text",
    "start_ms",
    "end_ms",
    "action",
    "text",
    "reviewed",
    "links",
    "note",
    "timing_note",
    "structure_note",
    "direction",
    "direction_note",
    "preserve_empty_lines",
];

pub fn read_envelope(path: &Path, fields: &[&str], required: &[&str]) -> Result<Value, String> {
    let path = std::path::absolute(path).map_err(io_error)?;
    for entry in path.ancestors() {
        match fs::symlink_metadata(entry) {
            Ok(metadata) if linked(&metadata) => {
                return Err(value_error("Linked handoff artifacts are not accepted"));
            }
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(io_error(e)),
        }
    }
    let value = validation::obj(read_json(&path, MAX_FILE)?, "handoff envelope".into())?;
    if required.iter().any(|key| value.get(key).is_none())
        || value
            .as_object()
            .into_iter()
            .flat_map(|map| map.keys())
            .any(|key| !fields.contains(&key.as_str()))
    {
        return Err(value_error(
            "Handoff envelope has missing or unsupported fields",
        ));
    }
    if value["version"].as_i64() != Some(1) {
        return Err(value_error("Unsupported handoff envelope version"));
    }
    Ok(value)
}

fn valid_id(value: &Value, prefix: &str, digits: usize) -> bool {
    value
        .as_str()
        .and_then(|s| s.strip_prefix(prefix))
        .is_some_and(|s| s.len() == digits && s.bytes().all(|b| b.is_ascii_digit()))
}

fn ids<'a>(value: &'a Value, at: &str) -> Result<BTreeSet<&'a str>, String> {
    if !value.is_array() || items(value).len() > 100_000 {
        return Err(value_error(format!(
            "{at}: expected an array with at most 100000 entries"
        )));
    }
    let rows = items(value);
    if rows.iter().any(|id| !valid_id(id, "c", 6)) {
        return Err(value_error(format!("{at}: invalid identifier or digest")));
    }
    let result: BTreeSet<_> = rows.iter().map(string).collect();
    if result.len() != rows.len() {
        return Err(value_error("Handoff cue IDs must be unique"));
    }
    Ok(result)
}

fn assignment_id<'a>(value: &'a Value, at: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .filter(|s| {
            (1..=80).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .ok_or_else(|| value_error(format!("{at}: invalid identifier or digest")))
}

struct Assignment {
    source: String,
    source_sha256: Value,
    glossary_sha256: Value,
    assigned: BTreeSet<String>,
}

pub fn review_handoff(
    work: &Path,
    assignments: &[PathBuf],
    results: &[PathBuf],
) -> Result<Value, String> {
    check_count(assignments.len(), results.len())?;
    let WorkspaceState {
        workspace:
            Workspace {
                project,
                documents: docs,
                sheets,
            },
        ..
    } = read_workspace(work)?;
    let glossary_hash = digest(&read_limited(
        &local_path(work, "glossary.json")?,
        MAX_FILE,
    )?);
    let source_hashes: HashMap<_, _> = items(&project["sources"])
        .iter()
        .map(|s| (string(&s["id"]), string(&s["sha256"])))
        .collect();
    let source_episodes: HashMap<_, _> = items(&project["episodes"])
        .iter()
        .flat_map(|episode| {
            source_keys(episode)
                .into_iter()
                .map(move |source| (source, &episode["id"]))
        })
        .collect();
    let same_scope = |left: &str, right: &str| {
        left == right
            || source_episodes
                .get(left)
                .is_some_and(|id| source_episodes.get(right) == Some(id))
    };
    let originals: HashMap<_, HashMap<_, _>> = docs
        .iter()
        .map(|(source, doc)| {
            (
                source.as_str(),
                doc.cues.iter().map(|cue| (cue.id.as_str(), cue)).collect(),
            )
        })
        .collect();
    let (mut assignment_map, mut covered) = (HashMap::new(), HashSet::new());
    let mut total = 0;
    for path in assignments {
        let assignment = read_envelope(path, ASSIGNMENT, &required(ASSIGNMENT, "episode"))?;
        let identifier = assignment_id(&assignment["id"], "assignment.id")?;
        if !valid_id(&assignment["source"], "s", 4) {
            return Err(value_error(
                "assignment.source: invalid identifier or digest",
            ));
        }
        let source = string(&assignment["source"]);
        if assignment_map.contains_key(identifier) || !docs.contains_key(source) {
            return Err(value_error(
                "Duplicate assignment ID or unknown assignment source",
            ));
        }
        for (field, expected) in [
            ("source_sha256", source_hashes[source]),
            ("glossary_sha256", &glossary_hash),
        ] {
            let checksum = string(&assignment[field]);
            if checksum.len() != 64
                || !checksum
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(value_error(format!(
                    "assignment.{field}: invalid identifier or digest"
                )));
            }
            if checksum != expected {
                return Err(value_error(
                    "Assignment source or glossary revision is stale",
                ));
            }
        }
        if let Some(id) = assignment.get("episode")
            && source_episodes.get(source) != Some(&id)
        {
            return Err(value_error(
                "Assignment episode differs from current workspace mapping",
            ));
        }
        let assigned = ids(&assignment["assigned_ids"], "assigned_ids")?;
        let context = ids(&assignment["context_ids"], "context_ids")?;
        let known = &originals[source];
        if assigned.is_empty()
            || !assigned.is_disjoint(&context)
            || assigned.union(&context).any(|&id| !known.contains_key(id))
        {
            return Err(value_error("Assignment coverage/context IDs are invalid"));
        }
        for id in &assigned {
            if !covered.insert(format!("{source}:{id}")) {
                return Err(value_error("Assignments overlap"));
            }
        }
        total += assigned.len();
        if total > 250_000 {
            return Err(value_error("Handoff exceeds its total row limit"));
        }
        assignment_map.insert(
            identifier.to_owned(),
            Assignment {
                source: source.to_owned(),
                source_sha256: assignment["source_sha256"].clone(),
                glossary_sha256: assignment["glossary_sha256"].clone(),
                assigned: assigned.into_iter().map(str::to_owned).collect(),
            },
        );
    }
    let mut effective: HashMap<_, _> = sheets
        .iter()
        .flat_map(|(source, rows)| {
            rows.iter()
                .map(move |row| (format!("{source}:{}", string(&row["id"])), row.clone()))
        })
        .collect();
    let (mut received, mut reports) = (HashSet::new(), Vec::new());
    let mut pending_keys = HashSet::new();
    for path in results {
        let result = read_envelope(path, RESULT, &required(RESULT, "activity_log"))?;
        let identifier = assignment_id(&result["assignment_id"], "result.assignment_id")?;
        let assignment = assignment_map
            .get(identifier)
            .filter(|_| received.insert(identifier.to_owned()))
            .ok_or_else(|| value_error("Result assignment is unknown or duplicated"))?;
        if result["source_sha256"] != assignment.source_sha256
            || result["glossary_sha256"] != assignment.glossary_sha256
        {
            return Err(value_error("Result source or glossary revision is stale"));
        }
        let state = string(&result["status"]);
        if !matches!(state, "complete" | "pending") {
            return Err(value_error("Result status must be complete or pending"));
        }
        if let Some(path) = result.get("activity_log") {
            local_path(work, string(path))?;
        }
        let rows = validation::worksheet(result["rows"].clone(), "result.rows".into())?;
        for row in &rows {
            if row
                .as_object()
                .into_iter()
                .flat_map(|map| map.keys())
                .any(|key| !ROW.contains(&key.as_str()))
            {
                return Err(value_error("Result row has an unsupported field"));
            }
        }
        if rows.len() != assignment.assigned.len()
            || !rows
                .iter()
                .map(|row| string(&row["id"]))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .eq(assignment.assigned.iter().map(String::as_str))
        {
            return Err(value_error(
                "Result needs exactly one row per assigned cue, without context-only rows",
            ));
        }
        let source = assignment.source.as_str();
        let doc = &docs[source];
        let mut count = 0;
        for row in &rows {
            let id = string(&row["id"]);
            let key = format!("{source}:{id}");
            let cue = originals[source][id];
            if items(&row["links"]).iter().map(string).any(|link| {
                !link.split_once(':').is_some_and(|(target, id)| {
                    same_scope(source, target)
                        && originals
                            .get(target)
                            .is_some_and(|ids| ids.contains_key(id))
                })
            }) {
                return Err(value_error(
                    "Result links must identify original cues in the same episode",
                ));
            }
            if row["source_text"] != cue.text {
                return Err(value_error("Result source text changed"));
            }
            if pending(row) {
                count += 1;
                pending_keys.insert(key.clone());
            } else {
                reviewed_cues(
                    &single_cue(doc, cue),
                    std::slice::from_ref(row),
                    string(&project["target_language"]),
                )?;
            }
            effective.insert(key, row.clone());
        }
        if (state == "complete") != (count == 0) {
            return Err(value_error(
                "Result declared status differs from its pending rows",
            ));
        }
        reports
            .push(json!({"assignment_id": identifier, "rows": rows.len(), "pending_rows": count}));
    }
    if received.len() != assignment_map.len() {
        return Err(value_error("A result is required for every assignment"));
    }
    for (key, row) in &effective {
        if row["reviewed"] != true || items(&row["links"]).is_empty() {
            continue;
        }
        let (source, _) = key
            .split_once(':')
            .ok_or_else(|| value_error("Invalid worksheet cue key"))?;
        let mut unresolved = false;
        for link in items(&row["links"]).iter().map(string) {
            let target = effective
                .get(link)
                .filter(|_| {
                    link != key.as_str()
                        && link
                            .split_once(':')
                            .is_some_and(|(target, _)| same_scope(source, target))
                })
                .ok_or_else(|| value_error("Result link cannot target itself or a foreign cue"))?;
            if pending(target) {
                unresolved = true;
            } else if !matches!(string(&target["action"]), "edit" | "preserve") {
                return Err(value_error(
                    "Result links must identify effective retained cues, not excluded decisions",
                ));
            }
        }
        if unresolved {
            pending_keys.insert(key.clone());
        }
    }
    let pending_total = pending_keys.len();
    reports.sort_by(|a, b| string(&a["assignment_id"]).cmp(string(&b["assignment_id"])));
    bounded_report(
        json!({"version": 1, "ready": pending_total == 0, "state": if pending_total == 0 {"complete"} else {"pending"}, "assignments": reports, "pending_rows": pending_total, "coordinator_review_required": true, "linguistic_quality_certified": false}),
    )
}

mod subtitle_document {
    use crate::subtitle_formats::document::{Cue, Document};
    pub(super) fn single_cue(doc: &Document, cue: &Cue) -> Document {
        Document {
            kind: doc.kind.clone(),
            cues: vec![cue.clone()],
            ..Document::default()
        }
    }
}

fn required<'a>(fields: &[&'a str], optional: &str) -> Vec<&'a str> {
    fields
        .iter()
        .copied()
        .filter(|&key| key != optional)
        .collect()
}

fn check_count(assignments: usize, results: usize) -> Result<(), String> {
    if assignments == 0 || assignments > 1000 || results > 1000 {
        return Err(value_error(
            "Handoff needs assignments and at most 1000 files of each kind",
        ));
    }
    Ok(())
}

pub fn envelope(path: Value, fields: Value, required: Value) -> Result<Value, String> {
    let path = attr_path(&path, "absolute")?;
    let fields = iterable(&fields)?.iter().map(string).collect::<Vec<_>>();
    let required = iterable(&required)?.iter().map(string).collect::<Vec<_>>();
    read_envelope(&path, &fields, &required)
}

pub fn cue_ids(value: Value, r#where: Value) -> Result<Value, String> {
    let at = r#where.as_str().unwrap_or_else(|| python_type(&r#where));
    Ok(json!({"$set": ids(&value, at)?}))
}

pub fn handoff(work: Value, assignments: Vec<Value>, results: Vec<Value>) -> Result<Value, String> {
    check_count(assignments.len(), results.len())?;
    let work = workspace_path(&work)?;
    let paths = |values: Vec<Value>| {
        values
            .iter()
            .map(|v| attr_path(v, "absolute"))
            .collect::<Result<Vec<_>, _>>()
    };
    review_handoff(&work, &paths(assignments)?, &paths(results)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_links_stay_within_each_episode_scope() -> Result<(), String> {
        use crate::{
            runtime::files::write_json,
            workflow::{
                import::{ImportOptions, prepare},
                workspace::read_record,
            },
        };

        let root = tempfile::tempdir().map_err(io_error)?;
        let sources: Vec<_> = (1..=3)
            .map(|index| root.path().join(format!("source{index}.srt")))
            .collect();
        for (index, source) in sources.iter().enumerate() {
            fs::write(
                source,
                format!("1\n00:00:01,000 --> 00:00:02,000\nSource {index}.\n"),
            )
            .map_err(io_error)?;
        }
        let work = root.path().join("work");
        prepare(
            &sources,
            &work,
            &ImportOptions {
                series: "Handoff fixture",
                season: 1,
                encoding: "utf-8",
                glossary: None,
                language: "en",
                output_format: "ass",
            },
        )?;
        let mut project = read_record(&work, "project.json")?;
        project["episodes"] = json!([
            {"id":"S01E01","base":"s0001","alternates":["s0002"],"comparison":"Two sources"},
            {"id":"S01E02","base":"s0003","alternates":[],"comparison":"Single source"},
        ]);
        write_json(&work.join("project.json"), &project)?;
        let glossary = digest(&fs::read(work.join("glossary.json")).map_err(io_error)?);
        let (mut assignments, mut results) = (Vec::new(), Vec::new());
        for (index, (source, worker, episode, links)) in [
            ("s0001", "worker-a", "S01E01", json!(["s0002:c000001"])),
            ("s0002", "worker-b", "S01E01", json!(["s0001:c000001"])),
            ("s0003", "worker-c", "S01E02", json!([])),
        ]
        .into_iter()
        .enumerate()
        {
            let checksum = &project["sources"][index]["sha256"];
            let assignment = root.path().join(format!("{worker}-assignment.json"));
            let result = root.path().join(format!("{worker}-result.json"));
            let mut row = read_record(&work, &format!("worksheets/{source}.json"))?[0].clone();
            row["action"] = json!("preserve");
            row["reviewed"] = json!(true);
            row["links"] = links;
            write_json(
                &assignment,
                &json!({"version":1,"id":worker,"source":source,"episode":episode,
                "source_sha256":checksum,"glossary_sha256":glossary,"assigned_ids":[row["id"]],"context_ids":[]}),
            )?;
            write_json(
                &result,
                &json!({"version":1,"assignment_id":worker,"status":"complete",
                "source_sha256":checksum,"glossary_sha256":glossary,"rows":[row]}),
            )?;
            assignments.push(assignment);
            results.push(result);
        }
        assert_eq!(
            review_handoff(&work, &assignments, &results)?["ready"],
            true
        );
        let mut foreign = read_envelope(&results[2], RESULT, &required(RESULT, "activity_log"))?;
        foreign["rows"][0]["links"] = json!(["s0001:c000001"]);
        write_json(&results[2], &foreign)?;
        assert!(
            review_handoff(&work, &assignments, &results)
                .is_err_and(|error| error.contains("original cues in the same episode"))
        );
        Ok(())
    }

    #[test]
    fn valid_envelope_rejects_wrong_version_and_unknown_fields() -> Result<(), String> {
        let temp = tempfile::tempdir().map_err(io_error)?;
        let path = temp.path().join("editor proposal.json");
        fs::write(&path, br#"{"version":1,"id":"review_1"}"#).map_err(io_error)?;
        assert_eq!(
            read_envelope(&path, &["version", "id"], &["version", "id"])?["id"],
            "review_1"
        );
        assert!(read_envelope(&path, &["version"], &["version"]).is_err());
        fs::write(&path, br#"{"version":true}"#).map_err(io_error)?;
        assert!(read_envelope(&path, &["version"], &["version"]).is_err());
        assert!(ids(&json!(["c000001", "c000001"]), "assigned_ids").is_err());
        Ok(())
    }
}
