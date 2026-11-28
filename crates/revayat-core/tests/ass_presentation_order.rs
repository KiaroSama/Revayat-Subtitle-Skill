use revayat_core::{
    render::sampling::samples,
    runtime::files,
    subtitle_formats::document::Cue,
    workflow::{import, workspace},
};
use revayat_core::{
    subtitle_formats::document::{self, ASS_FIELDS, Document, STYLE_FIELDS},
    workflow::review,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::{fs, path::Path};
type Check = Result<(), String>;
fn style(name: &str) -> String {
    format!(
        "Style: {name},Arial,42,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,30,30,35,1"
    )
}

fn track(styles: &[&str], headers: &str, rows: &str) -> String {
    let styles = styles
        .iter()
        .map(|name| style(name))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 320\nPlayResY: 180\n{headers}\n[V4+ Styles]\nFormat: {STYLE_FIELDS}\n{styles}\n[Events]\nFormat: {ASS_FIELDS}\n{rows}\n"
    )
}

fn event(label: &str, name: &str, text: &str) -> String {
    format!("{label}: 0,0:00:01.00,0:00:03.00,{name},,0,0,0,,{text}")
}

fn source() -> String {
    track(&["Default"], "", &event("Dialogue", "Default", "VISIBLE"))
}
fn ass(text: &str) -> Result<Document, String> {
    document::parse(text, "ass")
}
fn saved(doc: &Document) -> Result<String, String> {
    document::serialize(doc, &doc.cues, false)
}
fn error<T: std::fmt::Debug>(result: Result<T, String>, message: &str) {
    let actual = result.expect_err(message);
    assert!(
        actual.contains(message),
        "{actual:?} must contain {message:?}"
    );
}

fn cue(start: i64, end: i64) -> Cue {
    Cue {
        start,
        end,
        text: "VISIBLE".into(),
        id: "c000001".into(),
        ..Default::default()
    }
}

macro_rules! ordering {
    ($($name:ident: ($kind:literal, [$($input:expr),*], $expected:expr)),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let cues = [$($input),*];
            let before = cues.clone();
            assert_eq!(document::presentation_order(&cues, $kind)?, $expected);
            assert_eq!(cues, before);
            Ok(())
        }
    )+};
}

ordering! {
    ass_empty_order: ("ass", [], Vec::<usize>::new()),
    ass_single_order: ("ass", [cue(0, 10)], [0]),
    ass_overlap_keeps_read_order: ("ass", [cue(1000, 3000), cue(0, 3000)], [0, 1]),
    ass_independent_components: ("ass", [cue(5000, 6000), cue(1000, 3000), cue(0, 2000), cue(3000, 4000)], [1, 2, 3, 0]),
    ass_transitive_component_uses_max_end: ("ass", [cue(7000, 8000), cue(0, 10000), cue(1000, 2000), cue(4000, 5000)], [0, 1, 2, 3]),
    ass_touching_intervals_are_independent: ("ass", [cue(1000, 2000), cue(0, 1000)], [1, 0]),
    ass_floor_turns_overlap_into_touch: ("ass", [cue(1009, 2000), cue(0, 1009)], [1, 0]),
    ass_overlap_survives_floor: ("ass", [cue(1009, 2000), cue(0, 1010)], [0, 1]),
    ass_equal_effective_starts: ("ass", [cue(1009, 3000), cue(1000, 2000)], [0, 1]),
    ass_ids_are_not_ordering_keys: ("ass", [cue(8000, 9000), cue(1000, 3000), cue(0, 3000)], [1, 2, 0]),
    srt_order_is_stable_by_start: ("srt", [cue(1000, 3000), cue(0, 3000), cue(0, 2000)], [1, 2, 0]),
    ass_upper_timestamp_boundary: ("ass", [cue(999_999_999_000, 1_000_000_000_000), cue(999_999_998_000, 1_000_000_000_000)], [0, 1]),
    srt_upper_timestamp_boundary: ("srt", [cue(999_999_999_000, 1_000_000_000_000), cue(999_999_998_000, 1_000_000_000_000)], [1, 0]),
}

#[test]
fn invalid_order_format_and_timing_are_refused() {
    error(document::presentation_order(&[], "ssa"), "format");
    for (start, end) in [(1, 9), (10, 10), (20, 10), (-1, 10)] {
        assert!(
            document::presentation_order(&[cue(start, end)], "ass").is_err(),
            "{start}..{end}"
        );
    }
    assert!(
        revayat_core::subtitle_formats::presentation_order(
            vec![json!({"start":true,"end":10})],
            "ass".into()
        )
        .is_err()
    );
}

#[test]
fn serialized_ass_preserves_layers_and_overlap_order() -> Check {
    let rows = "Dialogue: 2,0:00:01.00,0:00:03.00,Default,,0,0,0,,TOP\nDialogue: 0,0:00:00.00,0:00:03.00,Default,,0,0,0,,BOTTOM\nDialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,FINAL";
    let doc = ass(&track(&["Default"], "", rows))?;
    let first = saved(&doc)?;
    let next = ass(&first)?;
    assert_eq!(next.cues, doc.cues);
    assert_eq!(saved(&next)?, first);
    Ok(())
}

#[test]
fn serialized_srt_preserves_ties_but_orders_independent_starts() -> Check {
    let doc = document::parse(
        "1\n00:00:01,000 --> 00:00:03,000\nlate\n\n2\n00:00:00,000 --> 00:00:03,000\nfirst\n\n3\n00:00:00,000 --> 00:00:02,000\nsecond\n",
        "srt",
    )?;
    let emitted = document::parse(&saved(&doc)?, "srt")?;
    assert_eq!(
        emitted
            .cues
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["first", "second", "late"]
    );
    Ok(())
}

#[test]
fn seeded_order_is_permutation_and_preserves_active_pairs() -> Check {
    let mut seed = 9483392_u64;
    let mut next = |n| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 32) as i64) % n
    };
    for case in 0..400 {
        let items: Vec<_> = (0..1 + next(29))
            .map(|_| {
                let start = next(80) * 10;
                cue(start, start + 10 + next(24) * 10)
            })
            .collect();
        let order = document::presentation_order(&items, "ass")?;
        assert_eq!(
            order.iter().copied().collect::<BTreeSet<_>>(),
            (0..items.len()).collect(),
            "case {case}"
        );
        let mut rank = vec![0; items.len()];
        for (position, &original) in order.iter().enumerate() {
            rank[original] = position;
        }
        for (i, first) in items.iter().enumerate() {
            for (j, second) in items.iter().enumerate().skip(i + 1) {
                if first.start.max(second.start) < first.end.min(second.end) {
                    assert!(rank[i] < rank[j], "case {case}");
                }
            }
        }
        let sorted: Vec<_> = order.iter().map(|&i| items[i].clone()).collect();
        assert_eq!(
            document::presentation_order(&sorted, "ass")?,
            (0..items.len()).collect::<Vec<_>>()
        );
    }
    Ok(())
}

#[test]
fn hundred_thousand_cues_order_independent_and_transitive_tracks() -> Check {
    let n = 100_000_usize;
    let independent: Vec<_> = (0..n as i64)
        .rev()
        .map(|i| cue(i * 20, i * 20 + 10))
        .collect();
    assert_eq!(
        document::presentation_order(&independent, "ass")?,
        (0..n).rev().collect::<Vec<_>>()
    );
    let connected: Vec<_> = (0..n as i64).rev().map(|i| cue(i, 200000)).collect();
    assert_eq!(
        document::presentation_order(&connected, "ass")?,
        (0..n).collect::<Vec<_>>()
    );
    Ok(())
}

fn selected(
    items: &[(i64, i64)],
    all: bool,
    changes: &[i64],
) -> Result<(Document, Vec<Value>, BTreeSet<i64>), String> {
    let doc = Document {
        kind: "ass".into(),
        cues: items.iter().map(|&(a, b)| cue(a, b)).collect(),
        ..Default::default()
    };
    let plan = samples(&doc, all, changes)?;
    let indices = plan
        .iter()
        .flat_map(|s| s["cue_indices"].as_array().into_iter().flatten())
        .filter_map(Value::as_i64)
        .collect();
    Ok((doc, plan, indices))
}

#[test]
fn sample_times_cover_temporal_edges_in_nonchronological_rows() -> Check {
    let (doc, plan, indices) = selected(
        &[(3000, 10000), (0, 10000), (9000, 10000), (2000, 10000)],
        false,
        &[],
    )?;
    assert!(BTreeSet::from([2, 3]).is_subset(&indices));
    for sample in plan {
        let time = sample["time_seconds"].as_f64().ok_or("sample time")?;
        for index in sample["cue_indices"].as_array().ok_or("indices")? {
            let cue = &doc.cues[index.as_u64().ok_or("index")? as usize - 1];
            assert!((cue.start as f64 / 1000.0..cue.end as f64 / 1000.0).contains(&time));
        }
    }
    Ok(())
}

#[test]
fn sample_plan_covers_longest_tail_and_changed_cue() -> Check {
    assert!(
        BTreeSet::from([2, 3, 4]).is_subset(
            &selected(
                &[(3000, 5000), (1000, 12000), (2000, 4000), (0, 3500)],
                false,
                &[3]
            )?
            .2
        )
    );
    Ok(())
}

#[test]
fn sample_plan_all_cues_and_static_dedup_are_distinct() -> Check {
    let items = [
        (0, 1000),
        (1000, 2000),
        (2000, 3000),
        (3000, 4000),
        (4000, 5000),
    ];
    assert_eq!(selected(&items, false, &[])?.2, BTreeSet::from([1, 5]));
    assert_eq!(
        selected(&items, true, &[])?.2,
        BTreeSet::from([1, 2, 3, 4, 5])
    );
    Ok(())
}

#[test]
fn srt_donor_order_uses_emitted_ass_intervals() -> Check {
    let mut base = ass(&track(
        &["Default"],
        "",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,BASE",
    ))?;
    let mut donor = document::parse("1\n00:00:00,000 --> 00:00:01,009\nDONOR\n", "srt")?;
    for (end, expected) in [(1009, [1, 0]), (1010, [0, 1])] {
        donor.cues[0].end = end;
        let emitted = review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true)?;
        assert_eq!(emitted[0].end, end / 10 * 10);
        let pair = [base.cues[0].clone(), emitted[0].clone()];
        assert_eq!(document::presentation_order(&pair, "ass")?, expected);
    }
    Ok(())
}

fn prepare(inputs: &[std::path::PathBuf], work: &Path) -> Result<Value, String> {
    import::prepare(
        inputs,
        work,
        &import::ImportOptions {
            series: "Authored",
            season: 1,
            encoding: "utf-8",
            glossary: None,
            language: "en",
            output_format: "ass",
        },
    )
}

#[test]
fn malformed_ass_import_preserves_input_and_retry_works() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = root.path().join("episode.ass");
    let work = root.path().join("review work");
    let bad = source() + "[Notes]\n" + &event("Dialogue", "Default", "UNREVIEWED");
    fs::write(&input, &bad).map_err(|e| e.to_string())?;
    error(prepare(std::slice::from_ref(&input), &work), "outside");
    assert!(!work.exists());
    assert_eq!(fs::read_to_string(&input).map_err(|e| e.to_string())?, bad);
    fs::write(&input, source()).map_err(|e| e.to_string())?;
    prepare(&[input], &work)?;
    assert_eq!(
        fs::read_to_string(work.join("sources/s0001.ass")).map_err(|e| e.to_string())?,
        source()
    );
    Ok(())
}

#[test]
fn duplicate_basenames_keep_distinct_root_provenance() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let inputs = [
        root.path().join("left/episode.srt"),
        root.path().join("right/episode.srt"),
    ];
    for (path, body) in inputs.iter().zip(["One", "Two"]) {
        fs::create_dir_all(path.parent().ok_or("fixture parent")?).map_err(|e| e.to_string())?;
        fs::write(path, format!("1\n00:00:01,000 --> 00:00:02,000\n{body}\n"))
            .map_err(|e| e.to_string())?;
    }
    let work = root.path().join("review work");
    prepare(&inputs, &work)?;
    let project = workspace::read_record(&work, "project.json")?;
    let sources = project["sources"].as_array().ok_or("sources")?;
    assert_eq!(sources.len(), 2);
    assert_ne!(sources[0]["name"], sources[1]["name"]);
    assert_eq!(sources[0]["origin"]["relative_path"], "episode.srt");
    assert_ne!(
        sources[0]["origin"]["root_id"],
        sources[1]["origin"]["root_id"]
    );
    Ok(())
}

#[test]
fn episode_numbers_require_canonical_ascii_and_positive_values() -> Check {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = root.path().join("episode.ass");
    let work = root.path().join("review work");
    fs::write(&input, source()).map_err(|e| e.to_string())?;
    prepare(&[input], &work)?;
    let mut project = workspace::read_record(&work, "project.json")?;
    project["episodes"] = json!([{"id":"S01E01","base":"s0001","comparison":"Authored fixture"}]);
    let project_path = work.join("project.json");
    files::write_json(
        &work.join("glossary.json"),
        &json!({"series":"Authored","terms_reviewed":true,"terms":[],"research":[{"url":"https://example.org/fixture","note":"Fixture"}]}),
    )?;
    let mut rows = workspace::read_record(&work, "worksheets/s0001.json")?;
    rows[0]["reviewed"] = json!(true);
    rows[0]["action"] = json!("preserve");
    files::write_json(&work.join("worksheets/s0001.json"), &rows)?;
    for name in ["S01OVA001", "S01E۰۱", "S01E０１", "S01E00", "S02E01"] {
        project["episodes"][0]["id"] = json!(name);
        files::write_json(&project_path, &project)?;
        error(workspace::build(&work, None), "Episode");
        assert!(!work.join("builds").exists());
    }
    project["episodes"][0]["id"] = json!("S01E100");
    files::write_json(&project_path, &project)?;
    assert_eq!(
        workspace::build(&work, None)?["episodes"][0]["id"],
        "S01E100"
    );
    Ok(())
}
