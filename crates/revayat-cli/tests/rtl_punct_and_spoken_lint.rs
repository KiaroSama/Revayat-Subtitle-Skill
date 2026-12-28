#![forbid(unsafe_code)]

use anyhow::Result;
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(cwd: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
        .current_dir(cwd)
        .args(args)
        .output()?)
}

#[test]
fn pt24_repairs_reversed_rtl_punct_protects_signs_and_preserves_spoken_verbs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("S02_cases.ass");
    let input = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Default RTL,FOLLOWER,0,0,0,,{\\fe-1}:ای ملت. کَدخدا اینطور فرمودن\n",
        "Dialogue: 0,0:00:03.00,0:00:04.00,Default RTL,HERTRUDE,0,0,0,,{\\fe-1}اومدم دو کلوم باهات حرف\\Nبزنم، .وایکانت بارتفارت.\n",
        "Dialogue: 0,0:00:05.00,0:00:06.00,Default RTL,LEON,0,0,0,,{\\fe-1}حیفه‌نون‌ها!\\N!پس اون غرور اشرافی‌تون کجاست؟\n",
        "Dialogue: 0,0:00:07.00,0:00:08.00,Default RTL,DEVICE,0,0,0,,{\\fe-1}مرد: ۸۹ امتیار! زن:۱۲ امتیاز!\n",
        "Dialogue: 0,0:00:09.00,0:00:10.00,Default_top RTL,MYLENE,0,0,0,,{\\fe-1}هان؟ دست پیش رو گرفتی پس نیوفتی؟ !کی دلش\\Nمی‌خواد زن یه مرد زرتُ پرت کن گوزو بشه اصلاً؟\n",
        "Dialogue: 0,0:00:11.00,0:00:12.00,Default-overlapchat RTL,ROLAND,0,0,0,,{\\fe-1\\an8}«!کسی که ملت، شوالیه صداش می‌کنن»\n",
        "Dialogue: 0,0:00:13.00,0:00:14.00,NameChat,SIGN,0,0,0,,{\\pos(264.919,28)}«!وارد می‌شود»\n",
        "Dialogue: 0,0:00:15.00,0:00:16.00,Default RTL,LEON,0,0,0,,{\\fe-1}ساعت ۱۲:۳۰ خوب میشه، الان میدم، چی میگی؟ نمی‌دونم نمیومد.\n",
        "Dialogue: 0,0:00:17.00,0:00:18.00,Default RTL,LEON,0,0,0,,{\\fe-1}این کتاب میرود و میشود.\n",
    );
    fs::write(&file, input)?;

    let fix = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", file.to_str().unwrap()],
    )?;
    assert!(
        fix.status.success(),
        "{}",
        String::from_utf8_lossy(&fix.stderr)
    );
    let fixed = fs::read_to_string(&file)?;
    for expected in [
        "{\\fe-1}ای ملت. کَدخدا اینطور فرمودن:",
        "{\\fe-1}اومدم دو کلوم باهات حرف\\Nبزنم، وایکانت بارتفارت.",
        "{\\fe-1}حیفه‌نون‌ها!\\Nپس اون غرور اشرافی‌تون کجاست؟!",
        "{\\fe-1}مرد: ۸۹ امتیار! زن: ۱۲ امتیاز!",
        "{\\fe-1}هان؟ دست پیش رو گرفتی پس نیوفتی؟ کی دلش\\Nمی‌خواد زن یه مرد زرتُ پرت کن گوزو بشه اصلاً؟!",
        "{\\fe-1\\an8}«کسی که ملت، شوالیه صداش می‌کنن!»",
        "{\\pos(264.919,28)}«!وارد می‌شود»",
        "{\\fe-1}ساعت ۱۲:۳۰ خوب میشه، الان میدم، چی میگی؟ نمی‌دونم نمیومد.",
    ] {
        assert!(
            fixed.contains(expected),
            "missing `{expected}` in:\n{fixed}"
        );
    }

    let check = cli(
        dir.path(),
        &["lint", "--check", "--json", file.to_str().unwrap()],
    )?;
    let report: Value = serde_json::from_slice(&check.stdout)?;
    assert_eq!(report["stats"], serde_json::json!({}), "{report}");
    assert_eq!(report["changes"], serde_json::json!([]), "{report}");
    let mi_contexts: Vec<&str> = report["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["type"] == "maybe_glued_mi")
        .filter_map(|h| h["context"].as_str())
        .collect();
    assert_eq!(
        mi_contexts.len(),
        2,
        "only formal میرود/میشود should warn: {mi_contexts:?}"
    );
    Ok(())
}

#[test]
fn pt24_flags_malformed_guillemets_without_false_positive_on_valid_two_cue_quotes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("guillemets.ass");
    let input = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Default RTL,A,0,0,0,,{\\fe-1}هیچ کس نباید بره»،\n",
        "Dialogue: 0,0:00:02.00,0:00:03.00,Default RTL,A,0,0,0,,{\\fe-1}مبادا خشم ارباب\\N«.رو برانگیزید\n",
        "Dialogue: 0,0:00:03.00,0:00:04.00,Italics RTL,A,0,0,0,,{\\fe-1}«به این می‌گن، «قدرت دوستی!\n",
        "Dialogue: 0,0:00:04.00,0:00:05.00,Italics RTL,A,0,0,0,,{\\fe-1}که‌اینطور» چه کوفتی بود تفت دادی احمق؟»\n",
        "Dialogue: 0,0:00:06.00,0:00:07.00,Default RTL,B,0,0,0,,{\\fe-1}«این یه نقل‌قول معتبره،\n",
        "Dialogue: 0,0:00:07.00,0:00:08.00,Default RTL,B,0,0,0,,{\\fe-1}که توی خط بعدی بسته می‌شه.»\n",
    );
    fs::write(&file, input)?;
    let check = cli(
        dir.path(),
        &["lint", "--check", "--json", file.to_str().unwrap()],
    )?;
    let report: Value = serde_json::from_slice(&check.stdout)?;
    let guil: Vec<&Value> = report["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["type"] == "unbalanced_guillemets")
        .collect();
    assert_eq!(
        guil.len(),
        4,
        "expected 4 malformed guillemet cues, got: {guil:?}"
    );
    Ok(())
}

#[test]
fn pt24_convert_repairs_reversed_leading_colon_bang_qmark_and_guillemet() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("orig.ass");
    let output = dir.path().join("out.ass");
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 852\nPlayResY: 480\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Default,Arial,24,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,1,2,10,10,10,1\n",
        "[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,Default,FOLLOWER,0,0,0,,:ای ملت. کَدخدا اینطور فرمودن\n",
        "Dialogue: 0,0:00:04.00,0:00:06.00,Default,LEON,0,0,0,,!پس اون غرور اشرافی‌تون کجاست؟\n",
        "Dialogue: 0,0:00:07.00,0:00:09.00,Default,ROLAND,0,0,0,,«!کسی که ملت، شوالیه صداش می‌کنن»\n",
    );
    fs::write(&input, ass)?;
    let res = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            output.to_str().unwrap(),
        ],
    )?;
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let out = fs::read_to_string(&output)?;
    assert!(out.contains("ای ملت. کَدخدا اینطور فرمودن:"), "{out}");
    assert!(out.contains("پس اون غرور اشرافی‌تون کجاست؟!"), "{out}");
    assert!(out.contains("«کسی که ملت، شوالیه صداش می‌کنن!»"), "{out}");
    Ok(())
}
