//! Install Lumen for the current user, so it runs without the source folder:
//! the binary in `~/.local/bin`, the helper extension (built into the binary),
//! the Lumen window in the app grid and on the desktop, and start at login.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::{ipc, paths, ui};

const EXTENSION_UUID: &str = "lumen@lumen-wallpaper";

/// The helper extension's files, built into the binary.
const EXTENSION_FILES: [(&str, &str); 2] = [
    (
        "extension.js",
        include_str!("../extension/lumen@lumen-wallpaper/extension.js"),
    ),
    (
        "metadata.json",
        include_str!("../extension/lumen@lumen-wallpaper/metadata.json"),
    ),
];

/// The app grid icon, built into the binary.
const ICON: &str = include_str!("../ui/lumen.svg");

/// `lumen install`
pub fn install() -> Result<()> {
    let first_time = !installed_binary()?.exists();
    // The libraries first, so the new binary finds them once it is in place.
    match install_libs()? {
        Libs::Installed(dir) => println!("installed its libraries in {}", dir.display()),
        Libs::Removed(dir) => println!(
            "removed {} (this build uses the system's libmpv)",
            dir.display()
        ),
        Libs::Unchanged => {}
    }
    let (bin, bin_changed) = install_binary()?;
    if bin_changed {
        println!("installed {}", bin.display());
    } else {
        println!("{} is up to date", bin.display());
    }
    if !on_path(bin.parent().unwrap_or(&bin)) {
        println!(
            "  {} is not on your PATH yet. Log out and back in, or add it to PATH.",
            bin.parent().unwrap_or(&bin).display()
        );
    }

    if write_extension()? {
        println!("installed the helper extension (log out and back in to load it)");
    } else {
        println!("the helper extension is up to date");
    }
    if let Err(e) = set_extension_enabled(true) {
        println!("  could not turn the extension on ({e:#}); run:");
        println!("  gnome-extensions enable {EXTENSION_UUID}");
    }
    if user_extensions_disabled() {
        println!("  GNOME has all user extensions turned off, so the extension won't run.");
        println!("  Turn them on with the Extensions app, or run:");
        println!("  gsettings set org.gnome.shell disable-user-extensions false");
    }

    if write_app_entry(&bin)? {
        println!("added Lumen to your apps (it opens the Lumen window)");
    }

    // The first time only, so an update doesn't bring back a deleted icon.
    if first_time {
        match add_desktop_icon() {
            Ok(true) => println!("added a Lumen icon to your desktop"),
            Ok(false) => {}
            Err(e) => println!("  could not add a desktop icon ({e:#})"),
        }
    }

    // Turn start at login on the first time only, so an update keeps `off`.
    if first_time {
        set_login(true)?;
    } else if login_enabled() {
        set_login(true)?; // points it at the installed binary
    }
    println!(
        "start at login: {} (change it with `lumen set login on|off`)",
        if login_enabled() { "on" } else { "off" }
    );

    if bin_changed && ipc::request("status")?.is_some() {
        println!("Lumen is running the old version; restart it with `lumen stop && lumen start`");
    }
    Ok(())
}

/// `lumen uninstall`. Keeps the settings and the cache.
pub fn uninstall() -> Result<()> {
    if ipc::request("stop")?.is_some() {
        println!("stopped Lumen");
    }
    if login_enabled() {
        set_login(false)?;
        println!("start at login: off");
    }

    let ext = paths::extension_dir(EXTENSION_UUID)?;
    if let Err(e) = set_extension_enabled(false) {
        println!("could not turn the extension off ({e:#})");
    }
    if ext.exists() {
        fs::remove_dir_all(&ext).with_context(|| format!("cannot remove {}", ext.display()))?;
        println!("removed the helper extension");
    }

    let entry = paths::app_entry_file(ui::APP_ID)?;
    if entry.exists() {
        fs::remove_file(&entry).with_context(|| format!("cannot remove {}", entry.display()))?;
        println!("removed Lumen from your apps");
    }
    let _ = fs::remove_file(paths::app_icon_file(ui::APP_ID)?);
    if let Some(icon) = paths::desktop_icon_file(ui::APP_ID)
        && icon.exists()
    {
        fs::remove_file(&icon).with_context(|| format!("cannot remove {}", icon.display()))?;
        println!("removed the desktop icon");
    }

    let bin = installed_binary()?;
    if bin.exists() {
        fs::remove_file(&bin).with_context(|| format!("cannot remove {}", bin.display()))?;
        println!("removed {}", bin.display());
    }
    let libs = paths::lib_dir()?;
    if libs.exists() {
        fs::remove_dir_all(&libs).with_context(|| format!("cannot remove {}", libs.display()))?;
        println!("removed {}", libs.display());
    }
    println!(
        "kept your settings in {}",
        paths::config_file()?
            .parent()
            .unwrap_or(Path::new(""))
            .display()
    );
    Ok(())
}

/// Whether Lumen starts at login.
pub fn login_enabled() -> bool {
    paths::autostart_file().is_ok_and(|p| p.exists())
}

/// Start Lumen at login, or don't. This is a desktop file in
/// `~/.config/autostart`, so GNOME's own startup app settings see it too.
pub fn set_login(on: bool) -> Result<()> {
    let path = paths::autostart_file()?;
    if !on {
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("cannot remove {}", path.display()));
            }
            _ => return Ok(()),
        }
    }
    // Prefer the installed binary, so a build folder can move or go away.
    let installed = installed_binary()?;
    let exe = if installed.exists() {
        installed
    } else {
        std::env::current_exe()?
    };
    let text = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Lumen\n\
         Comment=Live video wallpaper\n\
         Exec={} start\n\
         NoDisplay=true\n\
         X-GNOME-Autostart-enabled=true\n",
        exec_arg(&exe)
    );
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))
}

fn installed_binary() -> Result<PathBuf> {
    Ok(paths::bin_dir()?.join("lumen"))
}

/// Copy this binary to `~/.local/bin/lumen`. Says whether anything changed.
fn install_binary() -> Result<(PathBuf, bool)> {
    let src = std::env::current_exe().context("cannot find this program's file")?;
    let dst = installed_binary()?;
    if fs::canonicalize(&src).ok() == fs::canonicalize(&dst).ok() && dst.exists() {
        return Ok((dst, false));
    }
    let new = fs::read(&src).with_context(|| format!("cannot read {}", src.display()))?;
    if fs::read(&dst).is_ok_and(|old| old == new) {
        return Ok((dst, false));
    }
    if let Some(dir) = dst.parent() {
        fs::create_dir_all(dir)?;
    }
    // Write beside it and rename: the old binary may be running.
    let tmp = dst.with_extension("new");
    fs::write(&tmp, &new).with_context(|| format!("cannot write {}", tmp.display()))?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    fs::rename(&tmp, &dst)?;
    Ok((dst, true))
}

enum Libs {
    Installed(PathBuf),
    Removed(PathBuf),
    Unchanged,
}

/// A release download keeps libmpv and the libraries it needs in `lib/`
/// beside the binary (see `scripts/package.sh`). Copy them to
/// `~/.local/lib/lumen`, where the installed binary looks for them. A build
/// from source uses the system's libmpv, so it removes any copied before.
fn install_libs() -> Result<Libs> {
    let exe = std::env::current_exe().context("cannot find this program's file")?;
    let src = exe.parent().unwrap_or(Path::new("/")).join("lib");
    let dst = paths::lib_dir()?;
    if !src.is_dir() {
        // Running the installed binary keeps the libraries it uses.
        let installed = fs::canonicalize(installed_binary()?).ok();
        if fs::canonicalize(&exe).ok() == installed || !dst.exists() {
            return Ok(Libs::Unchanged);
        }
        fs::remove_dir_all(&dst).with_context(|| format!("cannot remove {}", dst.display()))?;
        return Ok(Libs::Removed(dst));
    }
    if same_files(&src, &dst) {
        return Ok(Libs::Unchanged);
    }
    // Copy beside it and swap: a running Lumen keeps the old files it loaded.
    let tmp = dst.with_extension("new");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).with_context(|| format!("cannot create {}", tmp.display()))?;
    for entry in fs::read_dir(&src)? {
        let path = entry?.path();
        if let Some(name) = path.file_name() {
            fs::copy(&path, tmp.join(name))
                .with_context(|| format!("cannot copy {}", path.display()))?;
        }
    }
    if dst.exists() {
        fs::remove_dir_all(&dst).with_context(|| format!("cannot remove {}", dst.display()))?;
    }
    fs::rename(&tmp, &dst)?;
    Ok(Libs::Installed(dst))
}

/// Whether two folders hold the same files with the same contents.
fn same_files(a: &Path, b: &Path) -> bool {
    let list = |dir: &Path| -> Option<Vec<PathBuf>> {
        let mut names: Vec<PathBuf> = fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| PathBuf::from(e.file_name())))
            .collect();
        names.sort();
        Some(names)
    };
    match (list(a), list(b)) {
        (Some(x), Some(y)) if x == y => x
            .iter()
            .all(|name| fs::read(a.join(name)).ok() == fs::read(b.join(name)).ok()),
        _ => false,
    }
}

/// Write the helper extension's files. Says whether anything changed.
fn write_extension() -> Result<bool> {
    let dir = paths::extension_dir(EXTENSION_UUID)?;
    let mut changed = false;
    for (name, text) in EXTENSION_FILES {
        changed |= write_if_changed(&dir.join(name), text)?;
    }
    Ok(changed)
}

/// Put the Lumen window in the app grid: a desktop file named after the app
/// ID, which runs `lumen ui`, and its icon. Says whether anything changed.
fn write_app_entry(bin: &Path) -> Result<bool> {
    let entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Lumen\n\
         GenericName=Video Wallpaper\n\
         Comment=Choose your live video wallpaper and change its settings\n\
         Exec={} ui\n\
         Icon={}\n\
         Terminal=false\n\
         Categories=GTK;GNOME;Settings;DesktopSettings;\n\
         Keywords=wallpaper;background;video;live;animated;\n\
         StartupNotify=true\n",
        exec_arg(bin),
        ui::APP_ID
    );
    let icon = write_if_changed(&paths::app_icon_file(ui::APP_ID)?, ICON)?;
    let entry = write_if_changed(&paths::app_entry_file(ui::APP_ID)?, &entry)?;
    Ok(icon || entry)
}

/// Copy the app grid's desktop file to the desktop, allowed to launch. Says
/// whether there is a desktop folder to put it in.
fn add_desktop_icon() -> Result<bool> {
    let Some(icon) = paths::desktop_icon_file(ui::APP_ID) else {
        return Ok(false);
    };
    fs::copy(paths::app_entry_file(ui::APP_ID)?, &icon)
        .with_context(|| format!("cannot write {}", icon.display()))?;
    // What "Allow Launching" does. The mode goes last: that change makes the
    // desktop read the file again.
    let trusted = Command::new("gio")
        .arg("set")
        .arg(&icon)
        .args(["metadata::trusted", "true"])
        .status()
        .is_ok_and(|s| s.success());
    fs::set_permissions(&icon, fs::Permissions::from_mode(0o755))?;
    if !trusted {
        println!("  right-click the desktop icon and choose Allow Launching to use it");
    }
    Ok(true)
}

/// Write `text` to `path`, creating its folder, unless it is there already.
/// Says whether it wrote anything.
fn write_if_changed(path: &Path, text: &str) -> Result<bool> {
    if fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(true)
}

/// Add the extension to GNOME's enabled list, or take it out. Unlike
/// `gnome-extensions enable`, this works before GNOME Shell has loaded it.
fn set_extension_enabled(on: bool) -> Result<()> {
    edit_list("enabled-extensions", |list| {
        list.retain(|u| u != EXTENSION_UUID);
        if on {
            list.push(EXTENSION_UUID.into());
        }
    })?;
    if on {
        edit_list("disabled-extensions", |list| {
            list.retain(|u| u != EXTENSION_UUID)
        })?;
    }
    Ok(())
}

/// Whether GNOME's switch that turns off every user extension is on.
fn user_extensions_disabled() -> bool {
    Command::new("gsettings")
        .args(["get", "org.gnome.shell", "disable-user-extensions"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "true")
}

/// Change one of `org.gnome.shell`'s string lists, if the change does anything.
fn edit_list(key: &str, change: impl FnOnce(&mut Vec<String>)) -> Result<()> {
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.shell", key])
        .output()
        .context("cannot run gsettings")?;
    if !out.status.success() {
        bail!("gsettings cannot read {key}");
    }
    let old = parse_strv(&String::from_utf8_lossy(&out.stdout));
    let mut new = old.clone();
    change(&mut new);
    if new == old {
        return Ok(());
    }
    let status = Command::new("gsettings")
        .args(["set", "org.gnome.shell", key, &format_strv(&new)])
        .status()
        .context("cannot run gsettings")?;
    if !status.success() {
        bail!("gsettings cannot change {key}");
    }
    Ok(())
}

/// Parse a GVariant string list as gsettings prints it: `['a', 'b']` or `@as []`.
fn parse_strv(text: &str) -> Vec<String> {
    let text = text.trim();
    let text = text.strip_prefix("@as").unwrap_or(text).trim();
    let inner = text
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .unwrap_or("");
    inner
        .split(',')
        .map(|item| item.trim().trim_matches(['\'', '"']))
        .filter(|item| !item.is_empty())
        .map(String::from)
        .collect()
}

fn format_strv(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    format!("[{}]", quoted.join(", "))
}

/// A path as one quoted argument of a desktop file's `Exec` line.
fn exec_arg(path: &Path) -> String {
    let mut arg = String::from("\"");
    for c in path.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                arg.push('\\');
                arg.push(c);
            }
            '%' => arg.push_str("%%"),
            c => arg.push(c),
        }
    }
    arg.push('"');
    // The desktop file format escapes backslashes once more.
    arg.replace('\\', "\\\\")
}

fn on_path(dir: &Path) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gsettings_lists() {
        assert_eq!(parse_strv("@as []\n"), Vec::<String>::new());
        assert_eq!(parse_strv("[]"), Vec::<String>::new());
        assert_eq!(
            parse_strv("['ding@rastersoft.com', 'lumen@lumen-wallpaper']\n"),
            ["ding@rastersoft.com", "lumen@lumen-wallpaper"]
        );
    }

    #[test]
    fn formats_gsettings_lists() {
        let list = vec!["a@b".to_string(), "c@d".to_string()];
        assert_eq!(format_strv(&list), "['a@b', 'c@d']");
        assert_eq!(parse_strv(&format_strv(&list)), list);
        assert_eq!(format_strv(&[]), "[]");
    }

    #[test]
    fn quotes_exec_paths() {
        assert_eq!(
            exec_arg(Path::new("/home/me/.local/bin/lumen")),
            "\"/home/me/.local/bin/lumen\""
        );
        assert_eq!(exec_arg(Path::new("/a b/100%")), "\"/a b/100%%\"");
        assert_eq!(exec_arg(Path::new("/a$b")), "\"/a\\\\$b\"");
    }
}
