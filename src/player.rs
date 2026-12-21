//! Video playback through libmpv, drawn straight into our X11 window.

use anyhow::{Result, anyhow};
use libmpv2::Mpv;

use crate::config::Config;

pub fn create(wid: u32) -> Result<Mpv> {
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

        // No UI, no input handling, never hide the desktop cursor.
        init.set_option("osc", "no")?;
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

/// Apply the settings that can change while playing.
pub fn apply_config(mpv: &Mpv, config: &Config) -> Result<()> {
    let err = |e| anyhow!("mpv rejected a setting: {e}");
    // With sound off, skip the audio track entirely instead of just muting it.
    mpv.set_property("aid", if config.sound { "auto" } else { "no" })
        .map_err(err)?;
    mpv.set_property("volume", i64::from(config.volume))
        .map_err(err)?;
    mpv.set_property("panscan", if config.fill { 1.0 } else { 0.0 })
        .map_err(err)?;
    Ok(())
}
