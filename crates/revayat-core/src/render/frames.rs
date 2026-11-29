use super::renderer::run;
use crate::png_validation::{MAX_PNG_BYTES, decode_dimensions};
use crate::process_control::cancel_requested;
use crate::publication::publish_bytes;
use crate::runtime::files::read_limited;
use crate::workflow::contract::{io_error, value_error};
use crate::workflow::workspace::digest;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

fn args_at(
    executable: &str,
    video: Option<&str>,
    seconds: &Value,
    filter: &str,
    filename: &str,
) -> Vec<String> {
    let mut command: Vec<_> = [
        executable,
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-threads",
        "1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let seconds = seconds.to_string();
    if let Some(video) = video {
        command.extend(
            ["-ss", &seconds, "-i", video]
                .into_iter()
                .map(str::to_owned),
        );
    } else {
        command.extend(
            ["-f", "lavfi", "-i", "color=c=0x202020:s=1280x720:r=1:d=1"]
                .into_iter()
                .map(str::to_owned),
        );
    }
    let filters = format!("settb=AVTB,setpts=PTS-STARTPTS+{seconds}/TB,{filter}");
    command.extend(
        [
            "-filter_threads",
            "1",
            "-vf",
            &filters,
            "-frames:v",
            "1",
            "-update",
            "1",
            "-pix_fmt",
            "rgb24",
            "-threads",
            "1",
            filename,
        ]
        .into_iter()
        .map(str::to_owned),
    );
    command
}

pub(super) struct FrameJob<'a> {
    pub stage: &'a Path,
    pub staged_frames: &'a Path,
    pub executable: &'a str,
    pub video: Option<&'a str>,
    pub filter: &'a str,
    pub deadline: Instant,
}

impl FrameJob<'_> {
    pub fn render(&self, required: &[Value]) -> Result<Vec<Value>, String> {
        let parallelism = thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let workers = parallelism.clamp(1, 4).min(required.len().max(1));
        let total_bytes = AtomicU64::new(0);
        parallel_frames(required.len(), workers, |i| {
            self.frame(i, required[i].clone(), &total_bytes)
        })
    }

    fn frame(&self, i: usize, mut sample: Value, total_bytes: &AtomicU64) -> Result<Value, String> {
        let Self {
            stage,
            staged_frames,
            executable,
            video,
            filter,
            deadline,
        } = *self;
        let relative = staged_frames
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| value_error("Render directory has no filename"))?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(value_error(
                "Render exceeded its 900-second episode budget; existing evidence remains intact",
            ));
        }
        let filename = format!("frame-{:04}.png", i + 1);
        let command = args_at(
            executable,
            video,
            &sample["time_seconds"],
            filter,
            &filename,
        );
        run(
            &command,
            Some(stage),
            remaining.min(Duration::from_secs(45)),
        )?;
        let path = stage.join(&filename);
        if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() >= 100) {
            return Err(value_error(
                "FFmpeg produced no image at the requested time",
            ));
        }
        let raw = read_limited(&path, MAX_PNG_BYTES as u64)?;
        let (width, height) = decode_dimensions(&raw)?;
        if total_bytes
            .fetch_add(raw.len() as u64, Ordering::Relaxed)
            .saturating_add(raw.len() as u64)
            > 2 * 1024 * 1024 * 1024
        {
            return Err(value_error(
                "Render exceeded its 2 GiB episode artifact budget",
            ));
        }
        publish_bytes(&staged_frames.join(&filename), &raw).map_err(io_error)?;
        sample["file"] = json!(format!("renders/{relative}/{filename}"));
        sample["sha256"] = json!(digest(&raw));
        sample["width"] = json!(width);
        sample["height"] = json!(height);
        Ok(sample)
    }
}

fn parallel_frames<T: Send>(
    count: usize,
    workers: usize,
    render: impl Fn(usize) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    let next = AtomicUsize::new(0);
    let aborted = AtomicBool::new(false);
    let render = &render;
    let mut results = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut results = Vec::new();
                    while !aborted.load(Ordering::Acquire) && !cancel_requested() {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= count || aborted.load(Ordering::Acquire) {
                            break;
                        }
                        let result = render(i);
                        if result.is_err() {
                            aborted.store(true, Ordering::Release);
                        }
                        results.push((i, result));
                    }
                    results
                })
            })
            .collect();
        let mut results = Vec::new();
        for handle in handles {
            results.extend(
                handle
                    .join()
                    .map_err(|_| value_error("Render worker stopped unexpectedly"))?,
            );
        }
        Ok::<_, String>(results)
    })?;
    results.sort_unstable_by_key(|(index, _)| *index);
    let frames = results
        .into_iter()
        .map(|(_, result)| result)
        .collect::<Result<Vec<_>, _>>()?;
    if frames.len() != count || cancel_requested() {
        return Err(value_error(
            "Render was cancelled; existing evidence remains intact",
        ));
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_frames_preserve_order_and_stop_after_error() -> Result<(), String> {
        assert_eq!(parallel_frames(32, 4, Ok)?, (0..32).collect::<Vec<_>>());
        let started = AtomicUsize::new(0);
        let result = parallel_frames(32, 1, |i| {
            started.fetch_add(1, Ordering::Relaxed);
            Err::<(), _>(format!("frame {i}"))
        });
        assert_eq!(result, Err("frame 0".into()));
        assert_eq!(started.load(Ordering::Relaxed), 1);
        Ok(())
    }
}
