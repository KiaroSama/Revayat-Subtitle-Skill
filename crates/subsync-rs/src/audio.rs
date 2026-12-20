use crate::{SyncError, check_cancelled, publication::stage_file};
use process_wrap::std::{ChildWrapper, CommandWrap};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

pub const VIDEO_SAMPLE_RATE: u32 = 16_000;
pub const DEFAULT_FFMPEG_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_FFMPEG_TIMEOUT: Duration = Duration::from_secs(86_400);
const BYTE_LIMIT: &str = "output exceeded its byte limit";
const POLL: Duration = Duration::from_millis(10);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
// Longer decoded audio cannot fit in the aligner's 2^22 10 ms frames.
const MAX_PCM_BYTES: u64 =
    crate::align::MAX_TIMELINE_FRAMES as u64 * (VIDEO_SAMPLE_RATE as u64 / 100) * 2;
pub const MAX_WAV_BYTES: u64 = MAX_PCM_BYTES + 4096;
const MAX_DIAGNOSTIC_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy)]
struct FfmpegDeadline {
    started: Instant,
    timeout: Duration,
}

impl FfmpegDeadline {
    fn new(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
        }
    }

    fn remaining(self) -> Result<Duration, SyncError> {
        check_cancelled()?;
        let remaining = self.timeout.saturating_sub(self.started.elapsed());
        if remaining.is_zero() {
            return Err(SyncError::Ffmpeg(format!(
                "timed out after {} seconds",
                self.timeout.as_secs_f64()
            )));
        }
        Ok(remaining)
    }
}

pub fn extract_pcm_via_ffmpeg(video_path: &Path, ffmpeg_bin: &str) -> Result<Vec<i16>, SyncError> {
    extract_pcm_via_ffmpeg_with_timeout(video_path, ffmpeg_bin, DEFAULT_FFMPEG_TIMEOUT)
}

pub fn extract_pcm_via_ffmpeg_with_timeout(
    video_path: &Path,
    ffmpeg_bin: &str,
    timeout: Duration,
) -> Result<Vec<i16>, SyncError> {
    extract_pcm_via_ffmpeg_with_stream(video_path, ffmpeg_bin, timeout, "a:0")
}

pub fn validate_audio_stream(spec: &str) -> Result<String, SyncError> {
    let index = spec.strip_prefix("a:").unwrap_or(spec);
    if let Ok(number) = index.parse::<u8>()
        && number <= 64
        && index == number.to_string()
    {
        return Ok(format!("a:{number}"));
    }
    if spec.strip_prefix("a:m:language:").is_some_and(|language| {
        (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase())
    }) {
        return Ok(spec.to_owned());
    }
    Err(SyncError::Config("invalid audio stream selector".into()))
}

pub fn extract_pcm_via_ffmpeg_with_stream(
    video_path: &Path,
    ffmpeg_bin: &str,
    timeout: Duration,
    stream: &str,
) -> Result<Vec<i16>, SyncError> {
    extract_with_trace(video_path, ffmpeg_bin, timeout, stream, &mut None)
}

#[doc(hidden)]
pub fn extract_with_trace(
    video_path: &Path,
    ffmpeg_bin: &str,
    timeout: Duration,
    stream: &str,
    trace: &mut Option<crate::diagnostics::AudioProbeTrace>,
) -> Result<Vec<i16>, SyncError> {
    check_cancelled()?;
    if ffmpeg_bin.trim().is_empty() {
        return Err(SyncError::Config(
            "FFmpeg executable must not be empty".into(),
        ));
    }
    let stream = validate_audio_stream(stream)?;
    if timeout.is_zero() || timeout > MAX_FFMPEG_TIMEOUT {
        return Err(SyncError::Config(
            "FFmpeg timeout must be greater than 0 and at most 86400 seconds".into(),
        ));
    }
    let deadline = FfmpegDeadline::new(timeout);
    let video = fs::canonicalize(video_path).map_err(|e| SyncError::io("Open video input", e))?;
    let probe_deadline = FfmpegDeadline {
        timeout: timeout.min(Duration::from_secs(15)),
        ..deadline
    };
    let probe = probe_audio_stream(&video, ffmpeg_bin, probe_deadline, &stream)?;
    deadline.remaining()?;
    let map_spec = map_selector(&stream, probe.first_index)?;

    if probe.has_center {
        match extract_stream(&video, ffmpeg_bin, deadline, true, &map_spec) {
            Ok(pcm) if audible_center(&pcm) => {
                deadline.remaining()?;
                *trace = Some(crate::diagnostics::AudioProbeTrace {
                    has_center: probe.has_center,
                    mode: crate::diagnostics::AudioMix::Center,
                });
                return Ok(pcm);
            }
            Err(SyncError::Cancelled) => return Err(SyncError::Cancelled),
            Err(SyncError::Ffmpeg(message)) if message.starts_with(BYTE_LIMIT) => {
                return Err(SyncError::Ffmpeg(message));
            }
            _ => {
                deadline.remaining()?;
            }
        }
    }
    let pcm = extract_stream(&video, ffmpeg_bin, deadline, false, &map_spec)?;
    deadline.remaining()?;
    *trace = Some(crate::diagnostics::AudioProbeTrace {
        has_center: probe.has_center,
        mode: crate::diagnostics::AudioMix::Downmix,
    });
    Ok(pcm)
}

fn has_front_center_channel(channels: u32, layout: &str) -> bool {
    if channels < 3 {
        return false;
    }
    // FFprobe reports a standard layout by name, or a channel list such as "3 channels (FL+FR+FC)".
    if matches!(
        layout,
        "3.0"
            | "3.1"
            | "4.0"
            | "4.1"
            | "5.0"
            | "5.0(side)"
            | "5.1"
            | "5.1(side)"
            | "6.0"
            | "6.1"
            | "6.1(back)"
            | "7.0"
            | "7.0(front)"
            | "7.1"
            | "7.1(wide)"
            | "7.1(wide-side)"
            | "3.1.2"
            | "5.1.2"
            | "5.1.4"
            | "7.1.2"
            | "7.1.4"
            | "7.2.3"
            | "9.1.4"
            | "9.1.6"
            | "hexagonal"
            | "octagonal"
            | "hexadecagonal"
            | "22.2"
    ) {
        return true;
    }
    let list = layout
        .strip_suffix(')')
        .and_then(|layout| layout.split_once(" channels ("))
        .map_or(layout, |(_, list)| list);
    // A display name can contain '+', making the serialized channel sequence ambiguous.
    let mut identifiers = list.split('+');
    identifiers.clone().count() == channels as usize
        && identifiers.any(|channel| channel.split('@').next() == Some("FC"))
}

fn audible_center(pcm: &[i16]) -> bool {
    !pcm.is_empty()
        && pcm
            .iter()
            .map(|&sample| f64::from(sample).powi(2))
            .sum::<f64>()
            >= 400.0 * pcm.len() as f64
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct AudioProbe {
    has_center: bool,
    first_index: Option<u32>,
}

fn map_selector(stream: &str, first_index: Option<u32>) -> Result<String, SyncError> {
    if stream.starts_with("a:m:language:") {
        let index = first_index.ok_or_else(|| {
            SyncError::Audio("could not resolve one language-selected audio stream; use a numeric selector or a working FFprobe".into())
        })?;
        Ok(format!("0:{index}"))
    } else {
        Ok(format!("0:{stream}"))
    }
}

fn parse_audio_probe(bytes: &[u8]) -> AudioProbe {
    #[derive(serde::Deserialize)]
    struct Probe {
        streams: Vec<AudioStream>,
    }
    #[derive(serde::Deserialize)]
    struct AudioStream {
        index: u32,
        #[serde(default)]
        channels: u32,
        #[serde(default)]
        channel_layout: String,
    }
    serde_json::from_slice::<Probe>(bytes)
        .ok()
        .and_then(|probe| probe.streams.into_iter().next())
        .map(|stream| AudioProbe {
            has_center: has_front_center_channel(stream.channels, &stream.channel_layout),
            first_index: Some(stream.index),
        })
        .unwrap_or_default()
}

fn probe_audio_stream(
    video: &Path,
    ffmpeg_bin: &str,
    deadline: FfmpegDeadline,
    stream: &str,
) -> Result<AudioProbe, SyncError> {
    let ffmpeg = Path::new(ffmpeg_bin);
    let probe = ffmpeg.with_file_name(
        if ffmpeg
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            "ffprobe.exe"
        } else {
            "ffprobe"
        },
    );
    query_audio_probe(Command::new(probe), video, deadline, stream)
}

fn query_audio_probe(
    mut command: Command,
    video: &Path,
    deadline: FfmpegDeadline,
    stream: &str,
) -> Result<AudioProbe, SyncError> {
    command
        .args([
            "-v",
            "error",
            "-select_streams",
            stream,
            "-show_entries",
            "stream=index,channels,channel_layout",
            "-of",
            "json",
        ])
        .arg(video);
    let (status, mut stdout, _) = match run_ffmpeg_to_files(command, deadline) {
        Ok(files) => files,
        Err(SyncError::Cancelled) => return Err(SyncError::Cancelled),
        Err(_) => return Ok(AudioProbe::default()),
    };
    if !status.success() {
        return Ok(AudioProbe::default());
    }
    let mut bytes = Vec::new();
    if Read::by_ref(&mut stdout)
        .take(65_537)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > 65_536
    {
        return Ok(AudioProbe::default());
    }
    Ok(parse_audio_probe(&bytes))
}

fn extract_stream(
    video: &Path,
    ffmpeg_bin: &str,
    deadline: FfmpegDeadline,
    center: bool,
    map_spec: &str,
) -> Result<Vec<i16>, SyncError> {
    let mut command = Command::new(ffmpeg_bin);
    command
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(video)
        .args(["-map", map_spec, "-vn", "-ar", "16000"]);
    let filter = if center {
        "pan=mono|c0=FC,aresample=async=1:first_pts=0"
    } else {
        command.args(["-ac", "1"]);
        "aresample=async=1:first_pts=0"
    };
    command.args(["-af", filter, "-f", "s16le", "-"]);
    let (status, mut stdout, stderr) = run_ffmpeg_to_files(command, deadline)?;
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        let message = stderr.lines().next().unwrap_or("no error output");
        return Err(SyncError::Ffmpeg(format!("{status}: {message}")));
    }
    let len = stdout
        .metadata()
        .map_err(|error| SyncError::io("Read FFmpeg PCM", error))?
        .len();
    decode_pcm_reader(&mut stdout, len)
}

fn run_ffmpeg_to_files(
    mut command: Command,
    deadline: FfmpegDeadline,
) -> Result<(ExitStatus, File, Vec<u8>), SyncError> {
    // Capture in anonymous files so inherited pipe handles cannot hang a reader during cleanup.
    let capture = |error| SyncError::io("Capture FFmpeg output", error);
    let (mut stdout, mut stderr) = (
        tempfile::tempfile().map_err(capture)?,
        tempfile::tempfile().map_err(capture)?,
    );
    command
        .stdin(Stdio::null())
        .stdout(stdout.try_clone().map_err(capture)?)
        .stderr(stderr.try_clone().map_err(capture)?);
    let mut command = CommandWrap::from(command);
    #[cfg(windows)]
    command
        .wrap(process_wrap::std::KillOnDrop)
        .wrap(process_wrap::std::JobObject);
    #[cfg(unix)]
    command.wrap(process_wrap::std::ProcessGroup::leader());
    deadline.remaining()?;
    let mut child = command
        .spawn()
        .map_err(|e| SyncError::io("Start FFmpeg", e))?;
    drop(command);
    let outcome = await_ffmpeg(child.as_mut(), [&stdout, &stderr], deadline);
    let cleanup = terminate(child.as_mut());
    let status = match (outcome, cleanup) {
        (Ok(()), Ok(status)) => status,
        (Err(error), Ok(_)) => return Err(error),
        (Ok(()), Err(cleanup)) => {
            return Err(SyncError::io("Clean up FFmpeg process tree", cleanup));
        }
        (Err(error), Err(cleanup)) => {
            return Err(SyncError::Ffmpeg(format!(
                "{error}; FFmpeg process tree cleanup failed: {cleanup}"
            )));
        }
    };
    if stdout.metadata().map_err(capture)?.len() > MAX_PCM_BYTES
        || stderr.metadata().map_err(capture)?.len() > MAX_DIAGNOSTIC_BYTES
    {
        return Err(SyncError::Ffmpeg(BYTE_LIMIT.into()));
    }
    stdout.rewind().map_err(capture)?;
    stderr.rewind().map_err(capture)?;
    let mut diagnostic = Vec::new();
    stderr
        .take(8192)
        .read_to_end(&mut diagnostic)
        .map_err(capture)?;
    Ok((status, stdout, diagnostic))
}

fn await_ffmpeg(
    child: &mut dyn ChildWrapper,
    streams: [&File; 2],
    deadline: FfmpegDeadline,
) -> Result<(), SyncError> {
    loop {
        let remaining = deadline.remaining()?;
        if leader_exited(child).map_err(|e| SyncError::io("Check FFmpeg status", e))? {
            return Ok(());
        }
        for (stream, limit) in streams
            .into_iter()
            .zip([MAX_PCM_BYTES, MAX_DIAGNOSTIC_BYTES])
        {
            if stream
                .metadata()
                .map_err(|e| SyncError::io("Check FFmpeg output size", e))?
                .len()
                > limit
            {
                return Err(SyncError::Ffmpeg(BYTE_LIMIT.into()));
            }
        }
        thread::sleep(POLL.min(remaining));
    }
}

#[cfg(unix)]
fn child_pid(child: &dyn ChildWrapper) -> io::Result<rustix::process::Pid> {
    i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .ok_or_else(|| io::Error::other("invalid child PID"))
}

#[cfg(unix)]
fn leader_exited(child: &mut dyn ChildWrapper) -> io::Result<bool> {
    use rustix::{
        io::Errno,
        process::{WaitId, WaitIdOptions, waitid},
    };

    let pid = child_pid(child)?;
    // Do not reap the leader before terminating its process group.
    match waitid(
        WaitId::Pid(pid),
        WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
    ) {
        Ok(status) => Ok(status.is_some()),
        Err(Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(windows)]
fn leader_exited(child: &mut dyn ChildWrapper) -> io::Result<bool> {
    Ok(child.inner_mut().try_wait()?.is_some())
}

fn terminate(child: &mut dyn ChildWrapper) -> io::Result<ExitStatus> {
    #[cfg(unix)]
    match rustix::process::kill_process_group(child_pid(child)?, rustix::process::Signal::KILL) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => (),
        Err(error) => return Err(error.into()),
    }
    #[cfg(windows)]
    if let Err(error) = child.start_kill() {
        return child.try_wait()?.ok_or(error);
    }
    let deadline = Instant::now() + CLEANUP_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => (),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
            Err(error) => return Err(error),
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "FFmpeg did not exit after termination",
            ));
        }
        thread::sleep(POLL.min(remaining));
    }
}

/// Read RIFF/WAVE mono PCM16 with one format and one data chunk, in either order.
pub fn read_wav_pcm16(path: &Path) -> Result<(u32, Vec<i16>), SyncError> {
    read_wav_with_preflight(path, |_, _| Ok(()))
}

pub(crate) fn read_wav_with_preflight(
    path: &Path,
    preflight: impl FnOnce(u32, u64) -> Result<(), SyncError>,
) -> Result<(u32, Vec<i16>), SyncError> {
    let read_error = |e| SyncError::io("Read WAV input", e);
    check_cancelled()?;
    let mut wav = crate::open_bounded_regular_file(path, MAX_WAV_BYTES).map_err(read_error)?;
    let initial = wav.metadata().map_err(read_error)?;
    let mut riff = [0; 12];
    if initial.len() < riff.len() as u64 {
        return Err(SyncError::Audio("expected a RIFF/WAVE file".into()));
    }
    wav.read_exact(&mut riff).map_err(read_error)?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return Err(SyncError::Audio("expected a RIFF/WAVE file".into()));
    }
    let end = 8 + u64::from(u32_at(&riff, 4)?);
    if !(12..=initial.len()).contains(&end) {
        return Err(SyncError::Audio("invalid RIFF length".into()));
    }
    let mut offset = 12;
    let mut rate = None;
    let mut data = None;
    while offset < end {
        check_cancelled()?;
        if end - offset < 8 {
            return Err(SyncError::Audio("truncated WAV chunk header".into()));
        }
        wav.seek(SeekFrom::Start(offset)).map_err(read_error)?;
        let mut header = [0; 8];
        wav.read_exact(&mut header).map_err(read_error)?;
        let len = u64::from(u32_at(&header, 4)?);
        offset += 8;
        if len > end - offset {
            return Err(SyncError::Audio("truncated WAV chunk".into()));
        }
        match &header[..4] {
            b"fmt " => {
                if rate.is_some() {
                    return Err(SyncError::Audio("duplicate WAV format chunk".into()));
                }
                let mut format = [0; 40];
                let chunk = &mut format[..len.min(40) as usize];
                wav.read_exact(chunk).map_err(read_error)?;
                if chunk.len() < 16
                    || !pcm_format(chunk)?
                    || u16_at(chunk, 2)? != 1
                    || u16_at(chunk, 14)? != 16
                    || u16_at(chunk, 12)? != 2
                {
                    return Err(SyncError::Audio("WAV must be 16-bit mono PCM".into()));
                }
                rate = Some(wav_rate(u32_at(chunk, 4)?)?);
            }
            b"data" if data.is_none() => data = Some((offset, len)),
            b"data" => return Err(SyncError::Audio("duplicate WAV data chunk".into())),
            _ => {}
        }
        offset += len + len % 2;
        if offset > end {
            return Err(SyncError::Audio("missing WAV padding byte".into()));
        }
    }
    let rate = rate.ok_or_else(|| SyncError::Audio("missing WAV format chunk".into()))?;
    let (offset, len) = data.ok_or_else(|| SyncError::Audio("missing WAV data chunk".into()))?;
    if len == 0 || !len.is_multiple_of(2) {
        return Err(SyncError::Audio(
            "PCM data is empty or ends in a partial sample".into(),
        ));
    }
    preflight(rate, len / 2)?;
    wav.seek(SeekFrom::Start(offset)).map_err(read_error)?;
    let pcm = decode_pcm_region(&mut wav, len, "Read WAV PCM")?;
    let final_meta = wav.metadata().map_err(read_error)?;
    let named_meta = fs::metadata(path).map_err(read_error)?;
    if !same_wav_snapshot(&initial, &final_meta) || !same_wav_snapshot(&initial, &named_meta) {
        return Err(SyncError::Audio("WAV input changed while reading".into()));
    }
    check_cancelled()?;
    Ok((rate, pcm))
}

fn same_wav_snapshot(initial: &fs::Metadata, current: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (initial.dev(), initial.ino()) != (current.dev(), current.ino()) {
            return false;
        }
    }
    initial.len() == current.len()
        && initial.modified().ok() == current.modified().ok()
        && initial.created().ok() == current.created().ok()
}

pub fn write_wav_pcm16(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<(), SyncError> {
    let sample_rate = wav_rate(sample_rate)?;
    let len = u32::try_from(samples.len())
        .ok()
        .and_then(|len| len.checked_mul(2))
        .filter(|&len| len <= u32::MAX - 36)
        .ok_or_else(|| SyncError::Audio("samples exceed the RIFF size limit".into()))?;
    stage_file(path, |file| {
        let mut wav = BufWriter::new(file);
        wav.write_all(b"RIFF")?;
        wav.write_all(&(36 + len).to_le_bytes())?;
        wav.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
        wav.write_all(&sample_rate.to_le_bytes())?;
        wav.write_all(&(sample_rate * 2).to_le_bytes())?;
        wav.write_all(b"\x02\0\x10\0data")?;
        wav.write_all(&len.to_le_bytes())?;
        for sample in samples {
            wav.write_all(&sample.to_le_bytes())?;
        }
        wav.flush()
    })?
    .publish()
}

fn wav_rate(rate: u32) -> Result<u32, SyncError> {
    if (8000..=192_000).contains(&rate) {
        Ok(rate)
    } else {
        Err(SyncError::Audio(
            "WAV sample rate must be between 8000 and 192000 Hz".into(),
        ))
    }
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, SyncError> {
    bytes
        .get(offset..offset + 2)
        .and_then(|value| value.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| SyncError::Audio("truncated 16-bit WAV field".into()))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, SyncError> {
    bytes
        .get(offset..offset + 4)
        .and_then(|value| value.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| SyncError::Audio("truncated 32-bit WAV field".into()))
}

fn pcm_format(chunk: &[u8]) -> Result<bool, SyncError> {
    const PCM_GUID: [u8; 16] = [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
    Ok(match u16_at(chunk, 0)? {
        1 => true,
        0xfffe if chunk.len() >= 40 => {
            matches!(u16_at(chunk, 18)?, 0 | 16) && chunk[24..40] == PCM_GUID
        }
        _ => false,
    })
}

fn decode_pcm_reader(reader: &mut impl Read, expected_len: u64) -> Result<Vec<i16>, SyncError> {
    if expected_len > MAX_PCM_BYTES {
        return Err(SyncError::Ffmpeg(BYTE_LIMIT.into()));
    }
    decode_pcm_region(reader, expected_len, "Read FFmpeg PCM")
}

fn decode_pcm_region(
    reader: &mut impl Read,
    expected_len: u64,
    operation: &str,
) -> Result<Vec<i16>, SyncError> {
    let mut out = Vec::with_capacity((expected_len / 2) as usize);
    let mut buffer = [0; 65536];
    let mut carry = 0;
    let mut remaining = expected_len;
    while remaining > 0 {
        check_cancelled()?;
        let limit = buffer.len().min(remaining as usize + carry);
        let count = match reader.read(&mut buffer[carry..limit]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result.map_err(|error| SyncError::io(operation, error))?,
        };
        if count == 0 {
            break;
        }
        remaining -= count as u64;
        let end = count + carry;
        out.extend(
            buffer[..end]
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes),
        );
        carry = end % 2;
        if carry != 0 {
            buffer[0] = buffer[end - 1];
        }
    }
    if remaining != 0 || carry != 0 || out.is_empty() {
        return Err(SyncError::Audio("invalid PCM sample length".into()));
    }
    Ok(out)
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
