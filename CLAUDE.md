# Lumen

A live video wallpaper for GNOME on Wayland, written in Rust. It is a single
binary: on each chosen monitor, a libmpv player draws into its own X11
desktop-type window through XWayland, and a
Unix socket lets the `lumen` commands control the running daemon. The
[README](README.md) has the user-facing docs and benchmarks, and
[docs/ROADMAP.md](docs/ROADMAP.md) has what's done and what's next.

## Build and check

```sh
cargo build --release          # binary: target/release/lumen
cargo test                     # unit tests (config parsing, power detection)
cargo fmt && cargo clippy --all-targets
```

`scripts/package.sh` makes the release download,
`dist/lumen-<version>-<arch>-linux.tar.gz`: the binary plus libmpv and the
libraries it needs in `lib/`, minus the ones every GNOME desktop has (the
`system_libs` list). It needs `docker` and `patchelf`. libmpv and FFmpeg are
our own small build (`scripts/libmpv.Dockerfile`, the first run takes a few
minutes), because Ubuntu's made the download 87 MB. That build has every
decoder, but only the encoder, filters and outputs Lumen uses: if the code
starts using another mpv option, output or filter, turn it on there, and test
the packaged binary, not only `target/release/lumen`. It sets each file's RUNPATH so the
binary finds `lib/` beside it or `../lib/lumen`, which is where `lumen install`
copies them (`paths::lib_dir`). Build it on Ubuntu 24.04: the download needs at
least the glibc it was built with. `install.sh` (at the top of the repo) is
the one-line install for users: it finds the latest GitHub release's
`*-x86_64-linux.tar.gz` through the GitHub API and runs its `lumen install`,
so keep that file name pattern.

System deps: `libmpv-dev`. The code uses Rust edition 2024 (let-chains, etc.).
There is no CI. Keep `cargo clippy` free of warnings.

## Source map (`src/`)

| File | What it does |
| --- | --- |
| `main.rs` | clap CLI. `start` spawns `lumen daemon` detached (setsid, log to `~/.cache/lumen/lumen.log`) and waits for the socket. `monitors` asks X directly and needs no daemon. Every other command sends one IPC request. `set <setting> <value>` saves the setting, then sends `reload`. `set` with no setting prints all settings. `set video` starts the daemon if it isn't running. |
| `daemon.rs` | The long-running process. The **main thread** waits for RandR monitor changes and calls `update_screens()`, which starts, moves or stops players to match the chosen monitors (also run at startup and on `reload`). Each **player thread** loops on its mpv's events (startup log, still-frame capture, "settling") and ends when that mpv quits. The **socket thread** answers requests (`status pause resume toggle reload stop`, plus the extension's reports, see `cover.rs`). The **power thread** polls the power source every 3 s. Shared state is `Shared { display, config: Mutex<Config>, state: Mutex<PlayState>, overview: Mutex<Option<PathBuf>> }`; `PlayState.screens` holds one `Screen { player, monitor, pause }` per playing monitor. |
| `config.rs` | `~/.config/lumen/config.toml`: `video`, `sound`, `volume`, `fill`, `pause_on_battery`, `pause_when_hidden`, `play_behind`, `monitors`. It uses `serde(default, deny_unknown_fields)`, so a missing key falls back to its default. `save()` writes the whole file from a hand-written template that keeps the comments. **A new setting must be added in four places: the struct, `Default`, the `save()` template and the test.** |
| `player.rs` | `Player`: one monitor's window plus its mpv (hwdec, loop, no UI, small cache). Its `Drop` destroys mpv **before** the window. `apply_config` sets the properties that can change while playing (`aid`, `volume`, `panscan`); only the first monitor gets sound. |
| `window.rs` | x11rb `Display`: one shared X connection. Lists monitors with RandR 1.5, creates per-monitor `_NET_WM_WINDOW_TYPE_DESKTOP` windows (stacked below other windows, click-through, never focused), and waits for RandR change events. |
| `monitor.rs` | Pure logic: numbers monitors left to right (`number`), and picks the ones that play (`choose`: the wanted numbers, or all if none of them is connected). |
| `background.rs` | Captures one video frame into `~/.cache/lumen/frame-<hash>.jpg` and sets it as GNOME's wallpaper with `gsettings`, because the Activities overview doesn't show our window. |
| `power.rs` | `on_battery()` reads `/sys/class/power_supply`. It ignores peripheral batteries (`scope=Device`) and treats any online non-battery supply (Mains, USB-C) as plugged in. |
| `cover.rs` | Parses the extension's reports (`covered <monitors> <monitor>:<app>...`, `hidden`, `shown`) and decides whether they hide one monitor's wallpaper, skipping apps in `play_behind`. Report monitors count from 0, left to right. |
| `ipc.rs` | One request line per connection. The reply is `ok <msg>` or `error <msg>`. The socket is `$XDG_RUNTIME_DIR/lumen.sock`. |
| `install.rs` | `lumen install` / `uninstall` and start at login. Copies the binary to `~/.local/bin`, writes the helper extension (its files are `include_str!`-ed into the binary), adds it to `org.gnome.shell enabled-extensions` with `gsettings`, adds the Lumen window to the app grid (desktop file and icon), copies that desktop file to the desktop folder on the first install only (executable and `metadata::trusted`, or the desktop won't launch it), and writes `~/.config/autostart/lumen.desktop`. Start at login is that file, not a `config.toml` key, so `lumen set login` skips the config. |
| `ui.rs` | `lumen ui`: writes the built-in window script to `~/.cache/lumen/ui.js` and execs `gjs -m` on it, with `LUMEN_BIN` set. Hidden helpers for it: `ui-state` (settings, daemon status, monitors as one line of hand-written JSON) and `thumbnail <video>` (one frame through libmpv's `vo=image`, cached in `~/.cache/lumen/thumbnails/`). |
| `paths.rs` | XDG paths, and `~` expansion for settings edited by hand. |

`ui/lumen-ui.js` is the Lumen window (GJS and plain GTK 4.10+, no libadwaita,
so the wallpaper itself never loads GTK). It has its own look: all of it is the
`CSS` string at the top, scoped to the `lm` window class, dark whatever the
theme. Library on the left, a fixed-width sidebar with every setting on the
right. Keep the look plain: neutral greys and one amber accent, no gradients. It is built into the binary (`ui.rs`). Like
the extension, it decides nothing: it shows `lumen ui-state` (every 2 s) and
changes things only by running `lumen` commands, one at a time, because each
`lumen set` rewrites the whole settings file. A new setting needs a row there
too, and a field in `ui-state`. `ui/lumen.svg` is its icon. `lumen install`
writes a desktop file named after `ui::APP_ID` and the icon to `~/.local/share`.

`extension/lumen@lumen-wallpaper/` is the helper GNOME Shell extension (GJS,
GNOME 45+). It watches windows from inside GNOME Shell and reports the apps of
maximized and fullscreen windows on the current workspace, or that the screen
is locked. It numbers monitors left to right, the same as `monitor::number`;
keep the two in step. It is built into the binary (`install.rs`), so rebuild and run `lumen install`
to put a changed version in place. It only reports. All decisions, including `play_behind`, stay in
the daemon. GNOME Shell caches extension code, so after changing it the user
must log out and back in to load the new version.

## Things that are easy to get wrong

- **Pause state is not just mpv's `pause` property.** `PlayState` tracks *why*
  the video is paused: `user_paused` (`lumen pause`) and the `battery`
  `AutoPause` apply to every monitor; the `hidden` `AutoPause` and `settled`
  live in each screen's `ScreenPause`. Each mpv's pause is set to
  `user_paused || ((battery.paused || screen.hidden.paused) && screen.settled)`.
  Always change the state, then call `apply()`; never set mpv's `pause`
  directly (`load()` is the one exception, while the screen isn't settled).
  The rules:
  - An automatic pause starts and ends only when its rule changes:
    `pause_on_battery && on_battery` (`set_power()`) or
    `pause_when_hidden && wallpaper_hidden` (`set_cover()`). `reload` calls
    both, so turning a setting on or off applies at once.
  - `resume` clears all pauses, which means playing on battery until the next
    time the charger is unplugged, and behind windows until the wallpaper is
    next hidden.
  - Plugging in never resumes a video the user paused.
- **Settling:** after a file loads, an automatic pause waits until the video has
  played for `FRAME_DELAY` (1 s) after `PlaybackRestart`. That way the
  wallpaper never freezes on a black fade-in, and the still frame is captured
  at the same moment.
- **Exiting:** the daemon ends with `std::process::exit(0)` (from the socket
  thread, on `stop`) and deliberately tears nothing down. Dropping the X
  connection before mpv's video output makes Xlib abort the process. A single
  monitor's player is stopped by sending its mpv `quit`; its thread then drops
  the last `Arc<Player>`, which destroys mpv and then the window.
- **Lock order:** take the `config` lock briefly and release it before taking
  `state` or `overview`. Never hold two of them at once.
- Known open issue: the daemon sometimes dies with
  `XIO: fatal IO error 62 (Timer expired)`, which means it lost its X
  connection (possibly after suspend or a GNOME restart). Nobody has looked
  into it yet.

## Testing the daemon without touching the user's desktop

Running `lumen start` or `lumen set video` opens a **fullscreen window on the
user's real desktop**, and it changes their GNOME wallpaper through `gsettings`.
Don't do that without asking first. If you need to test end to end:

- Point `XDG_CONFIG_HOME` and `XDG_CACHE_HOME` at a scratch folder.
- Put a fake `gsettings` script first in `PATH`.
- Set `XDG_RUNTIME_DIR` to a **short** path, such as
  `/run/user/$UID/lumen-test`. Unix socket paths have a length limit of about
  108 bytes, and deep scratch folders go over it.
- Make a test video with `ffmpeg -f lavfi -i testsrc=...`.
- To simulate unplugging, build a throwaway copy where `power::on_battery()`
  reads a fake folder. Don't commit that hook.
- `lumen install` and `uninstall` write to `~/.local`, `~/.config/autostart`
  and GNOME's extension list. Test them with `HOME` set to a scratch folder
  (unset the `XDG_*_HOME` variables) and the fake `gsettings`. `uninstall`
  also sends `stop`, so keep the short test `XDG_RUNTIME_DIR` too.
- To look at the Lumen window without showing it, run everything inside
  `dbus-run-session` (so nothing reaches the real GNOME Shell): start
  `mutter --headless --wayland --no-x11 --wayland-display=<name>
  --virtual-monitor 1280x860`, then the window with `WAYLAND_DISPLAY=<name>`
  and `GIO_USE_VFS=local GDK_DEBUG=no-portals GTK_A11Y=none` (without them it
  waits on services that the private bus can't start). It still takes about
  25 s to open there. Snapshot it from a throwaway copy of the script: a
  `Gtk.Snapshot`, `win.snapshot_child()` for each child of the window, then
  `render_texture` and `save_to_png`. Don't use `gtk4-broadwayd`: with no
  browser attached its frame clock stops, so the window never updates. A
  small fake daemon on the test socket that answers `status` covers the
  running states.
- Run `lumen stop` and delete the temp folders when you're done.

The window still shows on screen while the test runs, so tell the user
beforehand.

## Conventions

- **Commits:** one short, lowercase, human-sounding line (for example
  `one set command for all settings`). No body, and **no `Co-Authored-By`
  trailer**. Commit only when the user asks.
- **Docs:** when you add a feature, update the README (Usage, Settings, How it
  works) and tick the item in `docs/ROADMAP.md`. Write plain, short sentences.
- **Dependencies:** keep them few. Read sysfs rather than adding D-Bus crates
  unless there is a strong reason.
- **Settings:** a new user-facing setting should also get a `lumen set`
  subcommand (`Setting` enum in `main.rs`), a line in `show_settings`, and a
  row in the Lumen window (`ui/lumen-ui.js`, plus its `ui-state` field).
