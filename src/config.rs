//! The settings file, `~/.config/lumen/config.toml`.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::paths;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Video to play.
    pub video: Option<PathBuf>,
    /// Play the video's audio track.
    pub sound: bool,
    /// 0–100, used when `sound` is on.
    pub volume: u8,
    /// Crop to fill the screen (true) or show the whole video (false).
    pub fill: bool,
    /// Pause while the laptop runs on battery, resume when plugged in.
    pub pause_on_battery: bool,
    /// Pause while a maximized or fullscreen window or the lock screen hides
    /// the wallpaper. Needs the Lumen helper GNOME Shell extension.
    pub pause_when_hidden: bool,
    /// Apps that don't count as hiding the wallpaper, such as a transparent
    /// terminal: the video keeps playing behind them.
    pub play_behind: Vec<String>,
    /// The monitors that play the video, numbered from 1, left to right.
    /// Empty means all of them.
    pub monitors: Vec<usize>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            video: None,
            sound: false,
            volume: 50,
            fill: true,
            pause_on_battery: true,
            pause_when_hidden: true,
            play_behind: Vec::new(),
            monitors: Vec::new(),
        }
    }
}

impl Config {
    /// Read the settings file; a missing file means default settings.
    pub fn load() -> Result<Self> {
        let path = paths::config_file()?;
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        let mut config: Self = toml::from_str(&text)
            .with_context(|| format!("invalid settings in {}", path.display()))?;
        if config.volume > 100 {
            bail!(
                "invalid settings in {}: volume must be 0–100",
                path.display()
            );
        }
        if config.monitors.contains(&0) {
            bail!(
                "invalid settings in {}: monitors are numbered from 1",
                path.display()
            );
        }
        config.video = config.video.map(paths::expand_home);
        Ok(config)
    }

    /// Write the settings file, keeping the explanatory comments.
    pub fn save(&self) -> Result<()> {
        let path = paths::config_file()?;
        std::fs::create_dir_all(path.parent().context("bad config path")?)?;

        let video = match &self.video {
            Some(v) => format!(
                "video = {}",
                toml_string(v.to_str().context("video path is not valid UTF-8")?)
            ),
            None => "# video = \"/path/to/video.mp4\"".into(),
        };
        let play_behind = self
            .play_behind
            .iter()
            .map(|app| toml_string(app))
            .collect::<Vec<_>>()
            .join(", ");
        let monitors = self
            .monitors
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let text = format!(
            "# Lumen settings. After editing, run `lumen reload` to apply them.\n\
             \n\
             # Video to play. `lumen set video <file>` changes this for you.\n\
             {video}\n\
             \n\
             # Play the video's sound. Off by default: skipping audio saves CPU.\n\
             # `lumen set sound on` / `lumen set sound off`\n\
             sound = {}\n\
             \n\
             # Volume from 0 to 100, used when sound is on. `lumen set volume 70`\n\
             volume = {}\n\
             \n\
             # true: crop the video to fill the screen.\n\
             # false: show the whole video, with black bars if the shape doesn't match.\n\
             # `lumen set fill on` / `lumen set fill off`\n\
             fill = {}\n\
             \n\
             # The monitors that play the video, numbered left to right (`lumen monitors`\n\
             # lists them). The others show a still frame of it. [] means all monitors.\n\
             # `lumen set monitors 1 2` / `lumen set monitors all`\n\
             monitors = [{monitors}]\n\
             \n\
             # Pause while the laptop runs on battery and resume when it is plugged in.\n\
             # `lumen set battery on` / `lumen set battery off`\n\
             pause_on_battery = {}\n\
             \n\
             # Pause while a maximized or fullscreen window, or the lock screen, hides the\n\
             # wallpaper. Needs the Lumen helper GNOME Shell extension (see the README).\n\
             # `lumen set hidden on` / `lumen set hidden off`\n\
             pause_when_hidden = {}\n\
             \n\
             # Apps the video keeps playing behind, even maximized, such as a transparent\n\
             # terminal. Use the names `lumen status` shows, or their last part:\n\
             # \"terminal\" matches org.gnome.Terminal.\n\
             # `lumen set play-behind terminal code` (no names: empty the list)\n\
             play_behind = [{play_behind}]\n",
            self.sound, self.volume, self.fill, self.pause_on_battery, self.pause_when_hidden
        );

        // Write to a temp file and rename, so a crash never leaves half a file.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

/// A TOML basic string literal.
fn toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_parses_back() {
        let cfg = Config {
            video: Some(PathBuf::from("/home/me/My \"Videos\"/a\\b.mp4")),
            sound: true,
            volume: 70,
            fill: false,
            pause_on_battery: false,
            pause_when_hidden: false,
            play_behind: vec!["terminal".into(), "say \"hi\"".into()],
            monitors: vec![1, 3],
        };
        let video = toml_string(cfg.video.as_ref().unwrap().to_str().unwrap());
        let text = format!(
            "video = {video}\nsound = true\nvolume = 70\nfill = false\npause_on_battery = false\n\
             pause_when_hidden = false\nplay_behind = [\"terminal\", \"say \\\"hi\\\"\"]\n\
             monitors = [1, 3]\n"
        );
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), cfg);
    }

    #[test]
    fn missing_keys_use_defaults() {
        assert_eq!(toml::from_str::<Config>("").unwrap(), Config::default());
    }
}
