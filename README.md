# Lumen

A lightweight live video wallpaper for GNOME, written in Rust.

Lumen plays a looping video behind your desktop using [libmpv](https://mpv.io/)
with GPU video decoding. It is one small program with no Python, Flatpak or
GTK. It starts in about 0.3 seconds and uses about 90 MB of memory.

## Benchmarks

Lumen compared with [Hidamari](https://github.com/jeffshee/hidamari), playing
the same video on the same laptop.

|                                                     | **Lumen**        | Hidamari 3.7 (Flatpak) | Difference        |
| --------------------------------------------------- | ---------------------- | ---------------------- | ----------------- |
| Startup (launch until the wallpaper window appears) | **0.29–0.40 s** | 5.5–5.8 s             | about 16× faster |
| Memory (PSS, all processes added up)                | **89 MB**        | 255 MB                 | about 3× less    |
| Processes                                           | 1                      | 5–6                   |                   |
| App CPU while playing                               | 6.5–6.9 %             | 6.2 %                  | about the same    |
| GNOME Shell CPU while playing                       | about 50 %             | 48–63 %               | about the same    |
| Xwayland CPU while playing                          | 2.2–2.4 %             | 2.2–2.5 %             | about the same    |
| Battery draw                                        | 16.2–18.6 W           | 16.5–20.9 W           | within noise      |

CPU figures are percent of one core. With no wallpaper running, GNOME Shell
used 15–17 % and the laptop drew 13.2–13.6 W.

### What the numbers show

- **Startup and memory are where Lumen wins.** Hidamari is a Python app inside
  a Flatpak, made of several processes. Lumen is a single compiled program.
- **CPU while playing is the same.** Both decode the video on the GPU (VA-API),
  so the app itself does little work.
- **The biggest cost is GNOME Shell, not the app.** Redrawing a full-screen
  wallpaper 30 times a second costs GNOME Shell about 35 % of a core. That is
  the same for any video wallpaper. The only way to avoid it is to pause the
  video.
- **Hidamari can pause when a window is maximized; Lumen can't yet.** With that
  setting on, Hidamari costs almost nothing while you work in a maximized
  window. It was turned off for these measurements so that both apps were
  playing the whole time. See the [roadmap](docs/ROADMAP.md).

### Test setup

- **Laptop:** Intel Core i5-8250U, Intel UHD Graphics 620, 15 GB RAM, on battery
- **System:** Ubuntu 24.04, GNOME 46 on Wayland, mpv/libmpv 0.37
- **Video:** 1920×1080, 30 fps, H.264, no audio track, on a 1920×1080 screen
- **Startup:** time from launch until GNOME lists the wallpaper window, 3 runs
  each, warm disk cache. Lumen starts playing about 0.3 s after launch.
  Hidamari also fades the video in over 1.5 s after its window appears.
- **Steady state:** 10 s to settle, then averaged over 30 s. Two alternating
  rounds per app, with idle measurements at the start and end. Memory is PSS
  from `/proc/<pid>/smaps_rollup`. Battery draw is
  `current_now × voltage_now` from `/sys/class/power_supply/BAT0`.
- **Not measured:** GPU load. `intel_gpu_top` needs root.

Battery draw changes with whatever else the laptop is doing, so treat those
numbers as rough.

### Other live wallpaper tools

These haven't been benchmarked. The table only says how each one works and
whether it runs on GNOME with Wayland.

| Tool                  | How it works                                                         | Runs on GNOME Wayland?                                                              |
| --------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Lumen**       | Rust + libmpv, desktop-type window through XWayland                  | Yes                                                                                 |
| Hidamari              | Python app (Flatpak), desktop-type window through XWayland           | Yes                                                                                 |
| Hanabi                | GNOME Shell extension, plays video inside GNOME Shell with GStreamer | Yes. It can pause on maximize, but a crash or leak there affects the whole desktop. |
| mpvpaper              | mpv on the wlroots background layer                                  | No. Sway, Hyprland and other wlroots compositors only.                              |
| xwinwrap + mpv        | Wraps mpv in a root-level X11 window                                 | No. Needs an X11 session.                                                           |
| Komorebi              | Vala/GTK wallpaper manager                                           | No longer maintained                                                                |
| linux-wallpaperengine | Runs Wallpaper Engine scenes                                         | Unreliable on GNOME Wayland                                                         |

## Requirements

- GNOME on Wayland with XWayland (the default on Ubuntu), or GNOME on X11
- libmpv and its development files
- Rust (stable)

```sh
sudo apt install libmpv-dev mpv
# For GPU decoding on Intel:
sudo apt install intel-media-va-driver-non-free
```

## Build

```sh
cargo build --release
```

The binary is `target/release/lumen` (about 1 MB).

## Usage

```sh
lumen set video ~/Videos/rain.mp4   # play a video and remember it (starts Lumen if needed)
lumen start                         # start with the saved video
lumen stop
lumen pause                         # also: resume, toggle
lumen status                        # "playing /path/to/video.mp4" or "not running"
lumen set                           # show all settings (see below to change them)
lumen config                        # print the settings file's path
lumen reload                        # apply changes made to the settings file
```

Lumen runs in the background and keeps playing after you close the terminal.
Its log is at `~/.cache/lumen/lumen.log`.

## Settings

Change any setting with `lumen set`. It is saved and applied straight away:

```sh
lumen set                     # show all settings
lumen set video ~/Videos/rain.mp4
lumen set battery off         # on: pause while on battery
lumen set sound on            # off skips the audio track, which saves CPU
lumen set volume 70           # 0–100, used when sound is on
lumen set fill off            # on: crop to fill the screen, off: whole video
```

Or edit the settings file, `~/.config/lumen/config.toml`:

```toml
video = "/home/you/Videos/rain.mp4"
sound = false   # off skips the audio track entirely, which saves CPU
volume = 50     # 0–100, used when sound is on
fill = true     # true = crop to fill the screen, false = whole video with black bars
pause_on_battery = true   # pause when the charger is unplugged, resume when plugged in
```

Run `lumen reload` after editing. Settings apply without restarting the video.

### Pause on battery

On by default. When you unplug the charger, Lumen pauses the video, and it
resumes when you plug the charger back in. Desktops without a battery are
never paused. Turn it off or on at any time with `lumen set battery off` and
`lumen set battery on`, or by editing `pause_on_battery`. Either way it applies
straight away.

- A video you paused yourself with `lumen pause` stays paused when you plug in.
- `lumen resume` on battery plays the video until the next time you unplug.
- `lumen status` says `paused (on battery)` when the battery is the reason.

### Tips for low resource use

- Use 1080p, 30 fps, H.264 videos. 4K, 60 fps, VP9 or AV1 cost much more on
  integrated GPUs.
- Pause the wallpaper (`lumen pause`) when you don't need it. That removes the
  GNOME Shell redraw cost too.

## How it works

- **Window:** GNOME on Wayland doesn't let normal apps sit below the desktop,
  so Lumen opens an X11 window through XWayland and marks it as
  `_NET_WM_WINDOW_TYPE_DESKTOP`. It asks to be stacked below other desktop
  widgets, such as Conky, and lets every click pass through.
- **Playback:** libmpv draws into that window with VA-API hardware decoding. It
  loops the video, skips audio when sound is off, and keeps a small read-ahead
  buffer.
- **Overview:** the Activities overview draws GNOME's normal wallpaper, not
  Lumen's window. Lumen saves one frame of the video to `~/.cache/lumen/` and
  sets it as that wallpaper, so the overview isn't black.
- **Power:** every 3 seconds Lumen reads `/sys/class/power_supply` to see
  whether a charger is online. Batteries in mice and keyboards are ignored.
  After a video loads it plays for about a second before a battery pause, so
  it never freezes on a fade-in from black.
- **Control:** the `lumen` commands talk to the running wallpaper over a Unix
  socket at `$XDG_RUNTIME_DIR/lumen.sock`
