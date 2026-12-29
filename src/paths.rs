//! Where Lumen keeps its files (XDG base directories).

use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use anyhow::{Context, Result};

fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("HOME").context("HOME is not set")?,
    ))
}

fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    match std::env::var_os(var) {
        Some(dir) if !dir.is_empty() => Ok(PathBuf::from(dir)),
        _ => Ok(home()?.join(fallback)),
    }
}

/// `~/.config/lumen/config.toml`
pub fn config_file() -> Result<PathBuf> {
    Ok(xdg("XDG_CONFIG_HOME", ".config")?.join("lumen/config.toml"))
}

/// `~/.cache/lumen/` (still frames, log)
pub fn cache_dir() -> Result<PathBuf> {
    Ok(xdg("XDG_CACHE_HOME", ".cache")?.join("lumen"))
}

pub fn log_file() -> Result<PathBuf> {
    Ok(cache_dir()?.join("lumen.log"))
}

/// Control socket: `/run/user/<uid>/lumen.sock`.
pub fn socket() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("lumen.sock"),
        _ => {
            let uid = std::fs::metadata("/proc/self")
                .map(|m| m.uid())
                .unwrap_or(0);
            PathBuf::from(format!("/tmp/lumen-{uid}.sock"))
        }
    }
}

/// Expand a leading `~/` so hand-edited settings can use it.
pub fn expand_home(path: PathBuf) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => home().map(|h| h.join(rest)).unwrap_or(path),
        Err(_) => path,
    }
}

/// `~/.local/bin/`, where `lumen install` puts the binary.
pub fn bin_dir() -> Result<PathBuf> {
    Ok(home()?.join(".local/bin"))
}

/// `~/.local/lib/lumen/`, where `lumen install` puts the libraries that come
/// with a release download. The download's binary looks in `../lib/lumen`
/// from its own folder (see `scripts/package.sh`), so keep this beside
/// `bin_dir()`.
pub fn lib_dir() -> Result<PathBuf> {
    Ok(home()?.join(".local/lib/lumen"))
}

/// `~/.local/share/gnome-shell/extensions/<uuid>/`
pub fn extension_dir(uuid: &str) -> Result<PathBuf> {
    Ok(xdg("XDG_DATA_HOME", ".local/share")?
        .join("gnome-shell/extensions")
        .join(uuid))
}

/// `~/.local/share/applications/<app id>.desktop`: the Lumen window in the
/// app grid.
pub fn app_entry_file(app_id: &str) -> Result<PathBuf> {
    Ok(xdg("XDG_DATA_HOME", ".local/share")?
        .join("applications")
        .join(format!("{app_id}.desktop")))
}

/// `~/Desktop/<app id>.desktop`, or wherever the desktop folder is in the
/// user's language. `None` if there isn't one.
pub fn desktop_icon_file(app_id: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("xdg-user-dir")
        .arg("DESKTOP")
        .output()
        .ok()?;
    let dir = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim_end());
    // A desktop folder that is turned off is set to the home folder.
    (dir.is_dir() && dir != home().ok()?).then(|| dir.join(format!("{app_id}.desktop")))
}

/// `~/.local/share/icons/hicolor/scalable/apps/<app id>.svg`
pub fn app_icon_file(app_id: &str) -> Result<PathBuf> {
    Ok(xdg("XDG_DATA_HOME", ".local/share")?
        .join("icons/hicolor/scalable/apps")
        .join(format!("{app_id}.svg")))
}

/// `~/.config/autostart/lumen.desktop`: starts Lumen at login.
pub fn autostart_file() -> Result<PathBuf> {
    Ok(xdg("XDG_CONFIG_HOME", ".config")?.join("autostart/lumen.desktop"))
}
