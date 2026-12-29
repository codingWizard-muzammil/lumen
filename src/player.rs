//! Video playback through libmpv, drawn straight into our X11 windows.

use std::mem::ManuallyDrop;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use libmpv2::Mpv;

use crate::config::Config;
use crate::monitor::Monitor;
use crate::window::Display;

/// One monitor's video: an mpv that draws into its own desktop window.
pub struct Player {
    mpv: ManuallyDrop<Mpv>,
    window: u32,
    display: Arc<Display>,
}

impl Player {
    pub fn new(display: Arc<Display>, monitor: &Monitor) -> Result<Self> {
        let window = display.create_window(monitor)?;
        match create(window) {
            Ok(mpv) => Ok(Self {
                mpv: ManuallyDrop::new(mpv),
                window,
                display,
            }),
            Err(e) => {
                display.destroy_window(window);
                Err(e)
            }
        }
    }

    pub fn mpv(&self) -> &Mpv {
        &self.mpv
    }

    /// Move the window to `monitor`, which moved or changed size.
    pub fn place(&self, monitor: &Monitor) -> Result<()> {
        self.display.place(self.window, monitor)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // mpv must let go of the window before it is destroyed. Destroying it
        // first makes mpv's video output fail.
        // SAFETY: `self.mpv` is not used again.
        unsafe { ManuallyDrop::drop(&mut self.mpv) };
        self.display.destroy_window(self.window);
    }
}

fn create(wid: u32) -> Result<Mpv> {
    Mpv::with_initializer(|init| {
        // Draw into our desktop window (via XWayland, so force the X11 backend).
        init.set_option("wid", wid as i64)?;
        init.set_option("vo", "gpu")?;
        init.set_option("profile", "fast")?; // cheap scaling/dithering: ~6% -> ~4% CPU
        init.set_option("gpu-context", "x11egl")?;

        // Decode on the GPU (VA-API on Intel), fall back to CPU if that fails.
        init.set_option("hwdec", "auto-safe")?;

        // Wallpaper behaviour: loop forever.
        init.set_option("loop-file", "inf")?;

        // No UI, no input handling, never hide the desktop cursor. libmpv has
        // `osc` off already, and the release's libmpv has no such option.
        init.set_option("osd-level", "0")?;
        init.set_option("input-default-bindings", "no")?;
        init.set_option("input-vo-keyboard", "no")?;
        init.set_option("input-cursor", "no")?;
        init.set_option("cursor-autohide", "no")?;

        // Keep memory low: local files need only a small read-ahead buffer.
        init.set_option("cache", "no")?;
        init.set_option("demuxer-max-bytes", "8MiB")?;
        init.set_option("demuxer-max-back-bytes", "0")?;
        Ok(())
    })
    .map_err(|e| anyhow!("failed to start mpv: {e}"))
}

/// Apply the settings that can change while playing. `sound_here` says
/// whether this player is the one that plays the sound, so it isn't heard once
/// per monitor.
pub fn apply_config(mpv: &Mpv, config: &Config, sound_here: bool) -> Result<()> {
    let err = |e| anyhow!("mpv rejected a setting: {e}");
    // With sound off, skip the audio track entirely instead of just muting it.
    let sound = config.sound && sound_here;
    mpv.set_property("aid", if sound { "auto" } else { "no" })
        .map_err(err)?;
    mpv.set_property("volume", i64::from(config.volume))
        .map_err(err)?;
    mpv.set_property("panscan", if config.fill { 1.0 } else { 0.0 })
        .map_err(err)?;
    Ok(())
}
