//! CLI entry points for Revayat Subtitle.

pub mod cli;
pub mod commands;
pub mod install;
mod sync_batch;
pub mod sync_bridge;

use clap::{CommandFactory, FromArgMatches};
use revayat_core::runtime::{LogLevel, OperationalLog, diagnostic::redact};
use std::{
    ffi::OsString,
    io::{self, Write},
};

/// Run the command using the process's argument list.
pub fn run() -> i32 {
    run_from(std::env::args_os())
}

/// Run a command from argv, including its executable name, and return its exit code.
pub fn run_from(args: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> i32 {
    let args = match cli::Cli::command()
        .try_get_matches_from(args)
        .and_then(|mut matches| {
            cli::validate_install_path(&matches)?;
            cli::Cli::from_arg_matches_mut(&mut matches)
        }) {
        Ok(args) => args,
        Err(error) if !error.use_stderr() => {
            return match error.print() {
                Ok(()) => 0,
                Err(error) => print_error(&error.to_string()),
            };
        }
        Err(error) => {
            let message = error.to_string();
            let message = message.strip_prefix("error: ").unwrap_or(&message);
            let mut lines = message.lines();
            let status = print_error(lines.next().unwrap_or("Invalid arguments"));
            for line in lines {
                let _ = writeln!(io::stderr().lock(), "{}", redact(line));
            }
            return status;
        }
    };
    let mut log = match OperationalLog::start("revayat-subtitle", args.log_level) {
        Ok(log) => log,
        Err(error) => return print_error(&error),
    };
    log.record(LogLevel::Info, &format!("Command={}", args.command.name()));
    let started = std::time::Instant::now();
    let processing = if args.processing == "gpu" {
        revayat_core::render::ProcessingMode::Gpu
    } else {
        revayat_core::render::ProcessingMode::Cpu
    };
    let installation = matches!(&args.command, cli::Command::Install(options)
        if !options.dry_run && options.recover.is_none());
    let mut status = match commands::execute_with_processing(args.command, processing) {
        Ok(status) => status,
        Err(error) => {
            let message = bounded_error(&error.to_string());
            if log.path().is_some() {
                log.record_file_only(LogLevel::Error, &format!("Command failed: {message}"));
            }
            print_error(&message)
        }
    };
    if revayat_core::process_control::cancel_requested() && !(installation && status == 0) {
        status = 130;
    }
    if status <= 1 {
        log.finish(status);
    } else if log.path().is_some() {
        let elapsed = started.elapsed().as_secs_f64();
        log.record_file_only(
            LogLevel::Error,
            &format!("Finished exit_code={status} elapsed_seconds={elapsed:.3}"),
        );
    }
    status
}

fn print_error(error: &str) -> i32 {
    let _ = writeln!(io::stderr().lock(), "ERROR: {}", bounded_error(error));
    2
}

fn bounded_error(error: &str) -> String {
    // Redact before truncating so a cut credential cannot escape its matched value.
    let redacted = redact(error);
    let mut chars = redacted
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch });
    let mut message: String = chars.by_ref().take(2048).collect();
    if chars.next().is_some() {
        message.push_str(" [truncated]");
    }
    message
}
