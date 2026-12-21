// Lumen helper: tells the Lumen wallpaper when nobody can see it.
//
// Lumen runs through XWayland, so it can't see Wayland windows, and GNOME
// doesn't tell ordinary apps which windows are maximized. GNOME Shell knows,
// so this extension watches the windows and sends one line to Lumen's socket
// whenever that changes:
//
//   covered <monitors> <monitor>:<app>...   maximized or fullscreen windows
//                                           on the current workspace
//   hidden                                  the screen is locked
//   shown                                   the extension was turned off
//
// Monitors are numbered from 0, left to right (top to bottom when they line
// up), the same order Lumen numbers them in. GNOME's own monitor indices can
// follow a different order.
//
// Lumen decides whether that hides each monitor's wallpaper (it skips the
// apps in its `play_behind` setting) and whether to pause. If Lumen isn't
// running, nothing happens.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SOCKET = 'lumen.sock';

export default class LumenHelper extends Extension {
    enable() {
        this._windows = new Map(); // Meta.Window -> its signal ids
        this._signals = []; // [object, id] pairs to disconnect
        this._idle = 0;
        this._report = 'shown'; // the current report
        this._sent = null; // the last report sent (null: Lumen needs telling)
        this._sending = false;

        const watch = (object, signal, callback = () => this._queue()) =>
            this._signals.push([object, object.connect(signal, callback)]);

        watch(global.display, 'window-created', (_display, win) => {
            this._track(win);
            this._queue();
        });
        watch(global.display, 'window-entered-monitor');
        watch(global.display, 'window-left-monitor');
        watch(global.display, 'restacked');
        watch(global.workspace_manager, 'active-workspace-changed');
        watch(Main.layoutManager, 'monitors-changed');
        watch(Main.sessionMode, 'updated');

        for (const actor of global.get_window_actors())
            this._track(actor.meta_window);

        // When Lumen starts it creates its socket: tell it the current report.
        const runtimeDir = Gio.File.new_for_path(GLib.get_user_runtime_dir());
        this._monitor = runtimeDir.monitor_directory(Gio.FileMonitorFlags.NONE, null);
        this._monitor.connect('changed', (_monitor, file, _other, event) => {
            if (event === Gio.FileMonitorEvent.CREATED && file.get_basename() === SOCKET) {
                this._sent = null;
                this._flush();
            }
        });

        this._update();
    }

    disable() {
        if (this._idle)
            GLib.source_remove(this._idle);
        this._idle = 0;
        this._monitor.cancel();
        this._monitor = null;
        for (const [object, id] of this._signals)
            object.disconnect(id);
        this._signals = [];
        for (const win of [...this._windows.keys()])
            this._untrack(win);

        // Don't leave Lumen paused once we stop watching.
        this._report = 'shown';
        this._flush();
    }

    _track(win) {
        if (this._windows.has(win))
            return;
        const ids = [
            'notify::minimized',
            'notify::fullscreen',
            'notify::maximized-horizontally',
            'notify::maximized-vertically',
            'workspace-changed',
        ].map(signal => win.connect(signal, () => this._queue()));
        ids.push(win.connect('unmanaged', () => {
            this._untrack(win);
            this._queue();
        }));
        this._windows.set(win, ids);
    }

    _untrack(win) {
        for (const id of this._windows.get(win) ?? [])
            win.disconnect(id);
        this._windows.delete(win);
    }

    // Many signals fire together (a maximize also restacks), so work out the
    // report once, when GNOME Shell is idle.
    _queue() {
        if (this._idle)
            return;
        this._idle = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._idle = 0;
            this._update();
            return GLib.SOURCE_REMOVE;
        });
    }

    _update() {
        this._report = coverReport();
        this._flush();
    }

    // Send the report if it changed. One message at a time, so they arrive in
    // order. If Lumen isn't running the send fails, and that's fine: Lumen
    // gets the report when its socket appears.
    _flush() {
        if (this._sending || this._sent === this._report)
            return;
        const report = this._report;
        this._sending = true;
        send(report)
            .catch(() => {})
            .finally(() => {
                this._sending = false;
                this._sent = report;
                this._flush();
            });
    }
}

function coverReport() {
    if (Main.sessionMode.isLocked)
        return 'hidden';
    const workspace = global.workspace_manager.get_active_workspace();
    const order = monitorOrder();
    const windows = new Set();
    for (const actor of global.get_window_actors()) {
        const win = actor.meta_window;
        if (win.get_window_type() !== Meta.WindowType.NORMAL ||
            win.minimized ||
            !order.has(win.get_monitor()) ||
            !win.located_on_workspace(workspace))
            continue;
        if (win.is_fullscreen() || isMaximized(win))
            windows.add(`${order.get(win.get_monitor())}:${appId(win)}`);
    }
    // Sorted, so the same windows always give the same report.
    return ['covered', global.display.get_n_monitors(), ...[...windows].sort()].join(' ');
}

// GNOME's monitor index -> the monitor's place from left to right.
function monitorOrder() {
    const monitors = [...Main.layoutManager.monitors]
        .sort((a, b) => a.x - b.x || a.y - b.y);
    return new Map(monitors.map((monitor, place) => [monitor.index, place]));
}

// The app's ID without `.desktop`, such as `org.gnome.Terminal`, or the
// window's class if GNOME doesn't know the app.
function appId(win) {
    const app = Shell.WindowTracker.get_default().get_window_app(win);
    let id = app?.get_id();
    if (!id?.endsWith('.desktop'))
        id = win.get_wm_class() || 'unknown';
    return id.replace(/\.desktop$/, '').replace(/\s/g, '_');
}

function isMaximized(win) {
    // GNOME 49 replaced get_maximized() with is_maximized().
    if (win.is_maximized)
        return win.is_maximized();
    return win.get_maximized() === Meta.MaximizeFlags.BOTH;
}

// Send one request line to Lumen's socket. Lumen reads it even after we
// close, so there is no need to wait for its reply.
function send(line) {
    const path = GLib.build_filenamev([GLib.get_user_runtime_dir(), SOCKET]);
    const client = new Gio.SocketClient();
    return new Promise((resolve, reject) => {
        client.connect_async(Gio.UnixSocketAddress.new(path), null, (_client, result) => {
            let connection;
            try {
                connection = client.connect_finish(result);
            } catch (e) {
                reject(e);
                return;
            }
            const bytes = new GLib.Bytes(new TextEncoder().encode(`${line}\n`));
            const output = connection.get_output_stream();
            output.write_bytes_async(bytes, GLib.PRIORITY_DEFAULT, null, (_stream, res) => {
                try {
                    output.write_bytes_finish(res);
                    resolve();
                } catch (e) {
                    reject(e);
                } finally {
                    connection.close_async(GLib.PRIORITY_DEFAULT, null, null);
                }
            });
        });
    });
}
