use super::*;
use std::{env, fs::OpenOptions};

fn probe_labeled_channels(layout: &str) -> bool {
    let mut probe = Command::new("ffprobe");
    probe.args(["-f", "lavfi"]);
    let source = format!("anullsrc=cl={layout}:r=16000");
    query_front_center(
        probe,
        Path::new(&source),
        FfmpegDeadline::new(Duration::from_secs(5)),
        "a:0",
    )
    .unwrap()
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
