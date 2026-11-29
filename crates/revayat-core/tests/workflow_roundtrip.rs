use revayat_core::{
    markup,
    render::sampling,
    subtitle_formats::{
        document::{self, Cue, Document},
        visible,
    },
    workflow::review,
};
use serde_json::json;
type Check = Result<(), String>;
const SOURCE: &str = "1\n00:00:01,000 --> 00:00:03,000\nPlain dialogue\n";

fn cue(body: &str) -> Cue {
    Cue {
        id: "c000001".into(),
        start: 1000,
        end: 3000,
        text: body.into(),
        ..Cue::default()
    }
}
fn srt_ass(body: &str) -> Result<String, String> {
    Ok(document::srt_to_ass(cue(body))?.text)
}
fn err<T: std::fmt::Debug>(result: Result<T, String>, expected: &str) {
    let error = result.expect_err(expected);
    assert!(
        error.contains(expected),
        "{error:?} must contain {expected:?}"
    );
}

macro_rules! unknown_markup {
    ($($name:ident: $tag:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() { err(srt_ass(&format!("A<{}>B</{}>C",$tag,$tag)),"markup"); }
    )+};
}
#[test]
fn tab_prefixed_font_attribute() -> Check {
    let input = "A<font\tface=\"Arial\">B";
    assert_eq!(srt_ass(input)?, input);
    Ok(())
}

unknown_markup! {
    unknown_small_tag: "small", unknown_foo_tag: "foo", unknown_numeric_tag: "3", unknown_break_tag: "break",
    unknown_ruby_tag: "ruby", unknown_span_tag: "span", unknown_underscore_tag: "_name", unknown_slash_tag: "foo/bar",
}

macro_rules! reject_markup {
    ($($name:ident: ($body:literal, $reason:literal)),+ $(,)?) => {$ (
        #[test]
        fn $name() { err(srt_ass($body),$reason); }
    )+};
}
reject_markup! {
    unknown_close: ("A</unknown>B","markup"),
    attributed_italic: ("A<i class=\"x\">B</i>C","markup"),
    space_prefixed_bold: ("A< b>B</b>","markup"),
    unsupported_font_face: ("A<font face=\"Arial\">B</font>","markup"),
    unsupported_named_color: ("A<font color=\"red\">B</font>","markup"),
    empty_decoder_tag: ("A<>B","markup"),
    empty_decoder_closing_tag: ("A</>B","markup"),
    empty_decoder_doubled_slash: ("A<//>B","markup"),
    unclosed_comment_cannot_hide_ass_control: (r"A<!-- unfinished {\b1}","control syntax"),
    literal_ass_bold_is_not_safe_in_srt_donor: (r"{\b1}A","control syntax"),
    literal_ass_break_is_not_safe_in_srt_donor: (r"A\N B","control syntax"),
}

macro_rules! closing_breaks {
    ($($name:ident: $tag:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let body=format!("A{}B",$tag);
            assert_eq!(srt_ass(&body)?,r"A\NB");
            assert_eq!(visible(body,"srt".into())?,"A\nB");
            Ok(())
        }
    )+};
}
closing_breaks! {
    plain_closing_break: "</br>", uppercase_closing_break: "</BR>", self_closing_close_break: "</br/>",
    space_closing_break: "</br >", slash_space_closing_break: "</br/ >", attributed_closing_break: "</br a=\"b\">",
}

#[test]
fn closing_break_anchors_two_persian_display_lines() -> Check {
    let rtl = |value| markup::rtl(value, "srt".into(), "rtl".into(), false);
    let normalized = rtl("سلام</br>دنیا OVA".into())?;
    assert_eq!(normalized.matches("\u{200f}\u{2067}").count(), 2);
    assert_eq!(visible(normalized.clone(), "srt".into())?, "سلام\nدنیا OVA");
    assert_eq!(rtl(normalized.clone())?, normalized);
    Ok(())
}

macro_rules! literal_markup {
    ($($name:ident: $body:literal),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check { assert_eq!(srt_ass($body)?,$body); Ok(()) }
    )+};
}
literal_markup! {
    ascii_comparison: "x < 5 > y", persian_comparison: "x <۵> y", nested_angle: "A<<foo>>B",
    numeric_and_named_entities: "&amp; &#65;", tab_after_angle: "A<\tb>B", tab_after_break_name: "A<br\t>B",
    unicode_space_after_break: "A<br\u{a0}>B", incomplete_tag: "A<unfinished", nested_empty_tag: "A<<>>B",
    unfinished_comment: "A<!-- unfinished",
}

#[test]
fn formatting_is_binary_rather_than_stacked() -> Check {
    assert_eq!(
        srt_ass("A<b>B<b>C</b>D</b>E")?,
        r"A{\b1}B{\b1}C{\b0}D{\b0}E"
    );
    for tag in ['i', 'u', 's'] {
        assert_eq!(
            srt_ass(&format!("<{tag}>A</{tag}>"))?,
            format!(r"{{\{tag}1}}A{{\{tag}0}}")
        );
    }
    Ok(())
}

#[test]
fn completed_comments_can_contain_newlines_and_controls() -> Check {
    assert_eq!(srt_ass("A<!-- hidden\ncomment -->B")?, "AB");
    assert_eq!(srt_ass(r"A<!-- {\b1} hidden \N -->B")?, "AB");
    Ok(())
}

#[test]
fn decoder_breaks_at_byte_boundary_are_recognized_only_within_limit() -> Check {
    for prefix in ["<br ", "</br ", "<br/ "] {
        for attributes in ["x".repeat(128), "ی".repeat(64)] {
            let text = format!("A{prefix}{attributes}>B");
            assert_eq!(srt_ass(&text)?, text);
            assert_eq!(visible(text.clone(), "srt".into())?, text);
        }
    }
    assert_eq!(srt_ass(&format!("A<br {}>B", "x".repeat(124)))?, r"A\NB");
    Ok(())
}

#[test]
fn visibility_does_not_adopt_unknown_decoder_tags() -> Check {
    for body in ["A<small>B</small>C", "A<break>B"] {
        assert_eq!(visible(body.into(), "srt".into())?, body);
    }
    Ok(())
}

#[test]
fn unsupported_donor_refusal_preserves_caller_cue() {
    let input = Cue {
        start: 1001,
        end: 3009,
        ..cue("A<small>B</small>C")
    };
    let before = input.clone();
    err(document::srt_to_ass(input.clone()), "markup");
    assert_eq!(input, before);
}

#[test]
fn srt_donor_floors_both_timestamps_and_collapsed_timing_is_rejected() -> Check {
    let c = document::srt_to_ass(Cue {
        start: 1001,
        end: 3009,
        ..cue("A\r\nB")
    })?;
    assert_eq!((c.start, c.end, c.text.as_str()), (1000, 3000, r"A\NB"));
    err(
        document::srt_to_ass(Cue {
            start: 1001,
            end: 1009,
            ..cue("A")
        }),
        "collapses",
    );
    Ok(())
}

#[test]
fn unterminated_break_whitespace_remains_intact() -> Check {
    for sep in [" ", "\t", "\u{a0}"] {
        let body = format!("A<br{}", sep.repeat(50_000));
        assert_eq!(srt_ass(&body)?, body);
    }
    Ok(())
}

#[test]
fn break_dialect_accepts_ascii_space_attributes_only() -> Check {
    for (tag, expected) in [
        ("<br x=\"1\">", r"A\NB"),
        ("</br x=\"1\">", r"A\NB"),
        ("<br\tx=\"1\">", "A<br\tx=\"1\">B"),
        ("<br\u{a0}x=\"1\">", "A<br\u{a0}x=\"1\">B"),
    ] {
        assert_eq!(srt_ass(&format!("A{tag}B"))?, expected);
    }
    Ok(())
}

#[test]
fn default_samples_cover_middle_closing_break() -> Check {
    let doc = Document {
        kind: "srt".into(),
        cues: vec![
            cue("A"),
            Cue {
                start: 3000,
                end: 4000,
                ..cue("B</br>C")
            },
            Cue {
                start: 5000,
                end: 6000,
                ..cue("D")
            },
        ],
        ..Document::default()
    };
    assert!(
        sampling::samples(&doc, false, &[])?
            .iter()
            .any(|sample| sample["time_seconds"] == 3.5)
    );
    Ok(())
}

fn ass(text: &str) -> Result<Document, String> {
    let mut doc = document::ass_template(None, "Fixture", 1920, 1080)?;
    let mut cue = cue(text);
    cue.fields.insert("style".into(), "Default".into());
    doc.cues.push(cue);
    Ok(doc)
}

fn add_style(doc: &mut Document, name: &str) {
    let mut row = doc.styles["Default"].clone();
    row[0] = name.into();
    doc.styles.insert(name.into(), row);
}

#[test]
fn unsupported_srt_donor_does_not_add_default_style() -> Check {
    let mut base = ass("Base")?;
    add_style(&mut base, "Base");
    base.styles.shift_remove("Default");
    base.cues[0].fields.insert("style".into(), "Base".into());
    let before = base.clone();
    let donor = document::parse(
        &SOURCE.replace("Plain dialogue", "<font face=\"Arial\">A</font>"),
        "srt",
    )?;
    err(
        review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true),
        "markup",
    );
    assert_eq!(base, before);
    assert!(!base.styles.contains_key("Default"));
    Ok(())
}

#[test]
fn undefined_donor_reset_keeps_both_inputs_unchanged() -> Check {
    let mut base = ass("Base")?;
    let donor = ass(r"{\rMissing}Hi")?;
    let before = (base.clone(), donor.clone());
    err(
        review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true),
        "undefined style",
    );
    assert_eq!((base, donor), before);
    Ok(())
}

#[test]
fn conflicting_donor_fonts_do_not_leave_namespaced_styles() -> Check {
    let mut base = ass("Base")?;
    let mut donor = ass("Donor")?;
    base.sections.insert(
        2,
        (
            "[Fonts]".into(),
            vec!["fontname: fixture.ttf".into(), "!!!!".into()],
        ),
    );
    donor.sections.insert(
        2,
        (
            "[Fonts]".into(),
            vec!["fontname: fixture.ttf".into(), "####".into()],
        ),
    );
    let before = base.clone();
    err(
        review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true),
        "font sets",
    );
    assert_eq!(base, before);
    Ok(())
}

#[test]
fn successful_donor_remaps_reset_and_preserves_original_cue() -> Check {
    let mut base = ass("Base")?;
    let donor = ass(r"{\r(Default)}Hi")?;
    let before = donor.clone();
    let merged = review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true)?;
    assert_eq!(merged[0].text, r"{\r(s0002__Default)}Hi");
    assert_eq!(merged[0].fields["style"], "s0002__Default");
    assert_eq!(donor, before);
    Ok(())
}

#[test]
fn failed_late_style_collision_does_not_mutate_base() -> Check {
    let mut base = ass("Base")?;
    let mut donor = ass("Donor")?;
    add_style(&mut donor, "Other");
    add_style(&mut base, "s0002__Other");
    let before = base.clone();
    err(
        review::donor(&mut base, &donor, donor.cues.clone(), "s0002", true),
        "collision",
    );
    assert_eq!(base, before);
    assert!(!base.styles.contains_key("s0002__Default"));
    Ok(())
}

fn sampling_doc(n: i64, amend: impl Fn(i64, &mut Cue)) -> Document {
    Document {
        kind: "ass".into(),
        cues: (1..=n)
            .map(|i| {
                let mut cue = Cue {
                    id: format!("c{i:06}"),
                    start: i * 2000 - 1000,
                    end: i * 2000,
                    text: "متن".into(),
                    ..Cue::default()
                };
                cue.fields.insert("style".into(), "Default".into());
                amend(i, &mut cue);
                cue
            })
            .collect(),
        ..Document::default()
    }
}

#[test]
fn legacy_effects_sample_every_event_at_each_phase() -> Check {
    for effect in ["Banner;1;0;0", "Scroll up;0;720;1", "Scroll down;0;720;1"] {
        let plan = sampling::samples(
            &sampling_doc(3, |_, cue| {
                cue.fields.insert("effect".into(), effect.into());
            }),
            false,
            &[],
        )?;
        for index in [1, 2, 3] {
            let times = plan
                .iter()
                .filter(|sample| {
                    sample["cue_indices"]
                        .as_array()
                        .is_some_and(|indices| indices.contains(&json!(index)))
                })
                .map(|sample| &sample["time_seconds"])
                .collect::<Vec<_>>();
            assert_eq!(times.len(), 3, "effect {effect} index {index}");
            if index == 2 {
                assert_eq!(times, [3.1, 3.5, 3.9]);
            }
        }
    }
    Ok(())
}

macro_rules! sample_fields {
    ($($name:ident: ($field:literal,$tag:literal)),+ $(,)?) => {$ (
        #[test]
        fn $name() -> Check {
            let doc=sampling_doc(3, |i,cue| if $field.is_empty() {
                if i==2 {cue.text=format!("{{{}}}متن",$tag);}
            } else {cue.fields.insert($field.into(),if i==2 {"80".into()} else {"0".into()});});
            let plan=sampling::samples(&doc,false,&[])?;
            assert!(plan.iter().any(|sample|sample["cue_indices"].as_array().is_some_and(|indices|indices.contains(&json!(2)))));
            Ok(())
        }
    )+};
}
sample_fields! {
    layer_creates_distinct_signature: ("layer",""),
    left_margin_creates_distinct_signature: ("marginl",""),
    right_margin_creates_distinct_signature: ("marginr",""),
    vertical_margin_creates_distinct_signature: ("marginv",""),
    rotation_creates_distinct_signature: ("",r"\fr45"),
    blur_creates_distinct_signature: ("",r"\be1"),
    scale_creates_distinct_signature: ("",r"\fsc80"),
}

#[test]
fn static_samples_deduplicate_and_all_cues_obeys_budget() -> Check {
    let doc = sampling_doc(100, |_, _| {});
    assert_eq!(sampling::samples(&doc, false, &[])?.len(), 2);
    assert_eq!(sampling::samples(&doc, true, &[])?.len(), 100);
    let doc = sampling_doc(sampling::MAX_RENDER_FRAMES as i64 + 1, |_, _| {});
    err(sampling::samples(&doc, true, &[]), "budget");
    Ok(())
}

#[test]
fn empty_sample_plan_has_a_controlled_refusal() {
    err(
        sampling::samples(&sampling_doc(0, |_, _| {}), false, &[]),
        "at least one cue",
    );
}
