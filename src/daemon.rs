//! The long-running wallpaper process (`lumen daemon`).
//!
//! Main thread: waits on mpv events (startup report, still frame capture).
//! Socket thread: answers `lumen pause/resume/status/reload/stop`.
//! Power thread: pauses on battery and resumes on mains, if that is turned on.

use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use libmpv2::Mpv;
use libmpv2::events::Event;

use crate::config::Config;
use crate::{background, ipc, player, power, window};

/// How long to play before grabbing the still frame (skips fade-in from black).
const FRAME_DELAY: Duration = Duration::from_secs(1);

/// How often to check whether the charger was plugged in or out.
const POWER_POLL: Duration = Duration::from_secs(3);

struct Shared {
    mpv: Mpv,
    config: Mutex<Config>,
    state: Mutex<PlayState>,
}

/// Why the video is paused. The user's pause and the battery pause are kept
/// apart, so plugging the charger in never resumes a video the user paused.
#[derive(Default)]
struct PlayState {
    /// `lumen pause`.
    user_paused: bool,
    /// Paused because the laptop went on battery. `lumen resume` clears it
    /// until the next time the charger is unplugged.
    battery_paused: bool,
    /// Last known power source.
    on_battery: bool,
    /// `pause_on_battery` is on and we are on battery. Battery pauses start
    /// when this turns true and end when it turns false.
    battery_rule: bool,
    /// The loaded video has played for a moment. Until then a battery pause
    /// waits, so the wallpaper never freezes on a fade-in from black.
    settled: bool,
}

impl PlayState {
    fn paused(&self) -> bool {
        self.user_paused || (self.battery_paused && self.settled)
    }

    fn describe(&self) -> &'static str {
        match (self.paused(), self.user_paused) {
            (false, _) => "playing",
            (true, true) => "paused",
            (true, false) => "paused (on battery)",
        }
    }
}

/// Settling and still-frame capture for the file that is loaded.
/// The frame path is `None` when the frame is cached already (or can't be).
enum Frame {
    Idle,
    WaitPlayback(Option<PathBuf>),
    Due(Option<PathBuf>, Instant),
}

pub fn run() -> Result<()> {
    let start = Instant::now();
    let listener = ipc::bind()?;
    let result = serve(listener, start);
    let _ = std::fs::remove_file(crate::paths::socket());
    result
}

fn serve(listener: UnixListener, start: Instant) -> Result<()> {
    let config = Config::load()?;
    let video = checked_video(&config)?;

    let win = window::DesktopWindow::create()?;
    let mpv = player::create(win.id)?;
    player::apply_config(&mpv, &config)?;
    load(&mpv, &video)?;

    let shared = Arc::new(Shared {
        mpv,
        config: Mutex::new(config),
        state: Mutex::new(PlayState::default()),
    });
    set_power(&shared, power::on_battery());
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || listen(listener, &shared));
    }
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || watch_power(&shared));
    }

    let mpv = &shared.mpv;
    let mut reported = false;
    let mut frame = Frame::Idle;
    loop {
        let timeout = match &frame {
            Frame::Due(_, due) => due.saturating_duration_since(Instant::now()).as_secs_f64(),
            _ => -1.0, // nothing scheduled: sleep until mpv has an event
        };
        match mpv.wait_event(timeout) {
            Some(Ok(Event::Shutdown)) => break,
            Some(Ok(Event::FileLoaded)) => {
                let path: String = mpv.get_property("path").unwrap_or_default();
                frame = Frame::WaitPlayback(match background::frame_path(Path::new(&path)) {
                    Ok(f) if f.is_file() => {
                        set_overview(&f, fill(&shared));
                        None
                    }
                    Ok(f) => Some(f),
                    Err(e) => {
                        eprintln!("lumen: no still frame for {path}: {e:#}");
                        None
                    }
                });
            }
            Some(Ok(Event::PlaybackRestart)) => {
                if !reported {
                    reported = true;
                    let hwdec: String = mpv
                        .get_property("hwdec-current")
                        .unwrap_or_else(|_| "unknown".into());
                    eprintln!(
                        "lumen: playing after {} ms (hwdec: {hwdec})",
                        start.elapsed().as_millis()
                    );
                }
                if let Frame::WaitPlayback(f) = frame {
                    frame = Frame::Due(f, Instant::now() + FRAME_DELAY);
                }
            }
            Some(Err(e)) => eprintln!("lumen: mpv error: {e}"),
            _ => {}
        }

        if let Frame::Due(f, due) = &frame
            && Instant::now() >= *due
        {
            if let Some(f) = f {
                match background::capture(mpv, f) {
                    Ok(()) => set_overview(f, fill(&shared)),
                    Err(e) => eprintln!("lumen: could not capture still frame: {e:#}"),
                }
            }
            let mut state = shared.state.lock().unwrap();
            state.settled = true;
            if let Err(e) = apply(&shared, &state) {
                eprintln!("lumen: {e:#}");
            }
            drop(state);
            frame = Frame::Idle;
        }
    }
    // Exit without tearing anything down: if our window's X connection closes
    // before libmpv shuts down its video output, Xlib aborts the process. The
    // OS and X server clean up both at once instead.
    let _ = std::fs::remove_file(crate::paths::socket());
    std::process::exit(0);
}

fn listen(listener: UnixListener, shared: &Shared) {
    for stream in listener.incoming().flatten() {
        let request = match ipc::read_request(&stream) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let result = handle(&request, shared);
        ipc::reply(&stream, &result);
        if request == "stop" && result.is_ok() {
            let _ = shared.mpv.command("quit", &[]);
            return;
        }
    }
}

fn handle(request: &str, shared: &Shared) -> Result<String> {
    let set_pause = |paused: bool| {
        let mut state = shared.state.lock().unwrap();
        state.user_paused = paused;
        if !paused {
            // An explicit resume plays on battery too, until the next unplug.
            state.battery_paused = false;
        }
        apply(shared, &state)?;
        Ok(state.describe().into())
    };
    match request {
        "status" => Ok(status(shared)),
        "pause" => set_pause(true),
        "resume" => set_pause(false),
        "toggle" => {
            let paused = shared.state.lock().unwrap().paused();
            set_pause(!paused)
        }
        "reload" => reload(shared),
        "stop" => Ok("stopped".into()),
        other => bail!("unknown request: {other}"),
    }
}

fn status(shared: &Shared) -> String {
    let path: String = shared
        .mpv
        .get_property("path")
        .unwrap_or_else(|_| "(loading)".into());
    format!("{} {path}", shared.state.lock().unwrap().describe())
}

/// Make mpv match `state`.
fn apply(shared: &Shared, state: &PlayState) -> Result<()> {
    shared
        .mpv
        .set_property("pause", state.paused())
        .map_err(|e| anyhow!("mpv: {e}"))
}

fn watch_power(shared: &Shared) {
    loop {
        std::thread::sleep(POWER_POLL);
        set_power(shared, power::on_battery());
    }
}

/// Record the power source and start or end a battery pause if the rule
/// (`pause_on_battery` and on battery) changed.
fn set_power(shared: &Shared, on_battery: bool) {
    let enabled = shared.config.lock().unwrap().pause_on_battery;
    let mut state = shared.state.lock().unwrap();
    if state.on_battery != on_battery {
        eprintln!(
            "lumen: {}",
            if on_battery {
                "on battery"
            } else {
                "plugged in"
            }
        );
    }
    state.on_battery = on_battery;
    let rule = enabled && on_battery;
    if rule == state.battery_rule {
        return;
    }
    state.battery_rule = rule;
    state.battery_paused = rule;
    if let Err(e) = apply(shared, &state) {
        eprintln!("lumen: {e:#}");
    }
}

/// Re-read the settings file and apply what changed.
fn reload(shared: &Shared) -> Result<String> {
    let new = Config::load()?;
    let video = checked_video(&new)?;
    player::apply_config(&shared.mpv, &new)?;
    let old = std::mem::replace(&mut *shared.config.lock().unwrap(), new.clone());
    let on_battery = shared.state.lock().unwrap().on_battery;
    set_power(shared, on_battery);

    let current: String = shared.mpv.get_property("path").unwrap_or_default();
    if Path::new(&current) != video {
        let mut state = shared.state.lock().unwrap();
        state.user_paused = false;
        state.settled = false;
        load(&shared.mpv, &video)?;
        return Ok(format!("{} {}", state.describe(), video.display()));
    }
    if old.fill != new.fill {
        let frame = background::frame_path(&video)?;
        if frame.is_file() {
            background::apply(&frame, new.fill)?;
        }
    }
    Ok("settings applied".into())
}

fn load(mpv: &Mpv, video: &Path) -> Result<()> {
    let path = video.to_str().context("video path is not valid UTF-8")?;
    mpv.command("loadfile", &[path])
        .map_err(|e| anyhow!("cannot load {path}: {e}"))?;
    mpv.set_property("pause", false)
        .map_err(|e| anyhow!("mpv: {e}"))
}

fn checked_video(config: &Config) -> Result<PathBuf> {
    let video = config
        .video
        .clone()
        .context("no video set; run `lumen set video <file>`")?;
    if !video.is_file() {
        bail!("video not found: {}", video.display());
    }
    Ok(video)
}

fn fill(shared: &Shared) -> bool {
    shared.config.lock().unwrap().fill
}

fn set_overview(frame: &Path, fill: bool) {
    match background::apply(frame, fill) {
        Ok(()) => eprintln!("lumen: overview wallpaper set to {}", frame.display()),
        Err(e) => eprintln!("lumen: could not set overview wallpaper: {e:#}"),
    }
}
