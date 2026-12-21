# Lumen

A live video wallpaper for GNOME on Wayland, written in Rust. It is a single
binary: libmpv draws into an X11 desktop-type window through XWayland, and a
Unix socket lets the `lumen` commands control the running daemon. The
[README](README.md) has the user-facing docs and benchmarks, and
[docs/ROADMAP.md](docs/ROADMAP.md) has what's done and what's next.

## Build and check

```sh
cargo build --release          # binary: target/release/lumen
cargo test                     # unit tests (config parsing, power detection)
cargo fmt && cargo clippy --all-targets
```

System deps: `libmpv-dev`. The code uses Rust edition 2024 (let-chains, etc.).
There is no CI. Keep `cargo clippy` free of warnings.

## Source map (`src/`)

| File | What it does |
| --- | --- |
| `main.rs` | clap CLI. `start` spawns `lumen daemon` detached (setsid, log to `~/.cache/lumen/lumen.log`) and waits for the socket. Every other command sends one IPC request. `set <setting> <value>` saves the setting, then sends `reload`. `set` with no setting prints all settings. `set video` starts the daemon if it isn't running. |
| `daemon.rs` | The long-running process. The **main thread** loops on mpv events (startup log, still-frame capture, "settling"). The **socket thread** answers requests (`status pause resume toggle reload stop`). The **power thread** polls the power source every 3 s. Shared state is `Shared { mpv, config: Mutex<Config>, state: Mutex<PlayState> }`. |
| `config.rs` | `~/.config/lumen/config.toml`: `video`, `sound`, `volume`, `fill`, `pause_on_battery`. It uses `serde(default, deny_unknown_fields)`, so a missing key falls back to its default. `save()` writes the whole file from a hand-written template that keeps the comments. **A new setting must be added in four places: the struct, `Default`, the `save()` template and the test.** |
| `player.rs` | Creates mpv (hwdec, loop, no UI, small cache). `apply_config` sets the properties that can change while playing (`aid`, `volume`, `panscan`). |
| `window.rs` | x11rb: a fullscreen `_NET_WM_WINDOW_TYPE_DESKTOP` window, stacked below other windows, click-through (empty input shape), never takes focus. |
| `background.rs` | Captures one video frame into `~/.cache/lumen/frame-<hash>.jpg` and sets it as GNOME's wallpaper with `gsettings`, because the Activities overview doesn't show our window. |
| `power.rs` | `on_battery()` reads `/sys/class/power_supply`. It ignores peripheral batteries (`scope=Device`) and treats any online non-battery supply (Mains, USB-C) as plugged in. |
| `ipc.rs` | One request line per connection. The reply is `ok <msg>` or `error <msg>`. The socket is `$XDG_RUNTIME_DIR/lumen.sock`. |
| `paths.rs` | XDG paths, and `~` expansion for settings edited by hand. |

## Things that are easy to get wrong

- **Pause state is not just mpv's `pause` property.** `PlayState` tracks *why*
  the video is paused: `user_paused` (`lumen pause`) or `battery_paused`.
  mpv's pause is set to `user_paused || (battery_paused && settled)`. Always
  change the state, then call `apply()`; never set mpv's `pause` directly.
  The rules:
  - A battery pause starts and ends only when the rule
    `pause_on_battery && on_battery` changes. `set_power()` handles this, and
    `reload` calls it too, so turning the setting on or off applies at once.
  - `resume` clears both pauses, which means playing on battery until the next
    time the charger is unplugged.
  - Plugging in never resumes a video the user paused.
- **Settling:** after a file loads, a battery pause waits until the video has
  played for `FRAME_DELAY` (1 s) after `PlaybackRestart`. That way the
  wallpaper never freezes on a black fade-in, and the still frame is captured
  at the same moment.
- **Exiting:** the daemon ends with `std::process::exit(0)` and deliberately
  tears nothing down. Dropping the X connection before mpv's video output
  makes Xlib abort the process.
- **Lock order:** take the `config` lock briefly and release it before taking
  `state`. Never hold both at once.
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
  subcommand (`Setting` enum in `main.rs`) and a line in `show_settings`.
