# Lumen

A lightweight live video wallpaper for GNOME, written in Rust.

Lumen plays a looping video behind your desktop using [libmpv](https://mpv.io/)
with GPU video decoding. The wallpaper is one small program with no Python,
Flatpak or GTK. It starts in about 0.3 seconds and uses about 90 MB of memory.
The [Lumen window](#the-lumen-window), where you pick a video and change the
settings, is a separate GTK 4 app (run by GNOME's own GJS) that runs only while
it is open.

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
- **Both can pause when a window is maximized.** With that setting on, a
  video wallpaper costs almost nothing while you work in a maximized window.
  It was turned off for these measurements so that both apps were playing the
  whole time. Lumen needs a small helper extension for it (see
  [Pause when hidden](#pause-when-hidden)).

### The small download

The download brings its own small build of mpv, with only the parts Lumen
uses. Compared with running Lumen on Ubuntu's mpv:

|                                       | **Small mpv** | Ubuntu's mpv | Difference       |
| ------------------------------------- | ------------- | ------------ | ---------------- |
| Download                              | **9.9 MB**    | 87 MB        | about 9× smaller |
| Installed size                        | **23 MB**     | about 200 MB | about 9× smaller |
| Startup (launch until the video plays) | **216 ms**   | 383 ms       | 44 % faster      |
| Memory (PSS)                          | **90 MB**     | 112 MB       | 19 % less        |
| App CPU while playing                 | 5.9–7.3 %     | 5.8–8.0 %    | about the same   |

These are the middle of 3 alternating runs (the range for CPU) on the laptop
below, plugged in, with a 1080p, 30 fps H.264 video. They ran on a headless
GNOME display, so don't compare them with the Hidamari table, which was
measured on a real desktop with Ubuntu's mpv.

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

- Linux with GNOME on Wayland with XWayland (the default on Ubuntu), or GNOME
  on X11. Lumen doesn't run on Windows or macOS.
- For the download: a system at least as new as Ubuntu 24.04 (Fedora 40,
  Debian 13, Arch). It brings its own libmpv, so you don't need to install it.
- To build it yourself: libmpv and its development files, and Rust (stable)

For GPU decoding on Intel, install the VA-API driver:

```sh
sudo apt install intel-media-va-driver-non-free
```

## Install

Run this in a terminal (as yourself, without `sudo`):

```sh
curl -fsSL https://raw.githubusercontent.com/codingWizard-muzammil/lumen/master/install.sh | sh
```

It downloads the latest version from the
[releases page](https://github.com/codingWizard-muzammil/lumen/releases) and
runs `lumen install` for you. Run it again to update.

Or build it yourself:

```sh
sudo apt install libmpv-dev mpv
cargo build --release
./target/release/lumen install
```

`lumen install` sets Lumen up for your user, so it no longer needs this
folder:

- copies the `lumen` command to `~/.local/bin`, and the download's libraries
  to `~/.local/lib/lumen`
- installs the helper extension (it is built into the binary) and turns it on
- adds Lumen to your apps, which opens the [Lumen window](#the-lumen-window)
- puts a Lumen icon on your desktop, which opens the same window (if your
  GNOME shows desktop icons, as Ubuntu does)
- starts Lumen when you log in

Log out and back in once afterwards, so GNOME Shell loads the extension (and
picks up `~/.local/bin` if it didn't exist before). A binary you build
yourself is one file of about 1 MB, so you can also copy it to another
computer that has libmpv and run `lumen install` there.

To update, run the install command again (or build the new version and run
its `lumen install`). It
keeps your settings, keeps start at login off if you turned it off, and
doesn't add the desktop icon again if you deleted it.
`lumen uninstall` stops Lumen and removes what `install` added, but keeps
your settings in `~/.config/lumen`.

## The Lumen window

Open Lumen from your apps, or run `lumen ui`. It has its own dark look,
whatever your GTK theme is. Your videos fill the window, and the sidebar on
the right shows the wallpaper and every setting, so nothing hides in a menu.

- **Library:** the videos in your Videos folder and the folders in it, newest
  first, with a picture of each. Click one to make it your wallpaper. Search
  them by name (Ctrl+F), or show one folder with the buttons next to the
  title. **Open Video…** (Ctrl+O) plays a video from anywhere, and you can
  also drop a video file on the window.
- **Sidebar:** the wallpaper and what Lumen is doing right now, such as
  `Paused (on battery)`, with Pause/Resume and Start/Stop. Below it: sound,
  volume and fill; pause on battery and when hidden; the apps to keep playing
  behind (apps that are maximized right now are offered with one click); the
  monitors (with more than one); and start at login.
- **Menu:** open the settings file or the log, and About.

Changes apply straight away. The window keeps up with changes made elsewhere,
such as `lumen set` in a terminal or unplugging the charger. Closing it
doesn't stop the wallpaper. It needs GJS and GTK 4.10 or newer, which come
with GNOME 45 and newer.

## Usage

```sh
lumen ui                            # open the Lumen window
lumen set video ~/Videos/rain.mp4   # play a video and remember it (starts Lumen if needed)
lumen start                         # start with the saved video
lumen stop
lumen pause                         # also: resume, toggle
lumen status                        # "playing /path/to/video.mp4" or "not running"
lumen set                           # show all settings (see below to change them)
lumen monitors                      # list the monitors and their numbers
lumen config                        # print the settings file's path
lumen reload                        # apply changes made to the settings file
lumen install                       # install for your user (see Install)
lumen uninstall
```

Lumen runs in the background and keeps playing after you close the terminal.
Its log is at `~/.cache/lumen/lumen.log`.

## Settings

Change any setting with `lumen set`. It is saved and applied straight away:

```sh
lumen set                     # show all settings
lumen set video ~/Videos/rain.mp4
lumen set battery off         # on: pause while on battery
lumen set hidden off          # on: pause behind maximized windows (needs the helper extension)
lumen set play-behind terminal  # apps that don't pause it, such as a transparent terminal
lumen set sound on            # off skips the audio track, which saves CPU
lumen set volume 70           # 0–100, used when sound is on
lumen set fill off            # on: crop to fill the screen, off: whole video
lumen set monitors 2          # play on monitor 2 only; `all` for every monitor
lumen set login off           # on: start Lumen when you log in
```

Or edit the settings file, `~/.config/lumen/config.toml`:

```toml
video = "/home/you/Videos/rain.mp4"
sound = false   # off skips the audio track entirely, which saves CPU
volume = 50     # 0–100, used when sound is on
fill = true     # true = crop to fill the screen, false = whole video with black bars
pause_on_battery = true   # pause when the charger is unplugged, resume when plugged in
pause_when_hidden = true  # pause behind maximized or fullscreen windows and the lock screen
play_behind = ["terminal"]  # apps the video keeps playing behind
monitors = []   # monitors that play the video, such as [1, 2]; [] = all
```

Run `lumen reload` after editing. Settings apply without restarting the video.

Start at login isn't in this file. It is `~/.config/autostart/lumen.desktop`,
so GNOME Tweaks' startup apps list shows it too.

### Monitors

With more than one monitor, Lumen plays the video on all of them by default,
each in its own window, so every monitor shows the whole video. To play on
only some of them, list their numbers. `lumen monitors` shows the numbers,
which go from left to right:

```
$ lumen monitors
1  eDP-1      1920x1080 at 0,0     video
2  HDMI-1     2560x1440 at 1920,0  still frame
$ lumen set monitors 1 2      # or: lumen set monitors all
```

- Monitors that don't play the video show a still frame of it, so the
  desktop still matches.
- Each monitor pauses on its own: a maximized window on one monitor pauses
  only that monitor's video (see [Pause when hidden](#pause-when-hidden)).
  The battery, the lock screen and `lumen pause` pause every monitor.
- Plugging in, removing or moving a monitor applies straight away. If none of
  the monitors you chose is connected, the video plays on all of them.
- Each monitor that plays decodes the video again, so every extra monitor
  costs a little more memory and CPU. The sound, if it's on, plays once.
- `lumen status` shows what each monitor is doing.
- The helper extension must be this version or newer, because older ones
  number the monitors differently. Run `lumen install` again, then log out
  and back in.

### Pause on battery

On by default. When you unplug the charger, Lumen pauses the video, and it
resumes when you plug the charger back in. Desktops without a battery are
never paused. Turn it off or on at any time with `lumen set battery off` and
`lumen set battery on`, or by editing `pause_on_battery`. Either way it applies
straight away.

- A video you paused yourself with `lumen pause` stays paused when you plug in.
- `lumen resume` on battery plays the video until the next time you unplug.
- `lumen status` says `paused (on battery)` when the battery is the reason.

### Pause when hidden

On by default, but it only works with the Lumen helper GNOME Shell extension
installed. Lumen pauses the video when you can't see it, and resumes when
you can:

- a maximized or fullscreen window covers the screen, on the current
  workspace. With more than one monitor, each one pauses on its own.
- the screen is locked

Lumen can't see Wayland windows by itself, so the extension watches them from
inside GNOME Shell and tells Lumen when the wallpaper is hidden or shown. It
only reports: the video still plays in Lumen, so a problem in Lumen can't take
GNOME Shell down. `lumen install` installs and turns it on; log out and back
in once so GNOME Shell loads it. You don't need the Extension Manager app or
anything else: GNOME Shell loads extensions from that folder by itself. If
you turned off all user extensions (the main switch in the Extensions app),
`lumen install` says so, and the extension won't run until you turn them
back on. It works with GNOME 45 and newer. Turn the pause off or on with
`lumen set hidden off` and `lumen set hidden on`.

Some apps don't really hide the wallpaper, such as a transparent terminal.
List them in `play_behind`, and the video keeps playing behind them:

```sh
lumen set play-behind terminal code   # replaces the list
lumen set play-behind                 # empties it
```

`lumen status` shows the apps that are maximized right now, with the names to
use. You can write a whole name, such as `org.gnome.Terminal`, or its last
part, `terminal`. Case doesn't matter. A listed app only stops counting by
itself: if Chrome is maximized behind your transparent terminal, the
wallpaper is still hidden, and the video pauses.

```
$ lumen status
playing /home/you/Videos/rain.mp4
maximized: org.gnome.Terminal (plays behind)
```

- A video you paused yourself with `lumen pause` stays paused when you
  un-maximize the window.
- `lumen resume` plays the video behind the window until the next time the
  wallpaper gets hidden.
- `lumen status` says `paused (wallpaper hidden)` when that is the reason.

### Tips for low resource use

- Use 1080p, 30 fps, H.264 videos. 4K, 60 fps, VP9 or AV1 cost much more on
  integrated GPUs.
- Pause the wallpaper (`lumen pause`) when you don't need it. That removes the
  GNOME Shell redraw cost too.

## How it works

- **Window:** GNOME on Wayland doesn't let normal apps sit below the desktop,
  so Lumen opens an X11 window through XWayland for each monitor (found with
  RandR) and marks it as
  `_NET_WM_WINDOW_TYPE_DESKTOP`. It asks to be stacked below other desktop
  widgets, such as Conky, and lets every click pass through.
- **Monitors:** Lumen numbers the monitors left to right and opens a window,
  with its own libmpv player, on each one that plays the video. It listens
  for RandR events, so monitors that are plugged in, removed or moved get
  windows added, closed or moved.
- **Playback:** libmpv draws into each window with VA-API hardware decoding. It
  loops the video, skips audio when sound is off, and keeps a small read-ahead
  buffer.
- **Overview:** the Activities overview draws GNOME's normal wallpaper, not
  Lumen's window. Lumen saves one frame of the video to `~/.cache/lumen/` and
  sets it as that wallpaper, so the overview isn't black.
- **Power:** every 3 seconds Lumen reads `/sys/class/power_supply` to see
  whether a charger is online. Batteries in mice and keyboards are ignored.
  After a video loads it plays for about a second before a battery pause, so
  it never freezes on a fade-in from black.
- **Hidden:** the helper extension watches windows inside GNOME Shell. When
  the maximized and fullscreen windows change, it sends their apps to Lumen's
  socket (`covered 1 0:google-chrome`), and `hidden` when the screen locks.
  Monitors are numbered from 0, left to right, the same order Lumen uses.
  Lumen pauses a monitor's video if that monitor has such a window from an
  app that isn't in `play_behind`. When Lumen starts, the extension sees its
  socket appear and sends the current state.
- **Lumen window:** `lumen ui` runs a GJS script that is built into the
  binary, so the wallpaper itself never loads GTK. The window decides nothing
  by itself. It reads the settings and the state with a hidden
  `lumen ui-state` command every 2 seconds, and changes them by running
  `lumen set`, `lumen pause` and the other commands. The pictures of your
  videos come from `lumen thumbnail`, which uses libmpv to save one frame
  without opening a window, and are cached in `~/.cache/lumen/thumbnails/`.
- **Install:** the helper extension's files are built into the binary.
  `lumen install` copies the binary to `~/.local/bin`, writes the extension to
  `~/.local/share/gnome-shell/extensions/`, adds it to GNOME's
  `enabled-extensions` list, and writes `~/.config/autostart/lumen.desktop`,
  which runs `lumen start` at login. It adds the Lumen window to your apps
  with a desktop file and an icon in `~/.local/share`, and the first time it
  copies that desktop file to your desktop folder, marked as allowed to launch.
- **Control:** the `lumen` commands talk to the running wallpaper over a Unix
  socket at `$XDG_RUNTIME_DIR/lumen.sock`
