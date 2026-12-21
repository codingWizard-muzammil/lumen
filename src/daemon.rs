//! The long-running wallpaper process (`lumen daemon`).
//!
//! Each monitor that plays the video has a `Player`: its own desktop window
//! and mpv (see `monitors` in the settings).
//!
//! Main thread: watches for monitors being plugged in, removed or moved.
//! Player threads, one per monitor: wait on that mpv's events (startup report,
//! still frame capture, settling).
//! Socket thread: answers `lumen pause/resume/status/reload/stop`.
//! Power thread: pauses on battery and resumes on mains, if that is turned on.
//! The Lumen helper extension reports over the socket which maximized or
//! fullscreen windows cover each monitor, and when the screen locks
//! (see `cover.rs`).

use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use libmpv2::Mpv;
use libmpv2::events::Event;

use crate::config::Config;
use crate::cover::{self, Cover};
use crate::monitor::{self, Monitor};
use crate::player::{self, Player};
use crate::window::Display;
use crate::{background, ipc, power};

/// How long to play before grabbing the still frame (skips fade-in from black).
const FRAME_DELAY: Duration = Duration::from_secs(1);

/// How often to check whether the charger was plugged in or out.
const POWER_POLL: Duration = Duration::from_secs(3);

struct Shared {
    display: Arc<Display>,
    config: Mutex<Config>,
    state: Mutex<PlayState>,
    /// The still frame set as GNOME's wallpaper. Also held while capturing
    /// one, so only one player captures it.
    overview: Mutex<Option<PathBuf>>,
}

/// Why the video is paused. The user's pause and the automatic pauses are
/// kept apart, so plugging the charger in never resumes a video the user paused.
#[derive(Default)]
struct PlayState {
    /// `lumen pause`.
    user_paused: bool,
    /// Rule: `pause_on_battery` is on and we are on battery.
    battery: AutoPause,
    /// Last known power source.
    on_battery: bool,
    /// What the helper extension last said covers the wallpaper.
    cover: Cover,
    /// All monitors, numbered left to right, playing or not.
    monitors: Vec<Monitor>,
    /// The monitors that play the video, in order.
    screens: Vec<Screen>,
}

/// A monitor that plays the video.
struct Screen {
    player: Arc<Player>,
    monitor: Monitor,
    pause: ScreenPause,
}

/// The pause state that belongs to one monitor.
#[derive(Default)]
struct ScreenPause {
    /// Rule: `pause_when_hidden` is on and this monitor's wallpaper is hidden.
    hidden: AutoPause,
    /// `cover` hides this monitor's wallpaper, apart from apps in `play_behind`.
    wallpaper_hidden: bool,
    /// The loaded video has played for a moment. Until then an automatic
    /// pause waits, so the wallpaper never freezes on a fade-in from black.
    settled: bool,
}

/// A pause that follows a rule, such as "on battery and the setting is on".
/// It starts when the rule turns true and ends when it turns false.
/// `lumen resume` ends it early, until the rule next turns true.
#[derive(Default)]
struct AutoPause {
    rule: bool,
    paused: bool,
}

impl AutoPause {
    /// Start or end the pause if the rule changed. Returns whether it did.
    fn set_rule(&mut self, rule: bool) -> bool {
        if rule == self.rule {
            return false;
        }
        self.rule = rule;
        self.paused = rule;
        true
    }
}

impl PlayState {
    fn paused(&self, screen: &ScreenPause) -> bool {
        self.user_paused || ((self.battery.paused || screen.hidden.paused) && screen.settled)
    }

    fn describe(&self, screen: &ScreenPause) -> &'static str {
        if !self.paused(screen) {
            "playing"
        } else if self.user_paused {
            "paused"
        } else if self.battery.paused {
            "paused (on battery)"
        } else {
            "paused (wallpaper hidden)"
        }
    }

    /// One line for all monitors: "playing" if they all play, or the
    /// monitors that play if only some of them do.
    fn summary(&self) -> String {
        let Some(first) = self.screens.first() else {
            return "no monitor to play on".into();
        };
        let first = self.describe(&first.pause);
        if self
            .screens
            .iter()
            .all(|s| self.describe(&s.pause) == first)
        {
            return first.into();
        }
        let playing: Vec<usize> = self
            .screens
            .iter()
            .filter(|s| !self.paused(&s.pause))
            .map(|s| s.monitor.number)
            .collect();
        let s = if playing.len() == 1 { "" } else { "s" };
        format!("playing on monitor{s} {}", monitor::list(&playing))
    }

    fn all_paused(&self) -> bool {
        self.screens.iter().all(|s| self.paused(&s.pause))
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
    let listener = ipc::bind()?;
    let result = serve(listener);
    let _ = std::fs::remove_file(crate::paths::socket());
    result
}

fn serve(listener: UnixListener) -> Result<()> {
    let config = Config::load()?;
    checked_video(&config)?;
    let display = Arc::new(Display::connect()?);

    let shared = Arc::new(Shared {
        display: Arc::clone(&display),
        config: Mutex::new(config),
        state: Mutex::new(PlayState::default()),
        overview: Mutex::new(None),
    });
    update_screens(&shared)?;
    set_power(&shared, power::on_battery());
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || listen(listener, &shared));
    }
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || watch_power(&shared));
    }

    display.watch_monitors()?;
    loop {
        display.wait_for_monitor_change()?;
        if let Err(e) = update_screens(&shared) {
            eprintln!("lumen: {e:#}");
        }
    }
}

/// Start, move or stop players so that each chosen monitor has one.
/// Called at startup, when the monitors change, and on `reload`.
fn update_screens(shared: &Arc<Shared>) -> Result<()> {
    let config = shared.config.lock().unwrap().clone();
    let video = checked_video(&config)?;
    let monitors = shared.display.monitors()?;
    let chosen = monitor::choose(&monitors, &config.monitors);

    let mut state = shared.state.lock().unwrap();
    state.monitors = monitors;
    // Stop the monitors that no longer play. Each player closes its window
    // once its thread sees mpv quit.
    state.screens.retain(|s| {
        let keep = chosen.iter().any(|m| m.name == s.monitor.name);
        if !keep {
            eprintln!("lumen: stopped on {}", s.monitor.name);
            let _ = s.player.mpv().command("quit", &[]);
        }
        keep
    });
    for m in chosen {
        if let Some(screen) = state.screens.iter_mut().find(|s| s.monitor.name == m.name) {
            if !screen.monitor.same_place(&m) {
                screen.player.place(&m)?;
            }
            screen.monitor = m;
            continue;
        }
        let player = Arc::new(Player::new(Arc::clone(&shared.display), &m)?);
        load(player.mpv(), &video)?;
        eprintln!(
            "lumen: playing on monitor {} ({}, {}x{})",
            m.number, m.name, m.width, m.height
        );
        {
            let shared = Arc::clone(shared);
            let player = Arc::clone(&player);
            std::thread::spawn(move || run_player(&shared, &player));
        }
        state.screens.push(Screen {
            player,
            monitor: m,
            pause: ScreenPause::default(),
        });
    }
    state.screens.sort_by_key(|s| s.monitor.number);
    for (i, s) in state.screens.iter().enumerate() {
        // Only the first monitor plays the sound.
        player::apply_config(s.player.mpv(), &config, i == 0)?;
    }
    apply(&state)?;
    drop(state);
    // The monitors may have new numbers: check again what covers each one.
    set_cover(shared, None);
    Ok(())
}

/// The event loop of one monitor's mpv. Ends when that mpv quits.
fn run_player(shared: &Shared, player: &Arc<Player>) {
    let created = Instant::now();
    let mpv = player.mpv();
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
                        shared.show_frame(&f, None);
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
                        "lumen: {} playing after {} ms (hwdec: {hwdec})",
                        shared.monitor_name(player),
                        created.elapsed().as_millis()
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
                shared.show_frame(f, Some(mpv));
            }
            let mut state = shared.state.lock().unwrap();
            if let Some(screen) = state
                .screens
                .iter_mut()
                .find(|s| Arc::ptr_eq(&s.player, player))
            {
                screen.pause.settled = true;
            }
            if let Err(e) = apply(&state) {
                eprintln!("lumen: {e:#}");
            }
            drop(state);
            frame = Frame::Idle;
        }
    }
}

impl Shared {
    /// Set `frame` as GNOME's wallpaper, unless it is already. With `mpv`,
    /// first save the frame on screen to `frame`, unless another monitor did.
    fn show_frame(&self, frame: &Path, mpv: Option<&Mpv>) {
        let fill = self.config.lock().unwrap().fill;
        let mut current = self.overview.lock().unwrap();
        if let Some(mpv) = mpv
            && !frame.is_file()
            && let Err(e) = background::capture(mpv, frame)
        {
            eprintln!("lumen: could not capture still frame: {e:#}");
            return;
        }
        if current.as_deref() == Some(frame) {
            return;
        }
        match background::apply(frame, fill) {
            Ok(()) => {
                eprintln!("lumen: overview wallpaper set to {}", frame.display());
                *current = Some(frame.to_owned());
            }
            Err(e) => eprintln!("lumen: could not set overview wallpaper: {e:#}"),
        }
    }

    /// "monitor 1 (eDP-1)", for the log.
    fn monitor_name(&self, player: &Arc<Player>) -> String {
        let state = self.state.lock().unwrap();
        match state
            .screens
            .iter()
            .find(|s| Arc::ptr_eq(&s.player, player))
        {
            Some(s) => format!("monitor {} ({})", s.monitor.number, s.monitor.name),
            None => "a stopped monitor".into(),
        }
    }
}

fn listen(listener: UnixListener, shared: &Arc<Shared>) {
    for stream in listener.incoming().flatten() {
        let request = match ipc::read_request(&stream) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let result = handle(&request, shared);
        ipc::reply(&stream, &result);
        if request == "stop" {
            // Exit without tearing anything down: if a window's X connection
            // closes before libmpv shuts down its video output, Xlib aborts
            // the process. The OS and X server clean up both at once instead.
            let _ = std::fs::remove_file(crate::paths::socket());
            std::process::exit(0);
        }
    }
}

fn handle(request: &str, shared: &Arc<Shared>) -> Result<String> {
    let set_pause = |paused: bool| {
        let mut state = shared.state.lock().unwrap();
        state.user_paused = paused;
        if !paused {
            // An explicit resume plays on battery or behind windows too, until
            // the next unplug or the next time the wallpaper gets hidden.
            state.battery.paused = false;
            for s in &mut state.screens {
                s.pause.hidden.paused = false;
            }
        }
        apply(&state)?;
        Ok(state.summary())
    };
    match request {
        "status" => Ok(status(shared)),
        "pause" => set_pause(true),
        "resume" => set_pause(false),
        "toggle" => {
            let paused = shared.state.lock().unwrap().all_paused();
            set_pause(!paused)
        }
        "reload" => reload(shared),
        "stop" => Ok("stopped".into()),
        other => match Cover::parse(other) {
            // From the helper extension.
            Some(cover) => {
                set_cover(shared, Some(cover?));
                Ok(shared.state.lock().unwrap().summary())
            }
            None => bail!("unknown request: {other}"),
        },
    }
}

fn status(shared: &Shared) -> String {
    let play_behind = shared.config.lock().unwrap().play_behind.clone();
    let state = shared.state.lock().unwrap();
    let path: String = state
        .screens
        .first()
        .and_then(|s| s.player.mpv().get_property("path").ok())
        .unwrap_or_else(|| "(loading)".into());
    let mut status = format!("{} {path}", state.summary());
    // With more than one monitor, say what each one shows.
    if state.monitors.len() > 1 {
        for m in &state.monitors {
            let shows = match state.screens.iter().find(|s| s.monitor.name == m.name) {
                Some(s) => state.describe(&s.pause),
                None => "still frame",
            };
            status += &format!("\nmonitor {} ({}): {shows}", m.number, m.name);
        }
    }
    // Show the app names, so the user knows what to put in `play_behind`.
    let apps: Vec<String> = state
        .cover
        .apps()
        .into_iter()
        .map(|app| match cover::plays_behind(app, &play_behind) {
            true => format!("{app} (plays behind)"),
            false => app.to_owned(),
        })
        .collect();
    if !apps.is_empty() {
        status += &format!("\nmaximized: {}", apps.join(", "));
    }
    status
}

/// Make every monitor's mpv match `state`.
fn apply(state: &PlayState) -> Result<()> {
    for s in &state.screens {
        s.player
            .mpv()
            .set_property("pause", state.paused(&s.pause))
            .map_err(|e| anyhow!("mpv: {e}"))?;
    }
    Ok(())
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
    if state.battery.set_rule(enabled && on_battery)
        && let Err(e) = apply(&state)
    {
        eprintln!("lumen: {e:#}");
    }
}

/// Record what covers the wallpaper (`None`: keep the last report), and start
/// or end each monitor's hidden pause if its rule (`pause_when_hidden` and
/// hidden by an app not in `play_behind`) changed.
fn set_cover(shared: &Shared, cover: Option<Cover>) {
    let (enabled, play_behind) = {
        let config = shared.config.lock().unwrap();
        (config.pause_when_hidden, config.play_behind.clone())
    };
    let mut state = shared.state.lock().unwrap();
    if let Some(cover) = cover {
        state.cover = cover;
    }
    let PlayState { cover, screens, .. } = &mut *state;
    let mut changed = false;
    for s in screens.iter_mut() {
        let hidden = cover.hides(s.monitor.number - 1, &play_behind);
        if s.pause.wallpaper_hidden != hidden {
            eprintln!(
                "lumen: wallpaper {} on monitor {}",
                if hidden { "hidden" } else { "shown" },
                s.monitor.number
            );
        }
        s.pause.wallpaper_hidden = hidden;
        changed |= s.pause.hidden.set_rule(enabled && hidden);
    }
    if changed && let Err(e) = apply(&state) {
        eprintln!("lumen: {e:#}");
    }
}

/// Re-read the settings file and apply what changed.
fn reload(shared: &Arc<Shared>) -> Result<String> {
    let new = Config::load()?;
    let video = checked_video(&new)?;
    let old = std::mem::replace(&mut *shared.config.lock().unwrap(), new.clone());

    let mut video_changed = false;
    {
        let mut state = shared.state.lock().unwrap();
        let current: Option<String> = state
            .screens
            .first()
            .and_then(|s| s.player.mpv().get_property("path").ok());
        if current.as_deref().map(Path::new) != Some(video.as_path()) {
            video_changed = true;
            state.user_paused = false;
            for s in &mut state.screens {
                s.pause.settled = false;
                load(s.player.mpv(), &video)?;
            }
        }
    }
    // Applies the other settings too, and starts the new video on monitors
    // that just got chosen.
    update_screens(shared)?;
    let on_battery = shared.state.lock().unwrap().on_battery;
    set_power(shared, on_battery);

    if video_changed {
        let state = shared.state.lock().unwrap();
        return Ok(format!("{} {}", state.summary(), video.display()));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn settled() -> ScreenPause {
        ScreenPause {
            settled: true,
            ..Default::default()
        }
    }

    #[test]
    fn hidden_pause_follows_the_rule() {
        let state = PlayState::default();
        let mut screen = settled();
        assert!(screen.hidden.set_rule(true));
        assert!(state.paused(&screen));
        assert_eq!(state.describe(&screen), "paused (wallpaper hidden)");
        assert!(!screen.hidden.set_rule(true)); // no change, no new pause
        assert!(screen.hidden.set_rule(false));
        assert!(!state.paused(&screen));
    }

    #[test]
    fn resume_lasts_until_the_rule_turns_true_again() {
        let state = PlayState::default();
        let mut screen = settled();
        screen.hidden.set_rule(true);
        screen.hidden.paused = false; // `lumen resume`
        assert!(!screen.hidden.set_rule(true));
        assert!(!state.paused(&screen));
        screen.hidden.set_rule(false);
        screen.hidden.set_rule(true);
        assert!(state.paused(&screen));
    }

    #[test]
    fn automatic_pauses_wait_until_settled() {
        let mut state = PlayState::default();
        let mut screen = ScreenPause::default();
        screen.hidden.set_rule(true);
        state.battery.set_rule(true);
        assert!(!state.paused(&screen));
        state.user_paused = true;
        assert!(state.paused(&screen)); // the user's pause never waits
    }

    #[test]
    fn showing_the_wallpaper_keeps_the_user_pause() {
        let state = PlayState {
            user_paused: true,
            ..Default::default()
        };
        let mut screen = settled();
        screen.hidden.set_rule(true);
        screen.hidden.set_rule(false);
        assert_eq!(state.describe(&screen), "paused");
    }

    #[test]
    fn monitors_pause_on_their_own() {
        let mut state = PlayState::default();
        let mut covered = settled();
        let uncovered = settled();
        covered.hidden.set_rule(true);
        assert!(state.paused(&covered));
        assert!(!state.paused(&uncovered));
        state.battery.set_rule(true); // the battery pauses every monitor
        assert!(state.paused(&uncovered));
    }
}
