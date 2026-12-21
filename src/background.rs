//! Keep GNOME's regular wallpaper in sync with the video.
//!
//! The Activities overview and workspace thumbnails don't show our window;
//! they draw GNOME's own background setting. So we save one frame of the video
//! and set it as that background, the same way Hidamari does.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use libmpv2::Mpv;

/// Where the still frame for `video` is (or will be) cached.
pub fn frame_path(video: &Path) -> Result<PathBuf> {
    let meta = std::fs::metadata(video)?;
    let mut h = DefaultHasher::new();
    video.canonicalize()?.hash(&mut h);
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    Ok(cache_dir()?.join(format!("frame-{:016x}.jpg", h.finish())))
}

/// Save the frame currently on screen to `frame`, removing older frames.
pub fn capture(mpv: &Mpv, frame: &Path) -> Result<()> {
    let dir = frame.parent().context("frame path has no parent")?;
    std::fs::create_dir_all(dir)?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("frame-") && name.ends_with(".jpg") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let path = frame.to_str().context("cache path is not valid UTF-8")?;
    mpv.command("screenshot-to-file", &[path, "video"])
        .map_err(|e| anyhow!("mpv screenshot failed: {e}"))
}

/// Point GNOME's wallpaper (light and dark) at `frame`.
pub fn apply(frame: &Path) -> Result<()> {
    let uri = format!("'file://{}'", uri_encode(frame.to_str().context("non UTF-8 path")?));
    for (key, value) in [
        ("picture-uri", uri.as_str()),
        ("picture-uri-dark", uri.as_str()),
        ("picture-options", "'zoom'"), // same crop as mpv's panscan=1.0
    ] {
        let status = Command::new("gsettings")
            .args(["set", "org.gnome.desktop.background", key, value])
            .status()
            .context("cannot run gsettings")?;
        if !status.success() {
            bail!("gsettings failed to set {key}");
        }
    }
    Ok(())
}

fn cache_dir() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join(".cache"),
    };
    Ok(base.join("lumen"))
}

/// Percent-encode a path for a file:// URI (also makes it safe inside '…').
fn uri_encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
