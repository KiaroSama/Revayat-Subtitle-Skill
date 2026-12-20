use super::*;
use std::{env, fs::OpenOptions};

fn probe_labeled_channels(layout: &str) -> bool {
    let mut probe = Command::new("ffprobe");
    probe.args(["-f", "lavfi"]);
    let source = format!("anullsrc=cl={layout}:r=16000");
    query_audio_probe(
        probe,
        Path::new(&source),
        FfmpegDeadline::new(Duration::from_secs(5)),
        "a:0",
    )
    .unwrap()
    .has_center
}

#[test]
fn comma_in_a_channel_name_preserves_the_physical_center() {
    for layout in [r"FC@A\,B+FL+FR", r"FL@A\,B+FR+FC"] {
        assert!(probe_labeled_channels(layout), "{layout}");
    }
}

#[test]
fn plus_in_a_channel_name_does_not_create_a_physical_center() {
    // Four backslashes pass one escaped plus through both lavfi option parsers.
    assert!(!probe_labeled_channels(r"FL+FR+BC@X\\\\+FC"));
}

fn owned_fixture(directory: &Path, role: &str, finish: bool) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "audio::tests::ffmpeg_timeout_kills_descendants_and_reaps_leader",
        ])
        .env("SUBSYNC_FFMPEG_FIXTURE_DIR", directory)
        .env("SUBSYNC_FFMPEG_FIXTURE_ROLE", role)
        .env(
            "SUBSYNC_FFMPEG_FIXTURE_FINISH",
            if finish { "1" } else { "0" },
        );
    command
}

fn marker(directory: &Path, role: &str) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(role))
        .unwrap()
}

#[test]
#[expect(
    clippy::zombie_processes,
    reason = "The fixture intentionally exits before its descendant to verify owner cleanup"
)]
fn ffmpeg_timeout_kills_descendants_and_reaps_leader() {
    if let Some(directory) = env::var_os("SUBSYNC_FFMPEG_FIXTURE_DIR") {
        let directory = Path::new(&directory);
        let role = env::var("SUBSYNC_FFMPEG_FIXTURE_ROLE").unwrap();
        let finish = env::var("SUBSYNC_FFMPEG_FIXTURE_FINISH").unwrap() == "1";
        let lock = marker(directory, &role);
        lock.lock().unwrap();
        fs::write(directory.join(format!("{role}.ready")), b"ready").unwrap();
        if role == "leader" {
            let mut descendant = owned_fixture(directory, "descendant", finish)
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            while !directory.join("descendant.ready").is_file() {
                if let Some(status) = descendant.try_wait().unwrap() {
                    panic!("descendant exited before it was ready: {status}");
                }
                assert!(Instant::now() < deadline, "descendant never started");
                thread::sleep(POLL);
            }
            if finish {
                return;
            }
        }
        // Bound the fixture independently so a broken supervisor cannot leave it running.
        thread::sleep(Duration::from_secs(9));
        return;
    }

    for finish in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let before = Instant::now();
        let outcome = run_ffmpeg_to_files(
            owned_fixture(directory.path(), "leader", finish),
            FfmpegDeadline::new(Duration::from_secs(3)),
        );
        if finish {
            assert!(outcome.unwrap().0.success());
        } else {
            let error = outcome.unwrap_err().to_string();
            assert!(error.contains("timed out"), "{error}");
            assert!(!error.contains("cleanup failed"), "{error}");
        }
        assert!(before.elapsed() < Duration::from_secs(8));
        for role in ["leader", "descendant"] {
            assert!(directory.path().join(format!("{role}.ready")).is_file());
            let file = marker(directory.path(), role);
            let deadline = Instant::now() + Duration::from_secs(1);
            while file.try_lock().is_err() {
                assert!(Instant::now() < deadline, "{role} is still running");
                thread::sleep(POLL);
            }
        }
    }
}

#[test]
fn front_center_requires_a_supported_layout_and_audible_pcm() {
    for (channels, layout) in [
        (6, "5.1"),
        (6, "5.1(side)"),
        (8, "7.1"),
        (3, "3.0"),
        (4, "4.0"),
        (5, "5.0(side)"),
        (6, "6.0"),
        (8, "7.1(wide-side)"),
        (3, "3 channels (FC@Voice+LFE+BC)"),
    ] {
        assert!(has_front_center_channel(channels, layout));
    }
    for (channels, layout) in [
        (1, "mono"),
        (2, "stereo"),
        (4, "quad"),
        (3, "2.1"),
        (3, "3 channels (FL+FR+TFC)"),
        (3, "FL+FR+BFC"),
        (3, "FL+FR+BC@FC"),
        (6, "6.0(front)"),
    ] {
        assert!(!has_front_center_channel(channels, layout));
    }
    assert!(!audible_center(&[]));
    assert!(!audible_center(&[0, 19, -19]));
    assert!(audible_center(&[20, -20]));
}

#[test]
fn streaming_pcm_carries_odd_reads() {
    struct Odd<'a>(&'a [u8]);
    impl Read for Odd<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let limit = buf.len().min(3);
            self.0.read(&mut buf[..limit])
        }
    }
    assert_eq!(
        decode_pcm_reader(&mut Odd(&[1, 0, 2, 0, 255, 255]), 6).unwrap(),
        [1, 2, -1]
    );
}

#[test]
fn audio_probe_parses_multi_stream_and_missing_layout() {
    let multi = br#"{"streams":[
        {"index":1,"channels":6,"channel_layout":"5.1(side)"},
        {"index":2,"channels":2,"channel_layout":"stereo"}
    ]}"#;
    assert_eq!(
        parse_audio_probe(multi),
        AudioProbe {
            has_center: true,
            first_index: Some(1),
        }
    );
    let missing_layout = br#"{"streams":[{"index":3,"channels":6}]}"#;
    assert_eq!(
        parse_audio_probe(missing_layout),
        AudioProbe {
            has_center: false,
            first_index: Some(3),
        }
    );
    assert_eq!(
        parse_audio_probe(br#"{"streams":[]}"#),
        AudioProbe::default()
    );
    assert_eq!(map_selector("a:m:language:jpn", Some(1)).unwrap(), "0:1");
    assert!(map_selector("a:m:language:jpn", None).is_err());
    assert_eq!(map_selector("a:0", Some(1)).unwrap(), "0:a:0");
}

#[test]
fn dual_same_language_tracks_record_center_trace_and_extract_first_stream() {
    let directory = tempfile::tempdir().unwrap();
    let mkv = directory.path().join("dual-jpn-trace.mkv");
    let created = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.75|0.75:c=stereo:s=16000:d=0.2",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.25|0|0.125|0|0|0:c=5.1:s=16000:d=0.2",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.5|0.5:c=stereo:s=16000:d=0.2",
            "-map",
            "0:a",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=jpn",
            "-metadata:s:a:2",
            "language=jpn",
            "-c:a",
            "flac",
        ])
        .arg(&mkv)
        .output()
        .unwrap();
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let mut trace = None;
    let samples = extract_with_trace(
        &mkv,
        "ffmpeg",
        Duration::from_secs(5),
        "a:m:language:jpn",
        &mut trace,
    )
    .unwrap();
    assert_eq!(samples.len(), 3200);
    assert!(samples.iter().all(|&sample| sample == 4096));
    let probe = trace.expect("audio probe trace");
    assert!(probe.has_center);
    assert!(matches!(probe.mode, crate::diagnostics::AudioMix::Center));
}
