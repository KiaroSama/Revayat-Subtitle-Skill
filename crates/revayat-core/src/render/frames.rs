use super::ProcessingMode;
use super::renderer::{format_run_error, run_process};
use crate::png_validation::{MAX_PNG_BYTES, decode_dimensions};
use crate::process_control::{RunError, cancel_requested};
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

#[derive(Clone, Copy)]
struct HardwareDecoder {
    accelerator: &'static str,
    pixel_format: &'static str,
}

fn hardware_decoders() -> &'static [HardwareDecoder] {
    const CUDA: HardwareDecoder = HardwareDecoder {
        accelerator: "cuda",
        pixel_format: "cuda",
    };
    if cfg!(windows) {
        &[
            HardwareDecoder {
                accelerator: "d3d11va",
                pixel_format: "d3d11",
            },
            CUDA,
            HardwareDecoder {
                accelerator: "dxva2",
                pixel_format: "dxva2_vld",
            },
        ]
    } else if cfg!(target_os = "linux") {
        &[
            HardwareDecoder {
                accelerator: "vaapi",
                pixel_format: "vaapi",
            },
            CUDA,
        ]
    } else if cfg!(target_os = "macos") {
        &[HardwareDecoder {
            accelerator: "videotoolbox",
            pixel_format: "videotoolbox_vld",
        }]
    } else {
        &[]
    }
}

impl HardwareDecoder {
    fn selected(self, diagnostics: &[u8]) -> bool {
        // Explicit requests can still fall back. Confirm the decoder's final format.
        let selection = " chosen by get_format().";
        String::from_utf8_lossy(diagnostics)
            .lines()
            .rev()
            .find_map(|line| {
                line.strip_prefix('[')?
                    .strip_suffix(selection)?
                    .rsplit_once("] Format ")
            })
            .is_some_and(|(_, format)| format == self.pixel_format)
    }
}

fn args_at(
    executable: &str,
    video: Option<&str>,
    seconds: &Value,
    filter: &str,
    filename: &str,
    hardware: Option<HardwareDecoder>,
) -> Vec<String> {
    let mut command: Vec<_> = [
        executable,
        "-hide_banner",
        "-loglevel",
        if hardware.is_some() { "debug" } else { "error" },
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
            [
                "-hwaccel",
                hardware.map_or("none", |decoder| decoder.accelerator),
                "-ss",
                &seconds,
                "-i",
                video,
            ]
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
    pub fn render(
        &self,
        required: &[Value],
        processing: ProcessingMode,
    ) -> Result<(Vec<Value>, Value), String> {
        let parallelism = thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let workers = parallelism.clamp(1, 4).min(required.len().max(1));
        let total_bytes = AtomicU64::new(0);
        let prefer_gpu = processing == ProcessingMode::Gpu && self.video.is_some();
        let mut frames = Vec::with_capacity(required.len());
        let backend = if prefer_gpu && let Some(first) = required.first() {
            let (frame, decoder) =
                self.frame(0, first.clone(), &total_bytes, hardware_decoders())?;
            frames.push(frame);
            decoder
        } else {
            None
        };
        let offset = frames.len();
        let gpu_frames = AtomicUsize::new(usize::from(backend.is_some()));
        frames.extend(parallel_frames(required.len() - offset, workers, |i| {
            let i = i + offset;
            let (frame, decoder) =
                self.frame(i, required[i].clone(), &total_bytes, backend.as_slice())?;
            if decoder.is_some() {
                gpu_frames.fetch_add(1, Ordering::Relaxed);
            }
            Ok(frame)
        })?);
        let gpu_frames = gpu_frames.into_inner();
        let cpu_frames = if self.video.is_some() {
            frames.len() - gpu_frames
        } else {
            0
        };
        let fallback = match (processing, self.video.is_some(), gpu_frames, cpu_frames) {
            (ProcessingMode::Gpu, false, _, _) => Some("No video input to decode"),
            (ProcessingMode::Gpu, true, 0, _) => {
                Some("No usable hardware video decoder was confirmed")
            }
            (ProcessingMode::Gpu, true, _, 1..) => Some("Some frames required software decoding"),
            _ => None,
        };
        Ok((
            frames,
            json!({
                "requested": if processing == ProcessingMode::Gpu { "gpu" } else { "cpu" },
                "hardware_backend": backend.map(|decoder| decoder.accelerator),
                "gpu_frames": gpu_frames,
                "cpu_frames": cpu_frames,
                "fallback": fallback,
            }),
        ))
    }

    fn decoded_frame(
        &self,
        sample: &Value,
        hardware: Option<HardwareDecoder>,
        run: impl FnOnce(&[String], Option<&Path>, Duration) -> Result<std::process::Output, RunError>,
    ) -> Result<Option<Vec<u8>>, String> {
        let Self {
            stage,
            executable,
            video,
            filter,
            deadline,
            ..
        } = *self;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(value_error(
                "Render exceeded its 900-second episode budget; existing evidence remains intact",
            ));
        }
        let path = tempfile::Builder::new()
            .prefix("attempt-")
            .suffix(".png")
            .tempfile_in(stage)
            .map_err(io_error)?
            .into_temp_path();
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| value_error("Frame scratch path has no UTF-8 filename"))?;
        let command = args_at(
            executable,
            video,
            &sample["time_seconds"],
            filter,
            filename,
            hardware,
        );
        let output = run(
            &command,
            Some(stage),
            remaining.min(Duration::from_secs(if hardware.is_some() {
                12
            } else {
                45
            })),
        );
        match (output, hardware) {
            (Ok(output), Some(decoder)) if !decoder.selected(&output.stderr) => return Ok(None),
            (Err(RunError::Exit(_) | RunError::Timeout { .. }), Some(_)) => return Ok(None),
            (Err(error), _) => return Err(format_run_error(error)),
            (Ok(_), _) => {}
        }
        if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() >= 100) {
            return Ok(None);
        }
        read_limited(&path, MAX_PNG_BYTES as u64).map(Some)
    }

    fn frame(
        &self,
        i: usize,
        mut sample: Value,
        total_bytes: &AtomicU64,
        decoders: &[HardwareDecoder],
    ) -> Result<(Value, Option<HardwareDecoder>), String> {
        let relative = self
            .staged_frames
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| value_error("Render directory has no filename"))?;
        let filename = format!("frame-{:04}.png", i + 1);
        let mut accelerated = None;
        for &decoder in decoders {
            if let Some(raw) = self.decoded_frame(&sample, Some(decoder), run_process)? {
                accelerated = Some((raw, decoder));
                break;
            }
        }
        let (raw, backend) = match accelerated {
            Some((raw, decoder)) => (raw, Some(decoder)),
            None => (
                self.decoded_frame(&sample, None, run_process)?
                    .ok_or_else(|| value_error("FFmpeg produced no image at the requested time"))?,
                None,
            ),
        };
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
        publish_bytes(&self.staged_frames.join(&filename), &raw).map_err(io_error)?;
        sample["file"] = json!(format!("renders/{relative}/{filename}"));
        sample["sha256"] = json!(digest(&raw));
        sample["width"] = json!(width);
        sample["height"] = json!(height);
        Ok((sample, backend))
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
    fn hardware_selection_requires_the_final_decoder_format() {
        let decoder = HardwareDecoder {
            accelerator: "d3d11va",
            pixel_format: "d3d11",
        };
        let cpu = b"[h264] Format yuv420p chosen by get_format().";
        let hardware = b"[h264] Format d3d11 chosen by get_format().";
        assert!(decoder.selected(&[cpu.as_slice(), hardware].join(&b'\n')));
        assert!(!decoder.selected(&[hardware.as_slice(), cpu].join(&b'\n')));
        assert!(!decoder.selected(b"Hardware acceleration methods: d3d11va"));
        assert!(!decoder.selected(b"[h264] Format d3d11 chosen by get_format(). (file name)"));
        let input = Some("movie.mp4");
        let args = |mode| {
            args_at(
                "ffmpeg",
                input,
                &json!(1.0),
                "ass=input.ass",
                "frame.png",
                mode,
            )
        };
        for (mode, expected) in [(None, "none"), (Some(decoder), "d3d11va")] {
            let command = args(mode);
            assert!(
                command
                    .windows(2)
                    .any(|pair| pair == ["-hwaccel", expected])
            );
        }
    }

    #[test]
    fn p094_bound_render_scratch() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(io_error)?;
        let staged_frames = root.path().join("accepted");
        fs::create_dir(&staged_frames).map_err(io_error)?;
        let marker = staged_frames.join("prior.png");
        fs::write(&marker, b"existing").map_err(io_error)?;
        let job = FrameJob {
            stage: root.path(),
            staged_frames: &staged_frames,
            executable: "ffmpeg",
            video: Some("movie.mp4"),
            filter: "ass=input.ass",
            deadline: Instant::now() + Duration::from_secs(30),
        };
        let bytes = vec![7; 200];
        let render = |fatal, args: &[String], cwd: Option<&Path>, _: Duration| {
            fs::write(cwd.unwrap().join(args.last().unwrap()), &bytes).map_err(RunError::Io)?;
            if fatal {
                return Err(RunError::Invalid("injected fatal decode"));
            }
            Ok(std::process::Output {
                status: std::process::ExitStatus::default(),
                stdout: vec![],
                stderr: b"[h264] Format yuv420p chosen by get_format().".to_vec(),
            })
        };
        let sample = json!({"time_seconds": 1.0});
        let gpu = HardwareDecoder {
            accelerator: "cuda",
            pixel_format: "cuda",
        };
        assert!(
            job.decoded_frame(&sample, Some(gpu), |a, c, d| render(false, a, c, d))?
                .is_none()
        );
        assert_eq!(fs::read_dir(root.path()).map_err(io_error)?.count(), 1);
        assert_eq!(
            job.decoded_frame(&sample, None, |a, c, d| render(false, a, c, d))?,
            Some(bytes.clone())
        );
        assert_eq!(fs::read_dir(root.path()).map_err(io_error)?.count(), 1);
        assert!(
            job.decoded_frame(&sample, None, |a, c, d| render(true, a, c, d))
                .is_err()
        );
        assert_eq!(fs::read_dir(root.path()).map_err(io_error)?.count(), 1);
        assert_eq!(fs::read(marker).map_err(io_error)?, b"existing");
        Ok(())
    }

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
