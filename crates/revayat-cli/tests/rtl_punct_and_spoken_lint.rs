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
        "{\\fe-1}هان؟ دست پیش رو گرفتی پس نیوفتی؟ کی دلش\\Nمی‌خواد زن یه مرد زرت و پرت کن گوزو بشه اصلاً؟!",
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

#[test]
fn pt25_convert_preserves_non_dialogue_and_positioned_signs_verbatim() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("signs.ass");
    let output = dir.path().join("out.ass");
    let ep_title = r"{\q2\fad(553,1)\fscx91\pos(1124,943.333)}{\c&H000000&}.این                         که همیشه دنیا رو نجات می‌ده";
    let battle = r"{\fad(543,1)\pos(651,891)}!این... قدرت عشق‌ـه";
    let tr_note = r"{\pos(1740.667,114.667)}.مُلا کردن: دزدیدن";
    let rle_title = "{\\pos(323,274)}\u{202b}عنوان\u{202c}";
    let ass = format!(
        concat!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n",
            "[V4+ Styles]\n",
            "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
            "Style: Default,Arial,60,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,2,2,10,10,10,1\n",
            "Style: Ep Title,A Afsaneh,66,&H00000000,&H000000FF,&H00BDBDBD,&H00000000,0,0,0,0,100,100,0,0,1,6,0,1,1170,60,150,1\n",
            "Style: BattleChat-low,A Afsaneh,66,&H00E9ECE9,&H000000FF,&H00B68B57,&H00000000,0,0,0,0,100,100,0,0,1,12,0,1,600,60,93,1\n",
            "Style: TR,Arial,40,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,9,10,10,10,1\n",
            "Style: Title3,Verdana,105,&H00A0400F,&H008581E1,&H00FFFFFF,&H0017366F,-1,0,0,0,100,100,0,0,1,0,0,8,60,60,60,1\n",
            "[Events]\n",
            "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
            "Dialogue: 0,0:00:01.00,0:00:04.00,Ep Title,EPTITLE,0,0,0,,{ep_title}\n",
            "Dialogue: 0,0:00:05.00,0:00:07.00,BattleChat-low,SIGN,0,0,0,,{battle}\n",
            "Dialogue: 0,0:00:08.00,0:00:10.00,TR,ZOLA,0,0,0,,{tr_note}\n",
            "Dialogue: 0,0:00:11.00,0:00:13.00,Title3,SIGN,0,0,0,,{rle_title}\n",
        ),
        ep_title = ep_title,
        battle = battle,
        tr_note = tr_note,
        rle_title = rle_title,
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
    assert!(
        out.contains(ep_title),
        "Ep Title must stay verbatim:\n{out}"
    );
    assert!(
        out.contains(battle),
        "BattleChat-low must stay verbatim:\n{out}"
    );
    assert!(out.contains(tr_note), "TR must stay verbatim:\n{out}");
    assert!(out.contains(rle_title), "Title3 must stay verbatim:\n{out}");
    Ok(())
}

#[test]
fn pt26_convert_distinguishes_ltr_and_rle_ellipses_and_is_idempotent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("ellipses.ass");
    let out1 = dir.path().join("out1.ass");
    let out2 = dir.path().join("out2.ass");
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 852\nPlayResY: 480\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Default,Arial,24,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,1,2,10,10,10,1\n",
        "[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,Default,A,0,0,0,,...چ-چرا آخه\n",
        "Dialogue: 0,0:00:04.00,0:00:06.00,Default,A,0,0,0,,.به‌عنوان یه شخصیت، تناسخ پیدا کردم...\n",
        "Dialogue: 0,0:00:07.00,0:00:09.00,Default,A,0,0,0,,غیر از اینه؟...\n",
        "Dialogue: 0,0:00:10.00,0:00:12.00,Default,A,0,0,0,,...تحت سلطۀ زن‌ها برن...\n",
        "Dialogue: 0,0:00:13.00,0:00:15.00,Default,A,0,0,0,,\u{202b}با این کار، پادشاهی...\u{202c}\n",
        "Dialogue: 0,0:00:16.00,0:00:18.00,Default,A,0,0,0,,\u{202b}...خود خلبان رو می‌کشین.\u{202c}\n",
    );
    fs::write(&input, ass)?;
    let r1 = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            out1.to_str().unwrap(),
        ],
    )?;
    assert!(
        r1.status.success(),
        "{}",
        String::from_utf8_lossy(&r1.stderr)
    );
    let body1 = fs::read_to_string(&out1)?;
    for expected in [
        r"{\fe-1}چ-چرا آخه...",
        r"{\fe-1}...به‌عنوان یه شخصیت، تناسخ پیدا کردم.",
        r"{\fe-1}...غیر از اینه؟",
        r"{\fe-1}...تحت سلطۀ زن‌ها برن...",
        r"{\fe-1}با این کار، پادشاهی...",
        r"{\fe-1}...خود خلبان رو می‌کشین.",
    ] {
        assert!(
            body1.contains(expected),
            "missing `{expected}` in:\n{body1}"
        );
    }
    // Re-converting already-converted {\fe-1} output must be 100% idempotent.
    let r2 = cli(
        dir.path(),
        &[
            "convert",
            out1.to_str().unwrap(),
            "--out",
            out2.to_str().unwrap(),
        ],
    )?;
    assert!(
        r2.status.success(),
        "{}",
        String::from_utf8_lossy(&r2.stderr)
    );
    assert_eq!(fs::read_to_string(&out2)?, body1);
    Ok(())
}

#[test]
fn pt28_repairs_reversed_cutoff_dashes_without_touching_midline_or_speaker_dashes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("dashes.ass");
    let conv1 = dir.path().join("conv1.ass");
    let conv2 = dir.path().join("conv2.ass");
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 852\nPlayResY: 480\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Default,Arial,24,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,1,2,10,10,10,1\n",
        "[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Default,A,0,0,0,,__چـــ\n",
        "Dialogue: 0,0:00:03.00,0:00:04.00,Default,A,0,0,0,,__از اونجایی که\\Nپس حتماً\n",
        "Dialogue: 0,0:00:05.00,0:00:06.00,Default,A,0,0,0,,__من که عالیجناب یولیوس نیـ\n",
        "Dialogue: 0,0:00:07.00,0:00:08.00,Default,A,0,0,0,,—پس دست بجنبون و مجوز رو\n",
        "Dialogue: 0,0:00:09.00,0:00:10.00,Default,A,0,0,0,,کلیسا دزد__ چیز یعنی قرض گرفتیم.\n",
        "Dialogue: 0,0:00:11.00,0:00:12.00,Default,A,0,0,0,,— سلام\n",
    );
    fs::write(&input, ass)?;
    let r1 = cli(
        dir.path(),
        &[
            "convert",
            input.to_str().unwrap(),
            "--out",
            conv1.to_str().unwrap(),
        ],
    )?;
    assert!(
        r1.status.success(),
        "{}",
        String::from_utf8_lossy(&r1.stderr)
    );
    let body1 = fs::read_to_string(&conv1)?;
    for expected in [
        r"{\fe-1}چـــ__",
        r"{\fe-1}از اونجایی که__\Nپس حتماً",
        r"{\fe-1}من که عالیجناب یولیوس نیـ__",
        r"{\fe-1}پس دست بجنبون و مجوز رو—",
        r"{\fe-1}کلیسا دزد__ چیز یعنی قرض گرفتیم.",
        r"{\fe-1}— سلام",
    ] {
        assert!(
            body1.contains(expected),
            "missing `{expected}` in:\n{body1}"
        );
    }
    let r2 = cli(
        dir.path(),
        &[
            "convert",
            conv1.to_str().unwrap(),
            "--out",
            conv2.to_str().unwrap(),
        ],
    )?;
    assert!(r2.status.success());
    assert_eq!(fs::read_to_string(&conv2)?, body1);

    // Also verify `lint --fix` on already-converted RTL cues repairs Rule F idempotently.
    let lint_file = dir.path().join("lint_dashes.ass");
    let lint_in = concat!(
        "[Script Info]\nScriptType: v4.00+\n[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:02.00,Default RTL,A,0,0,0,,{\\fe-1}__چـــ\n",
        "Dialogue: 0,0:00:03.00,0:00:04.00,Default RTL,A,0,0,0,,{\\fe-1}__از اونجایی که\\Nپس حتماً\n",
        "Dialogue: 0,0:00:05.00,0:00:06.00,Default RTL,A,0,0,0,,{\\fe-1}—پس دست بجنبون و مجوز رو\n",
        "Dialogue: 0,0:00:07.00,0:00:08.00,Default RTL,A,0,0,0,,{\\fe-1}کلیسا دزد__ چیز یعنی قرض گرفتیم.\n",
        "Dialogue: 0,0:00:09.00,0:00:10.00,Default RTL,A,0,0,0,,{\\fe-1}— سلام\n",
    );
    fs::write(&lint_file, lint_in)?;
    let lf = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", lint_file.to_str().unwrap()],
    )?;
    assert!(lf.status.success());
    let lbody = fs::read_to_string(&lint_file)?;
    for expected in [
        r"{\fe-1}چـــ__",
        r"{\fe-1}از اونجایی که\Nپس حتماً__",
        r"{\fe-1}پس دست بجنبون و مجوز رو—",
        r"{\fe-1}کلیسا دزد__ چیز یعنی قرض گرفتیم.",
        r"{\fe-1}— سلام",
    ] {
        assert!(
            lbody.contains(expected),
            "lint missing `{expected}` in:\n{lbody}"
        );
    }
    let lc = cli(
        dir.path(),
        &["lint", "--check", "--json", lint_file.to_str().unwrap()],
    )?;
    let report: Value = serde_json::from_slice(&lc.stdout)?;
    assert_eq!(report["stats"], serde_json::json!({}), "{report}");
    Ok(())
}

#[test]
fn pt31_to_pt35_spoken_orthography_clitics_damma_honorifics_and_enghadr() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ass = concat!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 852\nPlayResY: 480\n",
        "[V4+ Styles]\n",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        "Style: Default,Arial,24,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,1,2,10,10,10,1\n",
        "[Events]\n",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        "Dialogue: 0,0:00:01.00,0:00:03.00,Default,A,0,0,0,,پشتیبان‌ای و جیش‌ای و راه‌‌ای ولی خانه‌ای و دیگه‌ای و بازی‌ای و عوضی‌ای\n",
        "Dialogue: 0,0:00:04.00,0:00:06.00,Default,A,0,0,0,,ممنون‌اَم که همراه اش و بودم‌اش و نگاه‌اش و تَه‌اش بودی\n",
        "Dialogue: 0,0:00:07.00,0:00:09.00,Default,A,0,0,0,,خانه‌ام و همه‌شون و خانواده‌ام و سی‌ام و کی‌ام و قبلی‌ام و اشرافی‌تون و شهری‌اَم\n",
        "Dialogue: 0,0:00:10.00,0:00:12.00,Default,A,0,0,0,,دوغ‌شونُ و منُ و خودتُ و فکرشُ، چرتُ پرت و حلُ فصل و قرضُ‌قوله و زرتُ‌پرت و جفتُ‌جور و دستُ بالتون و نرسیدمُ گفتم و بکنمُ... و هستینُ خوبین و کردینُ!\n",
        "Dialogue: 0,0:00:13.00,0:00:15.00,Default,A,0,0,0,,ساتو سان و آنجی ساما و لیون سان و کایل کون و اونی‌چان و آره چان و ماریه دونو و قدیس‌ساما و اونه‌ساما\n",
        "Dialogue: 0,0:00:16.00,0:00:18.00,Default,A,0,0,0,,انقدر و اِنقدر و این‌قدر و اینقدر و اونقدر و اون‌قدر\n",
    );
    let expected = [
        "پشتیبانی و جیشی و راهی ولی خانه‌ای و دیگه‌ای و بازی‌ای و عوضی‌ای",
        "ممنونم که همراهش و بودمش و نگاهش و تَهش بودی",
        "خانه‌ام و همه‌شون و خانواده‌ام و سی‌ام و کی‌ام و قبلی‌ام و اشرافی‌تون و شهری‌ام",
        "دوغشونو و منو و خودتو و فکرشو، چرت و پرت و حل و فصل و قرض و قوله و زرت و پرت و جفت و جور و دست و بالتون و نرسیدم و گفتم و بکنم و... و هستین و خوبین و کردین و!",
        "ساتو-سان و آنجی-ساما و لیون-سان و کایل-کون و اونی-چان و آره-چان و ماریه-دونو و قدیس-ساما و اونه-ساما",
        "انقد و انقد و انقد و انقد و اونقد و اونقد",
    ];
    let src = dir.path().join("spoken.ass");
    let conv1 = dir.path().join("conv1.ass");
    let conv2 = dir.path().join("conv2.ass");
    fs::write(&src, ass)?;
    let r1 = cli(
        dir.path(),
        &[
            "convert",
            src.to_str().unwrap(),
            "--out",
            conv1.to_str().unwrap(),
        ],
    )?;
    assert!(
        r1.status.success(),
        "{}",
        String::from_utf8_lossy(&r1.stderr)
    );
    let body1 = fs::read_to_string(&conv1)?;
    let body1_flat = body1.replace(r"\N", " ");
    for line in expected {
        assert!(
            body1_flat.contains(line),
            "convert missing `{line}` in:\n{body1}"
        );
    }
    let r2 = cli(
        dir.path(),
        &[
            "convert",
            conv1.to_str().unwrap(),
            "--out",
            conv2.to_str().unwrap(),
        ],
    )?;
    assert!(r2.status.success());
    assert_eq!(fs::read_to_string(&conv2)?, body1);

    let lint_file = dir.path().join("lint_spoken.ass");
    fs::write(&lint_file, ass)?;
    let lf = cli(
        dir.path(),
        &["lint", "--fix", "--in-place", lint_file.to_str().unwrap()],
    )?;
    assert!(
        lf.status.success(),
        "{}",
        String::from_utf8_lossy(&lf.stderr)
    );
    let lbody = fs::read_to_string(&lint_file)?;
    let lbody_flat = lbody.replace(r"\N", " ");
    for line in expected {
        assert!(
            lbody_flat.contains(line),
            "lint missing `{line}` in:\n{lbody}"
        );
    }
    let lc = cli(
        dir.path(),
        &["lint", "--check", "--json", lint_file.to_str().unwrap()],
    )?;
    let report: Value = serde_json::from_slice(&lc.stdout)?;
    assert_eq!(report["stats"], serde_json::json!({}), "{report}");
    Ok(())
}
