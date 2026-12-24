//! The Lumen window (`lumen ui`): pick a video and change the settings.
//!
//! The window is a GTK 4 app with its own look, written in GJS, which comes
//! with GNOME, so the wallpaper itself stays free of GTK. Its script is built
//! into the binary, like the helper extension. It decides nothing by itself:
//! it reads `lumen ui-state` and runs `lumen` commands, so every rule stays in
//! Rust. It makes its video thumbnails with `lumen thumbnail`.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use libmpv2::Mpv;
use libmpv2::events::Event;

use crate::config::Config;
use crate::monitor::{self, Monitor};
use crate::{background, install, ipc, paths, window};

/// The app ID. The window's desktop file is named after it, so GNOME shows
/// the right name and icon for the window.
pub const APP_ID: &str = "io.github.codingWizard_muzammil.Lumen";

/// The window's script, run with `gjs -m`.
const SCRIPT: &str = include_str!("../ui/lumen-ui.js");

/// Thumbnails are this size, cropped to fill it.
const THUMB_SIZE: &str = "480:270";

/// Give up on a thumbnail after this long.
const THUMB_TIMEOUT: Duration = Duration::from_secs(15);

/// `lumen ui`: replace this process with the window.
pub fn run() -> Result<()> {
    let script = paths::cache_dir()?.join("ui.js");
    if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
        std::fs::create_dir_all(paths::cache_dir()?)?;
        let tmp = script.with_extension("js.tmp");
        std::fs::write(&tmp, SCRIPT).with_context(|| format!("cannot write {}", tmp.display()))?;
        std::fs::rename(&tmp, &script)?;
    }
    let err = Command::new("gjs")
        .arg("-m")
        .arg(&script)
        .env("LUMEN_BIN", std::env::current_exe()?)
        .exec();
    if err.kind() == std::io::ErrorKind::NotFound {
        bail!("the Lumen window needs GJS, which comes with GNOME (sudo apt install gjs)");
    }
    Err(err).context("cannot run gjs")
}

/// `lumen ui-state`: everything the window shows, as one line of JSON.
pub fn print_state() -> Result<()> {
    let (config, error) = match Config::load() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(format!("{e:#}"))),
    };
    let reply = ipc::request("status")?;
    let status = reply.as_deref().map(parse_status).unwrap_or_default();
    // No X connection (or no RandR) just means no monitor list.
    let monitors = window::Display::connect()
        .and_then(|d| d.monitors())
        .unwrap_or_default();
    let frame = config
        .video
        .as_deref()
        .and_then(|v| background::frame_path(v).ok())
        .filter(|f| f.is_file());
    let state = State {
        running: reply.is_some(),
        status,
        config: &config,
        error,
        frame,
        monitors,
        login: install::login_enabled(),
        config_file: paths::config_file()?,
        log_file: paths::log_file()?,
    };
    println!("{}", state.to_json());
    Ok(())
}

/// `lumen thumbnail <video>`: print the path of a small picture of the video,
/// making it first if it isn't cached.
pub fn print_thumbnail(video: &Path) -> Result<()> {
    let video = video
        .canonicalize()
        .with_context(|| format!("cannot find {}", video.display()))?;
    let thumb = thumbnail_path(&video)?;
    if !thumb.is_file() {
        make_thumbnail(&video, &thumb)?;
    }
    println!("{}", thumb.display());
    Ok(())
}

/// `~/.cache/lumen/thumbnails/<hash>.jpg`. The hash changes with the file.
fn thumbnail_path(video: &Path) -> Result<PathBuf> {
    let meta = std::fs::metadata(video)?;
    let mut h = DefaultHasher::new();
    video.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    Ok(paths::cache_dir()?
        .join("thumbnails")
        .join(format!("{:016x}.jpg", h.finish())))
}

/// Save one frame from 10% into the video with mpv's image output. That needs
/// no window and no GPU.
fn make_thumbnail(video: &Path, thumb: &Path) -> Result<()> {
    let dir = thumb.parent().context("thumbnail path has no parent")?;
    // mpv names its output itself, so give it a folder of its own.
    let out = dir.join(format!("tmp-{}", std::process::id()));
    std::fs::create_dir_all(&out).with_context(|| format!("cannot create {}", out.display()))?;
    let result = render_frame(video, &out).and_then(|()| {
        let frame = std::fs::read_dir(&out)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "jpg"))
            .with_context(|| format!("cannot read a frame of {}", video.display()))?;
        std::fs::rename(frame, thumb)?;
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&out);
    result
}

fn render_frame(video: &Path, out: &Path) -> Result<()> {
    let video = video.to_str().context("video path is not valid UTF-8")?;
    let out = out.to_str().context("cache path is not valid UTF-8")?;
    let mpv = Mpv::with_initializer(|init| {
        init.set_option("vo", "image")?;
        init.set_option("vo-image-format", "jpg")?;
        init.set_option("vo-image-jpeg-quality", 85i64)?;
        init.set_option("vo-image-outdir", out)?;
        init.set_option("frames", 1i64)?;
        init.set_option("start", "10%")?;
        init.set_option("aid", "no")?;
        init.set_option("sid", "no")?;
        init.set_option("hwdec", "no")?;
        let crop = format!(
            "lavfi=[scale={THUMB_SIZE}:force_original_aspect_ratio=increase,crop={THUMB_SIZE}]"
        );
        init.set_option("vf", crop.as_str())?;
        Ok(())
    })
    .map_err(|e| anyhow!("failed to start mpv: {e}"))?;
    mpv.command("loadfile", &[video])
        .map_err(|e| anyhow!("cannot load {video}: {e}"))?;
    let deadline = Instant::now() + THUMB_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            bail!("timed out reading {video}");
        }
        match mpv.wait_event(left.as_secs_f64()) {
            Some(Ok(Event::EndFile(_))) => return Ok(()),
            Some(Err(_)) => bail!("cannot read {video} as a video"),
            _ => {}
        }
    }
}

/// What the running wallpaper says it does.
#[derive(Debug, Default, PartialEq)]
struct Status {
    /// "playing", "paused (on battery)", ...
    summary: String,
    /// What each monitor shows, by number (only with more than one monitor).
    shows: HashMap<usize, String>,
    /// The apps maximized right now, as `lumen status` lists them.
    maximized: String,
}

/// Read the daemon's `status` reply:
///
/// ```text
/// ok playing /home/me/rain.mp4
/// monitor 1 (eDP-1): playing
/// maximized: org.gnome.Terminal (plays behind)
/// ```
fn parse_status(reply: &str) -> Status {
    let mut lines = reply.lines();
    let first = lines.next().unwrap_or_default();
    let first = first.strip_prefix("ok ").unwrap_or(first);
    // The video's path follows the summary. It is absolute, or "(loading)".
    let summary = [" /", " (loading)"]
        .iter()
        .find_map(|sep| first.find(sep))
        .map_or(first, |i| &first[..i]);
    let mut status = Status {
        summary: summary.to_owned(),
        ..Status::default()
    };
    for line in lines {
        if let Some(apps) = line.strip_prefix("maximized: ") {
            status.maximized = apps.to_owned();
        } else if let Some(rest) = line.strip_prefix("monitor ")
            && let Some((number, rest)) = rest.split_once(' ')
            && let Ok(number) = number.parse()
            && let Some((_, shows)) = rest.split_once("): ")
        {
            status.shows.insert(number, shows.to_owned());
        }
    }
    status
}

struct State<'a> {
    running: bool,
    status: Status,
    config: &'a Config,
    error: Option<String>,
    frame: Option<PathBuf>,
    monitors: Vec<Monitor>,
    login: bool,
    config_file: PathBuf,
    log_file: PathBuf,
}

impl State<'_> {
    fn to_json(&self) -> String {
        let c = self.config;
        let chosen = monitor::choose(&self.monitors, &c.monitors);
        let monitors: Vec<String> = self
            .monitors
            .iter()
            .map(|m| {
                let plays = chosen.contains(m);
                // What the monitor shows right now; empty when not running.
                let shows = match (self.running, plays) {
                    (false, _) => "",
                    (true, false) => "still frame",
                    (true, true) => self
                        .status
                        .shows
                        .get(&m.number)
                        .map_or(self.status.summary.as_str(), String::as_str),
                };
                format!(
                    "{{\"number\":{},\"name\":{},\"width\":{},\"height\":{},\"plays\":{plays},\"shows\":{}}}",
                    m.number,
                    json_str(&m.name),
                    m.width,
                    m.height,
                    json_str(shows)
                )
            })
            .collect();
        let play_behind: Vec<String> = c.play_behind.iter().map(|a| json_str(a)).collect();
        let fields = [
            ("version", json_str(env!("CARGO_PKG_VERSION"))),
            ("running", self.running.to_string()),
            ("summary", json_str(&self.status.summary)),
            ("maximized", json_str(&self.status.maximized)),
            ("error", json_opt(self.error.as_deref())),
            ("video", json_path(c.video.as_deref())),
            ("frame", json_path(self.frame.as_deref())),
            ("sound", c.sound.to_string()),
            ("volume", c.volume.to_string()),
            ("fill", c.fill.to_string()),
            ("pause_on_battery", c.pause_on_battery.to_string()),
            ("pause_when_hidden", c.pause_when_hidden.to_string()),
            ("play_behind", format!("[{}]", play_behind.join(","))),
            ("monitors", format!("[{}]", monitors.join(","))),
            ("login", self.login.to_string()),
            ("config_file", json_path(Some(&self.config_file))),
            ("log_file", json_path(Some(&self.log_file))),
        ];
        let fields: Vec<String> = fields
            .iter()
            .map(|(k, v)| format!("{}:{v}", json_str(k)))
            .collect();
        format!("{{{}}}", fields.join(","))
    }
}

/// A JSON string literal.
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_opt(s: Option<&str>) -> String {
    s.map_or("null".into(), json_str)
}

fn json_path(p: Option<&Path>) -> String {
    json_opt(p.map(|p| p.to_string_lossy()).as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_json_strings() {
        assert_eq!(json_str("a \"b\" \\c\n\t"), r#""a \"b\" \\c\n\u0009""#);
        assert_eq!(json_opt(None), "null");
    }

    #[test]
    fn parses_one_monitor_status() {
        let s = parse_status("ok paused (on battery) /home/me/My Videos/rain.mp4");
        assert_eq!(s.summary, "paused (on battery)");
        assert!(s.shows.is_empty());
        assert_eq!(parse_status("ok playing (loading)").summary, "playing");
    }

    #[test]
    fn parses_monitors_and_maximized_apps() {
        let s = parse_status(
            "ok playing on monitor 2 /v.mp4\n\
             monitor 1 (eDP-1): paused (wallpaper hidden)\n\
             monitor 2 (HDMI-1): playing\n\
             monitor 3 (DP-2): still frame\n\
             maximized: org.gnome.Terminal (plays behind), firefox",
        );
        assert_eq!(s.summary, "playing on monitor 2");
        assert_eq!(s.shows[&1], "paused (wallpaper hidden)");
        assert_eq!(s.shows[&2], "playing");
        assert_eq!(s.shows[&3], "still frame");
        assert_eq!(s.maximized, "org.gnome.Terminal (plays behind), firefox");
    }
}
