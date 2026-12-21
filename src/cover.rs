//! What covers the wallpaper, as the helper extension reports it.
//!
//! The extension sends one of:
//! - `covered <monitors> [<monitor>:<app>]...`: the maximized and fullscreen
//!   windows on the current workspace, for example `covered 1 0:google-chrome`
//! - `hidden`: something hides everything, such as the lock screen
//! - `shown`: nothing is known to cover the wallpaper (the extension stopped)
//!
//! Lumen decides from this whether the wallpaper is hidden, so the list of
//! apps to play behind (`play_behind`) lives in Lumen's settings.

use anyhow::{Context, Result, bail};

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Cover {
    #[default]
    Shown,
    Hidden,
    Windows {
        monitors: usize,
        /// (monitor index, app ID) of each maximized or fullscreen window.
        windows: Vec<(usize, String)>,
    },
}

impl Cover {
    /// Parse a request from the extension. `None` if it isn't one.
    pub fn parse(request: &str) -> Option<Result<Self>> {
        let mut words = request.split_whitespace();
        Some(match words.next()? {
            "shown" => Ok(Self::Shown),
            "hidden" => Ok(Self::Hidden),
            "covered" => parse_windows(words),
            _ => return None,
        })
    }

    /// Is the wallpaper hidden? Yes if every monitor has a window from an app
    /// that isn't in `play_behind`.
    pub fn hides(&self, play_behind: &[String]) -> bool {
        match self {
            Self::Shown => false,
            Self::Hidden => true,
            Self::Windows { monitors, windows } => {
                *monitors > 0
                    && (0..*monitors).all(|m| {
                        windows
                            .iter()
                            .any(|(wm, app)| *wm == m && !plays_behind(app, play_behind))
                    })
            }
        }
    }

    /// The apps of the reported windows, without repeats.
    pub fn apps(&self) -> Vec<&str> {
        let mut apps: Vec<&str> = match self {
            Self::Windows { windows, .. } => windows.iter().map(|(_, a)| a.as_str()).collect(),
            _ => Vec::new(),
        };
        apps.sort_unstable();
        apps.dedup();
        apps
    }
}

fn parse_windows<'a>(mut words: impl Iterator<Item = &'a str>) -> Result<Cover> {
    let monitors = words
        .next()
        .context("covered: missing monitor count")?
        .parse()
        .context("covered: bad monitor count")?;
    let windows = words
        .map(|w| {
            let (monitor, app) = w.split_once(':').context("covered: bad window")?;
            if app.is_empty() {
                bail!("covered: window without an app");
            }
            Ok((monitor.parse().context("covered: bad monitor")?, app.into()))
        })
        .collect::<Result<_>>()?;
    Ok(Cover::Windows { monitors, windows })
}

/// Does `app` match an entry of `play_behind`? Case doesn't matter, and an
/// entry may be the whole app ID (`org.gnome.Terminal`) or its last part
/// (`terminal`).
pub fn plays_behind(app: &str, play_behind: &[String]) -> bool {
    let last = app.rsplit('.').next().unwrap_or(app);
    play_behind
        .iter()
        .any(|p| p.eq_ignore_ascii_case(app) || p.eq_ignore_ascii_case(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(request: &str) -> Cover {
        Cover::parse(request).unwrap().unwrap()
    }

    fn list(apps: &[&str]) -> Vec<String> {
        apps.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn parses_requests() {
        assert_eq!(cover("shown"), Cover::Shown);
        assert_eq!(cover("hidden"), Cover::Hidden);
        assert_eq!(
            cover("covered 2 0:google-chrome 1:org.gnome.Terminal"),
            Cover::Windows {
                monitors: 2,
                windows: vec![
                    (0, "google-chrome".into()),
                    (1, "org.gnome.Terminal".into())
                ],
            }
        );
        assert!(Cover::parse("status").is_none());
        assert!(Cover::parse("covered").unwrap().is_err());
        assert!(Cover::parse("covered 1 chrome").unwrap().is_err());
    }

    #[test]
    fn play_behind_apps_dont_hide_the_wallpaper() {
        let terminal = list(&["terminal"]);
        assert!(cover("covered 1 0:google-chrome").hides(&terminal));
        assert!(!cover("covered 1 0:org.gnome.Terminal").hides(&terminal));
        assert!(cover("covered 1 0:org.gnome.Terminal").hides(&[]));
        // Chrome is behind the transparent terminal: still hidden.
        assert!(cover("covered 1 0:org.gnome.Terminal 0:google-chrome").hides(&terminal));
        assert!(!cover("covered 1").hides(&terminal));
        assert!(cover("hidden").hides(&terminal));
    }

    #[test]
    fn every_monitor_must_be_covered() {
        assert!(!cover("covered 2 0:code").hides(&[]));
        assert!(cover("covered 2 0:code 1:code").hides(&[]));
    }

    #[test]
    fn matches_whole_id_or_last_part() {
        let apps = list(&["org.gnome.Terminal", "CODE"]);
        assert!(plays_behind("org.gnome.Terminal", &apps));
        assert!(plays_behind("code", &apps));
        assert!(plays_behind("com.visualstudio.code", &apps));
        assert!(!plays_behind("google-chrome", &apps));
        assert!(!plays_behind("org.gnome.Nautilus", &apps));
    }
}
