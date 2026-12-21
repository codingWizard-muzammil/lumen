mod background;
mod config;
mod daemon;
mod ipc;
mod paths;
mod player;
mod power;
mod window;

use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};

use config::Config;

/// Lightweight live video wallpaper for GNOME.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Play a video as the wallpaper (starts Lumen if needed) and remember it
    Set { video: PathBuf },
    /// Start Lumen with the saved video
    Start,
    /// Stop Lumen
    Stop,
    /// Pause the video
    Pause,
    /// Resume the video
    Resume,
    /// Pause if playing, resume if paused
    Toggle,
    /// Show whether Lumen is running and what it plays
    Status,
    /// Apply changes made to the settings file
    Reload,
    /// Turn pausing on battery on or off (shows the setting without an argument)
    Battery { setting: Option<Switch> },
    /// Print the settings file's path (creates it if missing)
    Config,
    /// Run the wallpaper in the foreground (used internally by `start`)
    #[command(hide = true)]
    Daemon,
}

#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lumen: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Daemon => daemon::run(),
        Cmd::Set { video } => {
            let video = video
                .canonicalize()
                .with_context(|| format!("cannot find {}", video.display()))?;
            if !video.is_file() {
                bail!("not a file: {}", video.display());
            }
            let mut config = Config::load()?;
            config.video = Some(video);
            config.save()?;
            match ipc::request("reload")? {
                Some(reply) => print_reply(&reply),
                None => start(),
            }
        }
        Cmd::Start => match ipc::request("status")? {
            Some(_) => {
                println!("Lumen is already running");
                Ok(())
            }
            None => start(),
        },
        Cmd::Stop => send("stop"),
        Cmd::Pause => send("pause"),
        Cmd::Resume => send("resume"),
        Cmd::Toggle => send("toggle"),
        Cmd::Reload => send("reload"),
        Cmd::Status => match ipc::request("status")? {
            Some(reply) => print_reply(&reply),
            None => {
                println!("not running");
                Ok(())
            }
        },
        Cmd::Battery { setting } => {
            let mut config = Config::load()?;
            if let Some(setting) = setting {
                config.pause_on_battery = matches!(setting, Switch::On);
                config.save()?;
                // Apply it now if Lumen is running; otherwise it applies at start.
                if let Some(reply) = ipc::request("reload")? {
                    let (kind, msg) = reply.split_once(' ').unwrap_or((&reply, ""));
                    if kind != "ok" {
                        bail!("saved, but Lumen could not apply it: {msg}");
                    }
                }
            }
            let state = if config.pause_on_battery { "on" } else { "off" };
            println!("pause on battery: {state}");
            Ok(())
        }
        Cmd::Config => {
            let path = paths::config_file()?;
            if !path.exists() {
                Config::default().save()?;
            }
            println!("{}", path.display());
            Ok(())
        }
    }
}

fn send(request: &str) -> Result<()> {
    match ipc::request(request)? {
        Some(reply) => print_reply(&reply),
        None => bail!("Lumen is not running (start it with `lumen start`)"),
    }
}

fn print_reply(reply: &str) -> Result<()> {
    let (kind, msg) = reply.split_once(' ').unwrap_or((reply, ""));
    match kind {
        "ok" => {
            if !msg.is_empty() {
                println!("{msg}");
            }
            Ok(())
        }
        _ => bail!("{msg}"),
    }
}

/// Launch `lumen daemon` in the background and wait until it answers.
fn start() -> Result<()> {
    Config::load()?
        .video
        .context("no video set; run `lumen set <video>`")?;

    let log_path = paths::log_file()?;
    std::fs::create_dir_all(paths::cache_dir()?)?;
    let log =
        File::create(&log_path).with_context(|| format!("cannot create {}", log_path.display()))?;

    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("daemon")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // New session: closing the terminal must not take the wallpaper down.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("cannot start the Lumen daemon")?;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if child.try_wait()?.is_some() {
            let log = std::fs::read_to_string(&log_path).unwrap_or_default();
            bail!("Lumen failed to start:\n{}", log.trim_end());
        }
        if let Some(reply) = ipc::request("status")? {
            let (_, msg) = reply.split_once(' ').unwrap_or((&reply, ""));
            println!("started: {msg}");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    bail!("Lumen did not respond; see {}", log_path.display())
}
