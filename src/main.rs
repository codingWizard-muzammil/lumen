mod background;
mod player;
mod window;

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use libmpv2::events::Event;

/// How long to play before grabbing the still frame (skips fade-in from black).
const FRAME_DELAY: Duration = Duration::from_secs(1);

fn main() -> Result<()> {
    let start = Instant::now();

    let video = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow!("usage: lumen <video-file>"))?;
    if !Path::new(&video).is_file() {
        bail!("no such file: {video}");
    }

    // Still frame for the Activities overview: reuse a cached one right away,
    // otherwise capture it shortly after playback starts.
    let frame = background::frame_path(Path::new(&video))?;
    let mut frame_due: Option<Instant> = None;
    let mut frame_done = frame.is_file();
    if frame_done {
        if let Err(e) = background::apply(&frame) {
            eprintln!("lumen: could not set overview wallpaper: {e:#}");
        }
    }

    let win = window::DesktopWindow::create()?;
    let mpv = player::create(win.id)?;
    mpv.command("loadfile", &[&video])
        .map_err(|e| anyhow!("cannot load {video}: {e}"))?;

    let mut reported = false;
    loop {
        let timeout = match frame_due {
            Some(due) if !frame_done => due.saturating_duration_since(Instant::now()).as_secs_f64(),
            _ => -1.0, // nothing scheduled: sleep until mpv has an event
        };
        match mpv.wait_event(timeout) {
            Some(Ok(Event::Shutdown)) => break,
            Some(Ok(Event::PlaybackRestart)) if !reported => {
                reported = true;
                frame_due = Some(Instant::now() + FRAME_DELAY);
                let hwdec: String = mpv
                    .get_property("hwdec-current")
                    .unwrap_or_else(|_| "unknown".into());
                eprintln!(
                    "lumen: playing after {} ms (hwdec: {hwdec})",
                    start.elapsed().as_millis()
                );
            }
            Some(Err(e)) => eprintln!("lumen: mpv error: {e}"),
            _ => {}
        }

        if !frame_done && frame_due.is_some_and(|due| Instant::now() >= due) {
            frame_done = true;
            match background::capture(&mpv, &frame).and_then(|()| background::apply(&frame)) {
                Ok(()) => eprintln!("lumen: overview wallpaper set to {}", frame.display()),
                Err(e) => eprintln!("lumen: could not set overview wallpaper: {e:#}"),
            }
        }
    }
    Ok(())
}
