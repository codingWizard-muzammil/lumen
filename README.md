# Lumen

A lightweight live video wallpaper for GNOME, written in Rust.

Lumen plays a looping video behind your desktop using [libmpv](https://mpv.io/)
with GPU video decoding. It is one small program that starts in about 0.3
seconds and uses about 90 MB of memory. You pick a video and change the
settings in the [Lumen window](#the-lumen-window) or from the terminal.

## Install

You need GNOME on Wayland (with XWayland, the default on Ubuntu) or on X11, and
a system at least as new as Ubuntu 24.04, Fedora 40 or Debian 13.

Run this in a terminal, without `sudo`:

```sh
curl -fsSL https://raw.githubusercontent.com/codingWizard-muzammil/lumen/master/install.sh | sh
```

Then log out and back in once, and open Lumen from your apps or its desktop
icon (if your GNOME shows desktop icons, as Ubuntu does). Lumen also starts
when you log in; `lumen set login off` turns that off.

- **Update:** run the same command again. It keeps your settings.
- **Uninstall:** run `lumen uninstall`. It keeps your settings in
  `~/.config/lumen`.
- **GPU decoding on Intel** needs the VA-API driver:
  `sudo apt install intel-media-va-driver-non-free`

Or build it yourself, with Rust (stable):

```sh
sudo apt install libmpv-dev mpv
cargo build --release
./target/release/lumen install
```

## The Lumen window

Open Lumen from your apps, or run `lumen ui`. It shows the videos in your
Videos folder: click one to make it your wallpaper. **Open Video…** plays one
from anywhere, and you can also drop a video file on the window. The sidebar
has Pause, Stop and every setting.

Closing the window doesn't stop the wallpaper. It needs GNOME 45 or newer.

## Usage

```sh
lumen ui                            # open the Lumen window
lumen set video ~/Videos/rain.mp4   # play a video and remember it (starts Lumen if needed)
lumen start                         # start with the saved video
lumen stop
lumen pause                         # also: resume, toggle
lumen status                        # what is playing, or why it is paused
lumen monitors                      # list the monitors and their numbers
```

The log is at `~/.cache/lumen/lumen.log`.

## Settings

Change settings in the Lumen window or with `lumen set`. They are saved and
applied straight away:

```sh
lumen set                       # show all settings
lumen set battery off           # on: pause while on battery
lumen set hidden off            # on: pause when you can't see the wallpaper
lumen set play-behind terminal  # apps the video keeps playing behind
lumen set sound on              # off skips the audio track, which saves CPU
lumen set volume 70             # 0–100, used when sound is on
lumen set fill off              # on: crop to fill the screen, off: whole video
lumen set monitors 2            # one or more numbers, or `all`
lumen set login off             # on: start Lumen when you log in
```

You can also edit `~/.config/lumen/config.toml`, then run `lumen reload`.

### Monitors

Lumen plays the video on every monitor by default. To play on only some of
them, list their numbers from `lumen monitors`, such as `lumen set monitors 1 2`.
The others show a still frame. Each extra monitor that plays costs a little
more memory and CPU.

### Pause on battery

On by default. The video pauses when you unplug the charger and resumes when
you plug it back in. `lumen resume` plays it on battery until the next time
you unplug. A video you paused yourself stays paused.

### Pause when hidden

On by default. The video pauses behind a maximized or fullscreen window, on
that monitor only, and when the screen is locked. This uses a small GNOME Shell
extension (GNOME 45 or newer) that `lumen install` sets up. It starts working
after you log out and back in, and needs user extensions turned on in the
Extensions app.

If an app doesn't really hide the wallpaper, such as a transparent terminal,
add it with `lumen set play-behind terminal code`. This replaces the list, and
with no names it empties it. `lumen status` shows the names of the apps that
are maximized right now.

### Tips for low resource use

- Use 1080p, 30 fps, H.264 videos. 4K, 60 fps, VP9 or AV1 cost much more on
  integrated GPUs.
- Pause the wallpaper when you don't need it. Most of the CPU cost is GNOME
  Shell redrawing the screen, and pausing removes that too.

## Benchmarks

Lumen compared with [Hidamari](https://github.com/jeffshee/hidamari) 3.7
(Flatpak), playing the same video on the same laptop:

|                               | **Lumen**        | Hidamari     | Difference        |
| ----------------------------- | ---------------------- | ------------ | ----------------- |
| Download                      | **9.9 MB**       | 34.2 MB      | about 3× smaller |
| Installed size                | **23 MB**        | 86 MB        | about 4× smaller |
| Startup                       | **0.29–0.40 s** | 5.5–5.8 s   | about 16× faster |
| Memory (PSS)                  | **89 MB**        | 255 MB       | about 3× less    |
| App CPU while playing         | 6.5–6.9 %             | 6.2 %        | about the same    |
| GNOME Shell CPU while playing | about 50 %             | 48–63 %     | about the same    |
| Battery draw                  | 16.2–18.6 W           | 16.5–20.9 W | within noise      |

CPU is percent of one core. With no wallpaper, GNOME Shell used 15–17 % and the
laptop drew 13.2–13.6 W. Measured on an Intel Core i5-8250U (UHD Graphics 620)
with Ubuntu 24.04, GNOME 46 on Wayland, Ubuntu's mpv 0.37 and a 1080p, 30 fps
H.264 video, with pausing turned off. The download now uses a smaller mpv build
of our own. Hidamari's sizes don't count the GNOME runtime that Flatpak also
installs for it.

## How it works

- **Wallpaper:** GNOME on Wayland doesn't let normal apps sit below the
  desktop, so Lumen opens a desktop-type X11 window through XWayland on each
  monitor, and libmpv draws the video into it. Clicks pass through.
- **Overview:** the Activities overview shows GNOME's normal wallpaper, so
  Lumen sets that to a frame of your video.
- **Hidden windows:** the extension only reports which windows are maximized.
  The video plays in Lumen, so a problem there can't take GNOME Shell down.
- **Lumen window:** a separate GTK 4 app that runs only while it is open, so
  the wallpaper itself never loads GTK.
