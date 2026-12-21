//! The long-running wallpaper process (`lumen daemon`).
//!
//! Main thread: waits on mpv events (startup report, still frame capture).
//! Socket thread: answers `lumen pause/resume/status/reload/stop`.

use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use libmpv2::Mpv;
use libmpv2::events::Event;

use crate::config::Config;
use crate::{background, ipc, player, window};

/// How long to play before grabbing the still frame (skips fade-in from black).
const FRAME_DELAY: Duration = Duration::from_secs(1);

struct Shared {
    mpv: Mpv,
    config: Mutex<Config>,
}

/// Still-frame capture for the file that is loaded.
enum Frame {
    Idle,
    WaitPlayback(PathBuf),
    Due(PathBuf, Instant),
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
    });
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || listen(listener, &shared));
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
                frame = match background::frame_path(Path::new(&path)) {
                    Ok(f) if f.is_file() => {
                        set_overview(&f, fill(&shared));
                        Frame::Idle
                    }
                    Ok(f) => Frame::WaitPlayback(f),
                    Err(e) => {
                        eprintln!("lumen: no still frame for {path}: {e:#}");
                        Frame::Idle
                    }
                };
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
            match background::capture(mpv, f) {
                Ok(()) => set_overview(f, fill(&shared)),
                Err(e) => eprintln!("lumen: could not capture still frame: {e:#}"),
            }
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
    let mpv = &shared.mpv;
    let set_pause = |paused: bool| {
        mpv.set_property("pause", paused)
            .map_err(|e| anyhow!("mpv: {e}"))
    };
    match request {
        "status" => status(mpv),
        "pause" => set_pause(true).map(|()| "paused".into()),
        "resume" => set_pause(false).map(|()| "playing".into()),
        "toggle" => {
            let paused: bool = mpv.get_property("pause").map_err(|e| anyhow!("mpv: {e}"))?;
            set_pause(!paused)?;
            Ok(if paused { "playing" } else { "paused" }.into())
        }
        "reload" => reload(shared),
        "stop" => Ok("stopped".into()),
        other => bail!("unknown request: {other}"),
    }
}

fn status(mpv: &Mpv) -> Result<String> {
    let paused: bool = mpv.get_property("pause").unwrap_or(false);
    let path: String = mpv
        .get_property("path")
        .unwrap_or_else(|_| "(loading)".into());
    Ok(format!(
        "{} {path}",
        if paused { "paused" } else { "playing" }
    ))
}

/// Re-read the settings file and apply what changed.
fn reload(shared: &Shared) -> Result<String> {
    let new = Config::load()?;
    let video = checked_video(&new)?;
    player::apply_config(&shared.mpv, &new)?;
    let old = std::mem::replace(&mut *shared.config.lock().unwrap(), new.clone());

    let current: String = shared.mpv.get_property("path").unwrap_or_default();
    if Path::new(&current) != video {
        load(&shared.mpv, &video)?;
        return Ok(format!("playing {}", video.display()));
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
        .context("no video set; run `lumen set <video>`")?;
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
