mod background;
mod config;
mod cover;
mod daemon;
mod install;
mod ipc;
mod monitor;
mod paths;
mod player;
mod power;
mod ui;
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
    /// Change a setting and apply it now (shows all settings without one)
    #[command(
        subcommand_value_name = "SETTING",
        subcommand_help_heading = "Settings"
    )]
    Set {
        #[command(subcommand)]
        setting: Option<Setting>,
    },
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
    /// List the monitors and their numbers, for `lumen set monitors`
    Monitors,
    /// Apply changes made to the settings file
    Reload,
    /// Print the settings file's path (creates it if missing)
    Config,
    /// Install Lumen for this user: the `lumen` command in ~/.local/bin, the
    /// helper extension, the app and desktop icons, and start at login
    Install,
    /// Remove what `install` added (keeps your settings)
    Uninstall,
    /// Open the Lumen window: choose a video and change the settings
    Ui,
    /// Run the wallpaper in the foreground (used internally by `start`)
    #[command(hide = true)]
    Daemon,
    /// Print what the Lumen window shows, as JSON (used by `ui`)
    #[command(hide = true)]
    UiState,
    /// Print the path of a small picture of a video (used by `ui`)
    #[command(hide = true)]
    Thumbnail { video: PathBuf },
}

#[derive(Subcommand)]
enum Setting {
    /// Play a video as the wallpaper (starts Lumen if needed)
    Video { path: PathBuf },
    /// Pause while the laptop runs on battery
    Battery { switch: Switch },
    /// Pause while a maximized or fullscreen window or the lock screen hides
    /// the wallpaper (needs the helper extension)
    Hidden { switch: Switch },
    /// Apps the video keeps playing behind, such as a transparent terminal
    /// (`lumen status` shows the names; give none to empty the list)
    PlayBehind { apps: Vec<String> },
    /// Play the video's sound (off skips the audio track, which saves CPU)
    Sound { switch: Switch },
    /// Volume from 0 to 100, used when sound is on
    Volume {
        #[arg(value_parser = clap::value_parser!(u8).range(0..=100))]
        level: u8,
    },
    /// On: crop the video to fill the screen. Off: show the whole video
    Fill { switch: Switch },
    /// The monitors that play the video, such as `1 2`, or `all`
    /// (`lumen monitors` shows the numbers; the others show a still frame)
    Monitors {
        #[arg(required = true, value_name = "NUMBERS|all")]
        which: Vec<String>,
    },
    /// Start Lumen when you log in
    Login { switch: Switch },
}

#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

impl Switch {
    fn on(self) -> bool {
        matches!(self, Switch::On)
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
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
        Cmd::Ui => ui::run(),
        Cmd::UiState => ui::print_state(),
        Cmd::Thumbnail { video } => ui::print_thumbnail(&video),
        Cmd::Set { setting: None } => {
            show_settings(&Config::load()?);
            Ok(())
        }
        Cmd::Set {
            setting: Some(setting),
        } => set(setting),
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
        Cmd::Monitors => list_monitors(),
        Cmd::Install => install::install(),
        Cmd::Uninstall => install::uninstall(),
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

/// Save one setting, then apply it if Lumen is running.
fn set(setting: Setting) -> Result<()> {
    // Start at login is a desktop file, not part of the settings file.
    if let Setting::Login { switch } = setting {
        install::set_login(switch.on())?;
        println!("login: {}", on_off(switch.on()));
        return Ok(());
    }
    let mut config = Config::load()?;
    let changed = match setting {
        Setting::Video { path } => {
            let video = path
                .canonicalize()
                .with_context(|| format!("cannot find {}", path.display()))?;
            if !video.is_file() {
                bail!("not a file: {}", video.display());
            }
            config.video = Some(video);
            config.save()?;
            // Setting a video also starts Lumen.
            return match ipc::request("reload")? {
                Some(reply) => print_reply(&reply),
                None => start(),
            };
        }
        Setting::Battery { switch } => {
            config.pause_on_battery = switch.on();
            format!("battery: {}", on_off(switch.on()))
        }
        Setting::Hidden { switch } => {
            config.pause_when_hidden = switch.on();
            format!("hidden: {}", on_off(switch.on()))
        }
        Setting::PlayBehind { apps } => {
            config.play_behind = apps;
            format!("play-behind: {}", app_list(&config.play_behind))
        }
        Setting::Sound { switch } => {
            config.sound = switch.on();
            format!("sound: {}", on_off(switch.on()))
        }
        Setting::Volume { level } => {
            config.volume = level;
            format!("volume: {level}")
        }
        Setting::Fill { switch } => {
            config.fill = switch.on();
            format!("fill: {}", on_off(switch.on()))
        }
        Setting::Monitors { which } => {
            config.monitors = parse_monitors(&which)?;
            format!("monitors: {}", monitor::list(&config.monitors))
        }
        Setting::Login { .. } => unreachable!("handled above"),
    };
    config.save()?;
    if let Some(reply) = ipc::request("reload")? {
        let (kind, msg) = reply.split_once(' ').unwrap_or((&reply, ""));
        if kind != "ok" {
            bail!("saved, but Lumen could not apply it: {msg}");
        }
    }
    println!("{changed}");
    Ok(())
}

fn show_settings(config: &Config) {
    let video = config
        .video
        .as_deref()
        .map_or("(none)".into(), |v| v.display().to_string());
    println!("video:       {video}");
    println!("battery:     {}", on_off(config.pause_on_battery));
    println!("hidden:      {}", on_off(config.pause_when_hidden));
    println!("play-behind: {}", app_list(&config.play_behind));
    println!("sound:       {}", on_off(config.sound));
    println!("volume:      {}", config.volume);
    println!("fill:        {}", on_off(config.fill));
    println!("monitors:    {}", monitor::list(&config.monitors));
    println!("login:       {}", on_off(install::login_enabled()));
}

/// `all`, or monitor numbers from 1. Empty means all.
fn parse_monitors(which: &[String]) -> Result<Vec<usize>> {
    if let [one] = which
        && one.eq_ignore_ascii_case("all")
    {
        return Ok(Vec::new());
    }
    let mut numbers = which
        .iter()
        .map(|w| match w.parse::<usize>() {
            Ok(n) if n > 0 => Ok(n),
            _ => bail!("not a monitor number: {w} (use 1, 2, ... or `all`)"),
        })
        .collect::<Result<Vec<_>>>()?;
    numbers.sort_unstable();
    numbers.dedup();
    Ok(numbers)
}

/// Print the monitors with their numbers, and which ones play the video.
fn list_monitors() -> Result<()> {
    let wanted = Config::load()?.monitors;
    let monitors = window::Display::connect()?.monitors()?;
    let chosen = monitor::choose(&monitors, &wanted);
    for m in &monitors {
        let shows = if chosen.contains(m) {
            "video"
        } else {
            "still frame"
        };
        println!(
            "{}  {:<10} {:>9} at {},{}  {shows}",
            m.number,
            m.name,
            format!("{}x{}", m.width, m.height),
            m.x,
            m.y
        );
    }
    Ok(())
}

fn app_list(apps: &[String]) -> String {
    if apps.is_empty() {
        "(none)".into()
    } else {
        apps.join(", ")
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
        .context("no video set; run `lumen set video <file>`")?;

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
