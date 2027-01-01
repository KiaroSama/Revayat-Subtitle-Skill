use revayat_core::{
    markup,
    render::sampling,
    runtime::assets,
    subtitle_formats::{
        conversion::{self, Options},
        document::{self, Cue, Document},
        visible,
    },
    text_pipeline as text,
    workflow::review,
};
use serde_json::{Value, json};
type Check = Result<(), String>;

const RLE: char = '\u{202b}';
const RLM: char = '\u{200f}';
const PDF: char = '\u{202c}';
const RTL: &str = "\u{200f}\u{2067}";
const PDI: char = '\u{2069}';

macro_rules! zwnj {
    ($($name:ident: ($source:literal,$expected:literal)),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let expected=$expected.replace('~',"\u{200c}");
            assert_eq!(text::normalize_persian_zwnj($source.into())?,expected);
            assert_eq!(text::normalize_persian_zwnj(expected.clone())?,expected);
            Ok(())
        }
    )+};
}
zwnj! {
    verbs_take_zwnj: ("می روم، نمی توانم؛ می شود، می کند، می خورم، می گویم، نمی دانم، می آید","می~روم، نمی~توانم؛ می~شود، می~کند، می~خورم، می~گویم، نمی~دانم، می~آید"),
    plurals_and_endings_take_zwnj: ("آن ها و این هایش؛ حلقه ها، گل هایی، کتاب هایمان و کتاب هایتان و خانه هایشان","آن~ها و این~هایش؛ حلقه~ها، گل~هایی، کتاب~هایمان و کتاب~هایتان و خانه~هایشان"),
    comparatives_take_zwnj: ("بزرگ تر، سریع ترین، بهترین، تر","بزرگ~تر، سریع~ترین، بهترین، تر"),
    enclitics_take_zwnj: ("رفته ام، خانه ای، گفته اش، ديده اند","رفته~ام، خانه~ای، گفته~اش، دیده~اند"),
    compound_word_spacing: ("هم چنین، بی شک، هیچ وقت، یک دیگر، به جای","همچنین، بی~شک، هیچ~وقت، یکدیگر، به~جای"),
    arabic_letters_normalize_outside_markup: ("مي روم و كتاب را به مصطفى و فاطمة می دهم","می~روم و کتاب را به مصطفی و فاطمه می~دهم"),
    lexical_uses_of_mey_do_not_join: ("می و جام؛ می، و گل؛ می روی میز است","می و جام؛ می، و گل؛ می روی میز است"),
    font_attributes_and_url_stay_literal: (r#"{\fnفونت عربي}<i title="عربي">مي روم</i>\N\n Latin https://example.org/كتاب"#,r#"{\fnفونت عربي}<i title="عربي">می~روم</i>\N\n Latin https://example.org/كتاب"#),
}

macro_rules! ads {
    ($expected:literal; $($name:ident: $sample:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let body=$sample.replace('~',"\u{200c}");
            assert_eq!(text::is_watermark_cue(body.clone())?,$expected);
            assert_eq!(!text::watermark_reason(body)?.is_empty(),$expected);
            Ok(())
        }
    )+};
}
ads!(true;
    persian_subtitle_credit: "زیرنویس از دوست",
    arabic_script_subtitle_credit: "زيرنويس از مترجم",
    translation_and_editing_credit: "ترجمه و تنظیم",
    editing_and_translation_credit: "تنظیم و ترجمه",
    translator_credit: "مترجم: الف",
    dedication_credit: "تقدیم به نگاه شما",
    telegram_channel_credit: "کانال تلگرام",
    subtitle_provider_persian: "ساب~تایتل",
    farsisub_persian: "فارس~ساب",
    movieco_provider: "موویکو",
    digimovies_provider: "دیجی~موویز",
    zarfilm_provider: "زارفیل",
    softsub_provider: "سافت~ساب",
    app_ad_persian: "اپلیکیشن",
    website_ad_persian: "وب~سایت",
    shine_provider: "shine021",
    farsi_subtitle_provider: "farsisubtitle",
    world_subtitle_provider: "worldsubtitle",
    subf2m_provider: "subf2m",
    addic7ed_provider: "addic7ed",
    opensubtitles_provider: "opensubtitles",
    subscene_provider: "subscene",
    yify_provider: "yify",
    yts_provider: "yts",
    sync_credit: "sync and corrected by A",
    synced_credit: "synced and corrected by A",
    subtitle_credit: "subtitles by A",
    caption_credit: "captioned by A",
    encoding_credit: "encoded by A",
    download_credit: "Downloaded from https://example.test",
    vip_ad: "Support us and become VIP",
    product_ad: "Advertise your product here",
    www_ad: "www.example.test",
    http_ad: "http://example.test",
    https_ad: "https://example.test",
    telegram_url_ad: "t.me/channel",
    telegram_handle_ad: "@test_channel",
    studio_name: "Deluxe Media",
    french_subtitle_credit: "Sous-titres : Alice",
    french_alt_subtitle_credit: "Sous-titrage : Alice",
    french_supervision_credit: "Supervision créative : Alice",
    dutch_translation_credit: "Vertaling: Bob",
    dutch_supervision_credit: "Creatief supervisor: Bob",
    japanese_subtitle_credit: "日本語字幕　山田",
    formatted_bidi_credit: "\u{202b}<i> زیرنویس از ما </i>\u{202c}",
);
ads!(false;
    king_dialogue: "king",
    take_ring_dialogue: "Take the ring.",
    help_dialogue: "Hello, help me!",
    king_salute_dialogue: "Long live the king!",
    take_ring_persian_dialogue: "حلقه را بگیر!",
    going_home_dialogue: "حالا می روم خانه.",
    app_in_spoken_dialogue: "گفت این اپلیکیشن را پاک کنم.",
    email_in_spoken_dialogue: "Send mail to a@example.test.",
    ordinary_addicted_dialogue: "He is addicted to it.",
);

#[test]
fn convert_markup_preserves_color_alignment_breaks_and_controls() -> Check {
    let input = r##"{an8}<i><b>A</b></i><br><u>B</u>"##.to_owned()
        + "\n"
        + r##"<s>C</s><font color="#1200F3">D</font>{\an3}"##;
    let expected = r"{\an8}{\i1}{\b1}A{\b0}{\i0}\N{\u1}B{\u0}\N{\s1}C{\s0}{\c&HF30012&}D{\c}{\an3}";
    assert_eq!(text::convert_srt_markup_to_ass(input)?, expected);
    assert_eq!(text::convert_srt_markup_to_ass(expected.into())?, expected);
    let literal = r"{\fnKeep <i> literal}x";
    assert_eq!(text::convert_srt_markup_to_ass(literal.into())?, literal);
    Ok(())
}

#[test]
fn wrapping_balances_prose_without_splitting_words_tags_or_speakers() -> Check {
    let wrap = |input: &str, max| text::wrap_subtitle_lines(input.into(), Some(max), Some(2));
    let input = r"{\i1}one two three four five six seven eight nine ten eleven twelve{\i0}";
    let wrapped = wrap(input, 42)?;
    assert_eq!(
        wrapped,
        r"{\i1}one two three four five six seven\Neight nine ten eleven twelve{\i0}"
    );
    assert_eq!(wrap(&wrapped, 42)?, wrapped);
    let persian = wrap("این خانه‌ها زیباست", 12)?;
    assert!(persian.contains("خانه‌ها") && persian.contains(r"\N"));
    for input in [r"- first speaker\N- second speaker", r"one\Ntwo"] {
        assert_eq!(wrap(input, 42)?, input);
    }
    let split = wrap(
        r"- first speech with more words to wrap\N- second voice",
        20,
    )?;
    assert!(split.starts_with("- first speech") && split.ends_with(r"\N- second voice"));
    Ok(())
}

macro_rules! anchors {
    ($($name:ident: $ending:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let end=$ending;
            let source=format!(r"{{\an8}}- سلام{end}\N{{\i1}}دنیا{end}{{\i0}}");
            let expected=format!(r"{{\an8}}{RTL}- سلام{end}{PDI}\N{{\i1}}{RTL}دنیا{end}{PDI}{{\i0}}");
            let anchor=|body| text::anchor_rtl_line(body,Some("ass".into()),Some("rtl".into()));
            let result=anchor(source)?;
            assert_eq!(result,expected);
            assert_eq!(anchor(result.clone())?,result);
            markup::validate_bidi(result,"ass".into())
        }
    )+};
}
anchors! {
    anchor_period: '.', anchor_persian_comma: '،', anchor_persian_question: '؟', anchor_exclamation: '!',
    anchor_ellipsis: '…', anchor_colon: ':', anchor_persian_semicolon: '؛', anchor_guillemet: '»',
    anchor_paren: ')', anchor_bracket: ']', anchor_double_quote: '"', anchor_single_quote: '\'', anchor_hyphen: '-',
}

#[test]
fn anchor_strips_outer_noise_but_keeps_drawings_and_ltr() -> Check {
    let anchor = |body: String, kind: &str, dir: &str| {
        text::anchor_rtl_line(body, Some(kind.into()), Some(dir.into()))
    };
    assert_eq!(
        anchor(format!("{PDF}{RLM}سلام!{RLE}"), "srt", "rtl")?,
        format!("{RTL}سلام!{PDI}")
    );
    assert_eq!(
        anchor("سلام.\nدنیا!".into(), "srt", "rtl")?,
        format!("{RTL}سلام.{PDI}\n{RTL}دنیا!{PDI}")
    );
    assert_eq!(anchor("سلام!".into(), "srt", "ltr")?, "سلام!");
    assert_eq!(anchor("Hello!".into(), "ass", "rtl")?, "Hello!");
    let drawing = r"{\p1}m 0 0 l 1 2{\p0}";
    assert_eq!(anchor(drawing.into(), "ass", "rtl")?, drawing);
    assert!(
        markup::rtl("سلام.".into(), "ass".into(), "rtl".into(), false)?
            .ends_with(&format!(".{PDI}"))
    );
    Ok(())
}

#[test]
fn process_applies_flags_and_distinct_line_models() -> Check {
    let result = text::process_cue_text(
        "<i>مي روم؟</i>".into(),
        Some("ass".into()),
        Some("rtl".into()),
        Some(42),
        Some(false),
        Some(false),
    )?;
    assert_eq!(result, format!(r"{{\i1}}{RTL}مي روم؟{PDI}{{\i0}}"));
    assert_eq!(
        text::process_cue_text(
            "one two three four five".into(),
            Some("srt".into()),
            Some("ltr".into()),
            Some(14),
            Some(true),
            Some(true)
        )?,
        "one two three\nfour five"
    );
    assert_eq!(
        text::process_cue_text(
            "مي روم".into(),
            Some("srt".into()),
            Some("ltr".into()),
            Some(42),
            Some(true),
            Some(true)
        )?,
        "مي روم"
    );
    Ok(())
}

fn doc(items: &[(&str, i64, i64, &str)]) -> Document {
    Document {
        kind: "srt".into(),
        cues: items
            .iter()
            .map(|&(id, start, end, body)| Cue {
                id: id.into(),
                start,
                end,
                text: body.into(),
                ..Cue::default()
            })
            .collect(),
        ..Document::default()
    }
}

#[test]
fn ass_profile_records_watermark_and_floors_timing() -> Check {
    let input = doc(&[
        (
            "one",
            1001,
            2009,
            r##"{an8}<font color="#123456"><i>می روم.</i></font>"##,
        ),
        ("two", 3000, 5000, "Sous-titrage : A"),
    ]);
    let (result, removed) = conversion::convert(
        &input,
        &Options {
            title: "Episode",
            ..Options::default()
        },
    )?;
    let payload = document::serialize(&result, &result.cues, false)?;
    assert!(
        payload
            .contains("PlayResX: 1920\nPlayResY: 1080\nScaledBorderAndShadow: yes\nWrapStyle: 0")
    );
    let style = document::DEFAULT_STYLE
        .strip_prefix("Default,")
        .and_then(|row| row.strip_suffix(",1"))
        .expect("Default style with standard encoding");
    assert!(payload.contains(&format!("Style: Default RTL,{style},-1")));
    assert_eq!(result.cues[0].fields["style"], "Default RTL");
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0]["id"], "two");
    assert_eq!(removed[0]["reason"], "studio-credit");
    let cue = &document::parse(&payload, "ass")?.cues[0];
    assert_eq!((cue.start, cue.end), (1000, 2000));
    assert!(cue.text.starts_with(r"{\fe-1\an8}{\c&H563412&}{\i1}"));
    assert_eq!(visible(cue.text.clone(), "ass".into())?, "می‌روم.");
    assert_eq!((input.cues[0].start, input.cues.len()), (1001, 2));
    Ok(())
}

#[test]
fn translator_slots_are_sorted_with_interleaved_source_comments() -> Check {
    let primary = doc(&[
        ("a", 4100, 5000, "چه خبر؟"),
        ("b", 1000, 2000, "<i>می روم.</i>"),
    ]);
    let donor = doc(&[
        ("a", 1100, 1900, "Covered"),
        ("b", 1800, 2600, "Quarter overlap"),
        ("c", 3000, 3900, "Missing"),
        ("d", 5200, 6000, "Addic7ed"),
    ]);
    let donors = [
        ("Dutch".into(), donor.clone()),
        ("Duplicate".into(), donor.clone()),
    ];
    let (edition, stats) =
        conversion::translator_ass(&primary, &donors, true, &Options::default())?;
    assert_eq!(
        edition.cues.iter().map(|cue| cue.start).collect::<Vec<_>>(),
        [1000, 1800, 3000, 4100]
    );
    assert_eq!(
        edition
            .cues
            .iter()
            .map(|cue| visible(cue.text.clone(), "ass".into()))
            .collect::<Result<Vec<_>, _>>()?,
        ["می‌روم.", "", "", "چه خبر؟"]
    );
    assert_eq!(stats["primary_cues"], 2);
    assert_eq!(stats["placeholder_slots"], 2);
    assert_eq!(stats["watermarks_removed"], 2);
    let payload = document::serialize(&edition, &edition.cues, false)?;
    assert!(payload.contains("Dutch: Quarter overlap") && payload.contains("Dutch: Covered"));
    assert!(
        payload
            .lines()
            .zip(payload.lines().skip(1))
            .any(|(a, b)| a.starts_with("Comment:")
                && a.ends_with("Duplicate: Missing")
                && b.starts_with("Dialogue:")
                && b.contains("0:00:03.00,0:00:03.90,")
                && b.ends_with(','))
    );
    let reparsed = document::parse(&payload, "ass")?;
    assert!(
        reparsed
            .cues
            .iter()
            .map(|c| &c.text)
            .eq(edition.cues.iter().map(|c| &c.text))
    );
    let (without, _) = conversion::translator_ass(
        &primary,
        &[("Dutch".into(), donor)],
        false,
        &Options::default(),
    )?;
    assert!(!document::serialize(&without, &without.cues, false)?.contains("Comment:"));

    // An actual weak overlap must not pay for a proximity-only match to a
    // different cue, even when that cue appears first in the sweep.
    type Row = (&'static str, i64, i64, &'static str);
    let cases: &[(&[Row], Option<&str>)] = &[
        (
            &[
                ("earlier", 800, 1000, "قبل"),
                ("first", 1000, 2000, "اول"),
                ("second", 2000, 3000, "دوم"),
                ("third", 3000, 4000, "سوم"),
                ("fourth", 4000, 5000, "چهارم"),
                ("next", 5000, 6000, "بعد"),
            ],
            None,
        ),
        (
            &[
                ("earlier", 800, 1000, "قبل"),
                ("quarter", 1000, 2000, "اول"),
                ("next", 5000, 6000, "بعد"),
            ],
            None,
        ),
        (
            &[
                ("earlier", 800, 1000, "قبل"),
                ("strong", 1000, 4000, "اول"),
                ("next", 5000, 6000, "بعد"),
            ],
            Some("strong"),
        ),
        (&[("near", 5100, 6100, "بعد")], Some("near")),
        (&[("quarter", 1000, 2000, "اول")], None),
    ];
    let donor = [("Donor".into(), doc(&[("d", 1000, 5000, "Reference text")]))];
    for &(rows, expected) in cases {
        let primary = doc(rows);
        for include_comments in [true, false] {
            let (edition, stats) =
                conversion::translator_ass(&primary, &donor, include_comments, &Options::default())?;
            assert_eq!(
                stats["placeholder_slots"],
                if expected.is_none() { 1 } else { 0 },
            );
            let target = if let Some(id) = expected {
                id
            } else {
                let slot = edition
                    .cues
                    .iter()
                    .find(|cue| cue.text.is_empty())
                    .ok_or("missing donor review slot")?;
                assert_eq!((slot.start, slot.end), (1000, 5000));
                slot.id.as_str()
            };
            if include_comments {
                for (id, comments) in &edition.source_comments {
                    assert_eq!(
                        comments.iter().any(|comment| comment == "Donor: Reference text"),
                        id.as_str() == target,
                    );
                }
                assert!(
                    edition.source_comments.get(target).is_some_and(|comments| {
                        comments.iter().any(|comment| comment == "Donor: Reference text")
                    })
                );
            } else {
                assert!(edition.source_comments.is_empty());
            }
        }
    }
    Ok(())
}

#[test]
fn bundled_b_koodak_font_exists() -> Check {
    assert!(
        assets::bundled_fonts_dir()
            .ok_or("font directory")?
            .join("BKOODB.TTF")
            .is_file()
    );
    Ok(())
}

#[test]
fn srt_donor_crlf_becomes_one_hard_ass_break() -> Check {
    let original = doc(&[("c000001", 1000, 2000, "<i>Hello</i>\r\nWorld")]);
    let cue = document::srt_to_ass(original.cues[0].clone())?;
    assert!(!cue.text.contains(['\r', '\n']));
    assert_eq!(cue.text, r"{\i1}Hello{\i0}\NWorld");
    Ok(())
}

#[test]
fn timestamp_bounds_and_ascii_digits_match_the_parser() -> Check {
    for (kind, accepted, bad) in [
        (
            "srt",
            "277777:46:40,000",
            [
                "300000:00:00,000",
                "00:00:00,۰۰۱",
                "99999999999999999999:00:00,000",
            ],
        ),
        (
            "ass",
            "277777:46:40.00",
            [
                "300000:00:00.00",
                "0:00:00.۰۱",
                "99999999999999999999:00:00.00",
            ],
        ),
    ] {
        assert_eq!(document::timestamp(accepted, kind)?, 1_000_000_000_000);
        for value in bad {
            assert!(document::timestamp(value, kind).is_err(), "{value}");
        }
    }
    assert!(document::effective_times(1_000_000_000_000, 1_000_000_000_001, "srt").is_err());
    Ok(())
}

#[test]
fn animation_is_sampled_at_each_repeated_event() -> Check {
    let mut track = doc(&[
        ("a", 1000, 2000, r"{\move(0,0,20,20)}Test"),
        ("b", 3000, 4000, r"{\move(0,0,20,20)}Test"),
        ("c", 5000, 6000, r"{\move(0,0,20,20)}Test"),
    ]);
    track.kind = "ass".into();
    let samples = sampling::samples(&track, false, &[])?;
    for (offset, times) in [[1.1, 1.5, 1.9], [3.1, 3.5, 3.9], [5.1, 5.5, 5.9]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            samples
                .iter()
                .filter(|s| s["cue_indices"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(offset + 1))))
                .map(|s| &s["time_seconds"])
                .collect::<Vec<_>>(),
            times
        );
    }
    assert_eq!(sampling::SAMPLER_VERSION, 13);
    Ok(())
}

#[test]
fn sampled_animation_variants_cover_each_event() -> Check {
    for tag in [
        r"\move(0,0,10,10)",
        r"\fad(100,100)",
        r"\fade(255,0,255,0,100,800,1000)",
        r"\t(0,100,\fs50)",
        r"\k10",
        r"\K10",
        r"\kf10",
        r"\ko10",
        r"\kt10",
    ] {
        let body = format!("{{{tag}}}متن");
        let mut track = doc(&[
            ("a", 1000, 2000, &body),
            ("b", 3000, 4000, &body),
            ("c", 5000, 6000, &body),
        ]);
        track.kind = "ass".into();
        let plan = sampling::samples(&track, false, &[])?;
        let selected: std::collections::BTreeSet<_> = plan
            .iter()
            .flat_map(|s| s["cue_indices"].as_array().into_iter().flatten())
            .filter_map(Value::as_i64)
            .collect();
        assert_eq!(selected, [1, 2, 3].into_iter().collect(), "{tag}");
        let middle = plan
            .iter()
            .filter(|s| {
                s["cue_indices"]
                    .as_array()
                    .is_some_and(|indices| indices.contains(&json!(2)))
            })
            .map(|s| &s["time_seconds"])
            .collect::<Vec<_>>();
        assert_eq!(middle, [3.1, 3.5, 3.9], "{tag}");
    }
    Ok(())
}

macro_rules! physical_newlines {
    ($($name:ident: $nl:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let doc=doc(&[("c000001",1000,2000,"original")]);
            let row=json!({"id":"c000001","source_text":"original","text":format!("سلام{}دنیا",$nl),"reviewed":true,"action":"edit","start_ms":1000,"end_ms":2000});
            let (cues,_)=review::reviewed_cues(&doc,&[row],"fa")?;
            assert!(!cues[0].text.contains('\r'));
            assert_eq!(cues[0].text,"سلام\nدنیا");
            assert_eq!(document::parse(&document::serialize(&doc,&cues,false)?,"srt")?.cues[0].text,cues[0].text);
            Ok(())
        }
    )+};
}
physical_newlines! { review_lf: "\n", review_cr: "\r", review_crlf: "\r\n" }
