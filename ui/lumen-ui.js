// The Lumen window: pick a wallpaper and change the settings.
//
// `lumen ui` runs this with `gjs -m`, with LUMEN_BIN set to the lumen binary.
// It is plain GTK 4 with its own look (the CSS below), not libadwaita. The
// library of videos fills the window; the sidebar on the right shows the
// wallpaper, its controls and every setting, so nothing hides behind a menu.
//
// The window decides nothing by itself. It shows what `lumen ui-state`
// prints, and changes things by running `lumen` commands (`lumen set ...`,
// `lumen pause`, ...), so every rule stays in Lumen. It asks again every
// 2 seconds, so it follows changes made elsewhere, such as unplugging the
// charger or `lumen set` in a terminal.

import Gdk from 'gi://Gdk?version=4.0';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Gtk from 'gi://Gtk?version=4.0';
import Pango from 'gi://Pango';
import System from 'system';

Gio._promisify(Gio.Subprocess.prototype, 'communicate_utf8_async');
Gio._promisify(Gio.File.prototype, 'enumerate_children_async');
Gio._promisify(Gio.File.prototype, 'query_info_async');
Gio._promisify(Gio.FileEnumerator.prototype, 'next_files_async');
Gio._promisify(Gtk.FileDialog.prototype, 'open', 'open_finish');
Gio._promisify(Gtk.FileLauncher.prototype, 'launch', 'launch_finish');

const APP_ID = 'io.github.codingWizard_muzammil.Lumen';
const LUMEN = GLib.getenv('LUMEN_BIN') || 'lumen';
const WEBSITE = 'https://github.com/codingWizard-muzammil/lumen';

/** How often to ask Lumen what it is doing. */
const REFRESH_SECONDS = 2;
/** The library shows at most this many videos, newest first. */
const MAX_VIDEOS = 120;
/** The Videos folder and one level of folders in it. */
const SCAN_DEPTH = 2;

// Neutral dark greys and one accent, the amber of the icon's sun.
const CSS = `
window.lm {
    background-color: #121214;
    color: #ececef;
    font-size: 14px;
}
.lm label { color: inherit; }
.lm .secondary { color: #a1a1aa; }
.lm .tertiary { color: #71717a; }
.lm .caption { font-size: 12px; }
.lm .title { font-size: 20px; font-weight: 700; }
.lm .heading { font-weight: 600; }

/* Title bar */
.lm .titlebar-box {
    padding: 8px 10px 8px 16px;
    border-bottom: 1px solid #222226;
}
.lm .logo {
    min-width: 22px; min-height: 22px;
    border-radius: 6px;
    background-color: #f5a540;
    color: #1b1406;
}
.lm .app-name { font-size: 15px; font-weight: 700; }
.lm windowcontrols button {
    min-width: 24px; min-height: 24px;
    margin-left: 8px; padding: 0;
    border-radius: 999px;
    background-color: #26262b;
    border: none; box-shadow: none;
}
.lm windowcontrols button:hover { background-color: #323238; }

/* Controls */
.lm button {
    min-height: 32px;
    padding: 0 14px;
    border-radius: 8px;
    border: none;
    box-shadow: none;
    background-color: #26262b;
    background-image: none;
    color: #ececef;
    font-weight: 500;
}
.lm button:hover { background-color: #2f2f35; }
.lm button:active { background-color: #38383f; }
.lm button:disabled { color: #5c5c64; background-color: #1d1d21; }
.lm button.flat { background-color: transparent; }
.lm button.flat:hover { background-color: #26262b; }
.lm menubutton.flat > button { background-color: transparent; }
.lm menubutton.flat > button:hover, .lm menubutton.flat > button:checked { background-color: #26262b; }
.lm button.image-button { padding: 0; min-width: 32px; }
.lm button.primary { background-color: #f5a540; color: #1b1406; font-weight: 600; }
.lm button.primary:hover { background-color: #ffb655; }
.lm button.primary:disabled { background-color: #4a3c28; color: #1b1406; }
.lm button.pill { border-radius: 999px; min-height: 28px; padding: 0 12px; font-size: 13px; }
.lm button.pill { background-color: transparent; color: #a1a1aa; }
.lm button.pill:hover { background-color: #222226; color: #ececef; }
.lm button.pill:checked { background-color: #2a2a30; color: #ececef; }
.lm button.suggestion { background-color: transparent; border: 1px dashed #3a3a41; }
.lm button.suggestion:hover { border-color: #f5a540; color: #ffd39a; }
.lm entry {
    min-height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid #2c2c31;
    background-color: #1a1a1d;
    color: #ececef;
    box-shadow: none;
    outline: none;
}
.lm entry:focus-within { border-color: #f5a540; }
.lm entry.search { min-width: 320px; background-color: #1c1c20; }
.lm switch {
    border-radius: 999px;
    border: none;
    box-shadow: none;
    background-color: #3a3a41;
    background-image: none;
}
.lm switch:checked { background-color: #f5a540; }
.lm switch slider {
    min-width: 18px; min-height: 18px;
    margin: 2px;
    border-radius: 999px;
    border: none;
    box-shadow: none;
    background-color: #ffffff;
    background-image: none;
}
.lm switch image { color: transparent; }
.lm scale { padding: 8px 0; }
.lm scale trough { min-height: 4px; border-radius: 999px; border: none; background-color: #3a3a41; }
.lm scale highlight { margin: 0; border-radius: 999px; border: none; background-color: #f5a540; background-image: none; }
.lm scale slider {
    min-width: 16px; min-height: 16px;
    margin: -6px;
    border-radius: 999px;
    border: none;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.5);
    background-color: #ffffff;
    background-image: none;
}
.lm scale:disabled trough, .lm scale:disabled highlight { background-color: #2a2a30; }
.lm scale:disabled slider { background-color: #5c5c64; }

/* Library */
.lm .library flowboxchild {
    padding: 6px;
    border-radius: 12px;
    background: none;
    outline: none;
}
.lm .library flowboxchild:hover { background-color: #1a1a1d; }
.lm .library flowboxchild:focus-visible { box-shadow: inset 0 0 0 2px #5c5c64; }
.lm .thumb { border-radius: 8px; background-color: #1f1f23; }
.lm .library flowboxchild.current .thumb { box-shadow: 0 0 0 2px #f5a540; }
.lm .check {
    min-width: 22px; min-height: 22px;
    border-radius: 999px;
    background-color: #f5a540;
    color: #1b1406;
}
.lm .empty {
    padding: 48px 24px;
    border-radius: 12px;
    border: 1px dashed #2c2c31;
}

/* Sidebar */
.lm .sidebar { background-color: #17171a; border-left: 1px solid #222226; }
.lm .preview { border-radius: 10px; background-color: #1f1f23; }
.lm .video-name { font-size: 17px; font-weight: 700; }
.lm .dot { min-width: 8px; min-height: 8px; border-radius: 999px; background-color: #71717a; }
.lm .dot.playing { background-color: #4ade80; }
.lm .dot.paused { background-color: #f5a540; }
.lm .group-title { font-size: 13px; font-weight: 600; color: #a1a1aa; margin: 0 4px; }
.lm .group { border-radius: 10px; background-color: #1e1e22; }
.lm .group > .row { padding: 11px 14px; border-bottom: 1px solid #26262b; }
.lm .group > .row:last-child { border-bottom: none; }
.lm .app-chip { border-radius: 999px; padding: 0 2px 0 10px; background-color: #2a2a30; }
.lm .app-chip button { min-width: 24px; min-height: 24px; border-radius: 999px; }

/* Messages */
.lm .toast {
    padding: 9px 16px;
    border-radius: 8px;
    background-color: #2a2a30;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.4);
}
.lm .error {
    padding: 10px 14px;
    border-radius: 8px;
    background-color: #3a1d20;
    color: #ffb4b4;
}
.lm .drop {
    margin: 16px;
    border-radius: 12px;
    border: 2px dashed #f5a540;
    background-color: rgba(18, 18, 20, 0.88);
}
`;

/** Run `lumen <args>` and return what it prints. Throws with its error. */
async function lumen(...args) {
    const proc = Gio.Subprocess.new([LUMEN, ...args],
        Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE);
    const [stdout, stderr] = await proc.communicate_utf8_async(null, null);
    if (!proc.get_successful()) {
        const msg = (stderr ?? '').trim().replace(/^lumen: /, '');
        throw new Error(msg || `lumen ${args[0]} failed`);
    }
    return (stdout ?? '').trim();
}

const onOff = on => on ? 'on' : 'off';
const capitalize = s => s.charAt(0).toUpperCase() + s.slice(1);
const basename = path => GLib.path_get_basename(path);
const dirname = path => GLib.path_get_dirname(path);

/**
 * A video's name without its extension, and its resolution if the name ends
 * with one (`rain.1920x1080.mp4`). Dashes become spaces in names that have
 * none. The case stays as the file has it.
 */
function describe(path) {
    let name = basename(path).replace(/\.[^.]+$/, '');
    let resolution = null;
    const m = name.match(/[\s._-]*(\d{3,5})x(\d{3,5})$/);
    if (m) {
        resolution = `${m[1]} × ${m[2]}`;
        name = name.slice(0, m.index);
    }
    if (!name.includes(' '))
        name = name.replace(/[-_]+/g, ' ');
    return {name: name.trim() || basename(path), resolution, folder: basename(dirname(path))};
}

function tildePath(path) {
    const home = GLib.get_home_dir();
    return path === home || path.startsWith(`${home}/`)
        ? `~${path.slice(home.length)}` : path;
}

function videosDir() {
    const dir = GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_VIDEOS);
    return Gio.File.new_for_path(dir ?? GLib.build_filenamev([GLib.get_home_dir(), 'Videos']));
}

/** Add the videos in `dir` and its folders, `depth` levels deep, to `found`. */
async function findVideos(dir, depth, found) {
    let enumerator;
    try {
        enumerator = await dir.enumerate_children_async(
            'standard::name,standard::type,standard::is-hidden,' +
            'standard::fast-content-type,time::modified',
            Gio.FileQueryInfoFlags.NONE, GLib.PRIORITY_DEFAULT, null);
    } catch {
        return; // no such folder, or not readable
    }
    for (;;) {
        const infos = await enumerator.next_files_async(100, GLib.PRIORITY_DEFAULT, null);
        if (infos.length === 0)
            break;
        for (const info of infos) {
            if (info.get_is_hidden())
                continue;
            const file = enumerator.get_child(info);
            if (info.get_file_type() === Gio.FileType.DIRECTORY) {
                if (depth > 1)
                    await findVideos(file, depth - 1, found);
            } else if ((info.get_attribute_string('standard::fast-content-type') ?? '')
                .startsWith('video/')) {
                found.push({
                    path: file.get_path(),
                    modified: info.get_modification_date_time()?.to_unix() ?? 0,
                });
            }
        }
    }
    enumerator.close(null);
}

/** A picture that is always 16:9: as tall as its width asks for. */
const WidePicture = GObject.registerClass(
class WidePicture extends Gtk.Picture {
    constructor(naturalWidth = 240) {
        super({content_fit: Gtk.ContentFit.COVER, can_shrink: true});
        this._naturalWidth = naturalWidth;
    }

    vfunc_get_request_mode() {
        return Gtk.SizeRequestMode.HEIGHT_FOR_WIDTH;
    }

    vfunc_measure(orientation, forSize) {
        if (orientation === Gtk.Orientation.HORIZONTAL)
            return [120, this._naturalWidth, -1, -1];
        const height = Math.round((forSize > 0 ? forSize : this._naturalWidth) * 9 / 16);
        return [height, height, -1, -1];
    }
});

/** A scrolled sidebar that is always `width` wide, whatever its content asks for. */
const Sidebar = GObject.registerClass(
class Sidebar extends Gtk.ScrolledWindow {
    constructor(child, width) {
        // Rows inside ask to expand; without hexpand: false that spreads up to here.
        super({child, hscrollbar_policy: Gtk.PolicyType.NEVER, hexpand: false, css_classes: ['sidebar']});
        this._width = width;
    }

    vfunc_measure(orientation, forSize) {
        if (orientation === Gtk.Orientation.HORIZONTAL)
            return [this._width, this._width, -1, -1];
        return super.vfunc_measure(orientation, forSize);
    }
});

// Small helpers to build widgets.

function box(orientation, spacing, children, props = {}) {
    const b = new Gtk.Box({orientation, spacing, ...props});
    for (const child of children) {
        if (child)
            b.append(child);
    }
    return b;
}
const hbox = (spacing, children, props) => box(Gtk.Orientation.HORIZONTAL, spacing, children, props);
const vbox = (spacing, children, props) => box(Gtk.Orientation.VERTICAL, spacing, children, props);

function text(label, classes = '', props = {}) {
    return new Gtk.Label({
        label,
        xalign: 0,
        css_classes: classes ? classes.split(' ') : [],
        // A wrapping label asks for its whole text on one line unless capped.
        // It still wraps at whatever width it gets.
        ...props.wrap ? {max_width_chars: 30} : {},
        ...props,
    });
}

function button({label, icon, classes = '', tooltip, onClick, ...props}) {
    const b = new Gtk.Button({
        css_classes: classes ? classes.split(' ') : [],
        tooltip_text: tooltip ?? null,
        valign: Gtk.Align.CENTER,
        ...props,
    });
    if (icon && label)
        b.child = hbox(8, [new Gtk.Image({icon_name: icon}), text(label)]);
    else if (icon)
        b.icon_name = icon;
    else
        b.label = label;
    if (onClick)
        b.connect('clicked', onClick);
    return b;
}

function removeAll(container) {
    let child;
    while ((child = container.get_first_child()))
        container.remove(child);
}

const LumenWindow = GObject.registerClass(
class LumenWindow extends Gtk.ApplicationWindow {
    constructor(application) {
        super({
            application,
            title: 'Lumen',
            icon_name: APP_ID,
            default_width: 1200,
            default_height: 780,
            width_request: 860,
            height_request: 560,
            css_classes: ['lm'],
        });
        this._state = null; // the last `lumen ui-state`
        this._updating = false; // true while showing the state, so no command runs
        this._busy = 0; // commands running or waiting
        this._commands = Promise.resolve(); // the last command
        this._generation = 0; // goes up when a command ends
        this._refreshing = false;
        this._refreshAgain = false;
        this._volumeTimer = 0;
        this._toastTimer = 0;
        this._paused = false;
        this._previewKey = undefined;
        this._appsKey = null;
        this._monitorsKey = '';
        this._monitorRows = [];
        this._videosKey = null;
        this._scanning = false;
        this._folder = null; // the folder shown; null: all
        this._cards = new Map(); // Gtk.FlowBoxChild -> {path, name, folder, check}
        this._thumbs = new Map(); // video path -> Promise of its thumbnail path
        this._thumbQueue = Promise.resolve();

        this._build();
        this._refresh();
        this._scanVideos();

        this._timer = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, REFRESH_SECONDS, () => {
            this._refresh();
            return GLib.SOURCE_CONTINUE;
        });
        this.connect('close-request', () => {
            this._closed = true;
            GLib.source_remove(this._timer);
            for (const id of [this._volumeTimer, this._toastTimer]) {
                if (id)
                    GLib.source_remove(id);
            }
            return false;
        });
        // Coming back to the window: pick up new videos and settings at once.
        this.connect('notify::is-active', () => {
            if (this.is_active && !this._closed) {
                this._refresh();
                this._scanVideos();
            }
        });
    }

    _build() {
        this.set_titlebar(this._buildTitlebar());

        const body = hbox(0, [this._buildLibrary(), this._buildSidebar()]);
        const overlay = new Gtk.Overlay({child: body});

        this._toastText = text('', 'toast');
        this._toastRevealer = new Gtk.Revealer({
            child: this._toastText,
            transition_type: Gtk.RevealerTransitionType.SLIDE_UP,
            halign: Gtk.Align.CENTER,
            valign: Gtk.Align.END,
            margin_bottom: 24,
            can_target: false,
        });
        overlay.add_overlay(this._toastRevealer);

        // Drop a video file anywhere on the window to play it.
        const dropHint = vbox(8, [
            new Gtk.Image({
                icon_name: 'video-x-generic-symbolic',
                pixel_size: 40,
                vexpand: true,
                valign: Gtk.Align.END,
            }),
            text('Drop the video to make it your wallpaper', 'heading', {
                xalign: 0.5,
                vexpand: true,
                valign: Gtk.Align.START,
            }),
        ], {css_classes: ['drop']});
        const dropRevealer = new Gtk.Revealer({
            child: dropHint,
            transition_type: Gtk.RevealerTransitionType.CROSSFADE,
            can_target: false,
            halign: Gtk.Align.FILL,
            valign: Gtk.Align.FILL,
        });
        overlay.add_overlay(dropRevealer);
        const drop = Gtk.DropTarget.new(Gio.File.$gtype, Gdk.DragAction.COPY);
        drop.connect('enter', () => {
            dropRevealer.reveal_child = true;
            return Gdk.DragAction.COPY;
        });
        drop.connect('leave', () => {
            dropRevealer.reveal_child = false;
        });
        drop.connect('drop', (_target, file) => {
            dropRevealer.reveal_child = false;
            if (!(file instanceof Gio.File))
                return false;
            this._dropped(file);
            return true;
        });
        overlay.add_controller(drop);
        this.set_child(overlay);

        const action = (name, activate) => {
            const a = new Gio.SimpleAction({name});
            a.connect('activate', activate);
            this.add_action(a);
        };
        action('search', () => this._search.grab_focus());
        action('open-video', () => this._chooseFile());
        action('open-config', () => this._openConfig());
        action('open-log', () => this._openLog());
        action('about', () => this._about());
    }

    _buildTitlebar() {
        const logo = new Gtk.Image({
            icon_name: 'media-playback-start-symbolic',
            pixel_size: 10,
            css_classes: ['logo'],
            valign: Gtk.Align.CENTER,
        });
        const brand = hbox(10, [logo, text('Lumen', 'app-name')], {valign: Gtk.Align.CENTER});

        this._search = new Gtk.SearchEntry({
            placeholder_text: 'Search your videos',
            valign: Gtk.Align.CENTER,
        });
        this._search.connect('search-changed', () => this._library.invalidate_filter());
        this._search.connect('stop-search', () => {
            this._search.text = '';
        });

        const menu = new Gio.Menu();
        menu.append('Open Video…', 'win.open-video');
        const files = new Gio.Menu();
        files.append('Open Settings File', 'win.open-config');
        files.append('Open Log', 'win.open-log');
        menu.append_section(null, files);
        const about = new Gio.Menu();
        about.append('About Lumen', 'win.about');
        menu.append_section(null, about);
        const menuButton = new Gtk.MenuButton({
            icon_name: 'open-menu-symbolic',
            menu_model: menu,
            tooltip_text: 'Menu',
            valign: Gtk.Align.CENTER,
            css_classes: ['flat'],
        });

        const bar = new Gtk.CenterBox({
            start_widget: brand,
            center_widget: this._search,
            end_widget: hbox(4, [
                menuButton,
                new Gtk.WindowControls({side: Gtk.PackType.END, valign: Gtk.Align.CENTER}),
            ]),
            css_classes: ['titlebar-box'],
        });
        return new Gtk.WindowHandle({child: bar});
    }

    _buildLibrary() {
        this._errorText = text('', 'error', {wrap: true});
        this._errorRevealer = new Gtk.Revealer({child: this._errorText});

        this._count = text('', 'tertiary', {valign: Gtk.Align.BASELINE});
        this._folders = hbox(4, [], {valign: Gtk.Align.CENTER, margin_start: 16});
        const header = hbox(10, [
            text('Library', 'title', {valign: Gtk.Align.BASELINE}),
            this._count,
            this._folders,
            new Gtk.Box({hexpand: true}),
            button({
                label: 'Open Video…',
                icon: 'document-open-symbolic',
                tooltip: 'Play a video from anywhere',
                onClick: () => this._chooseFile(),
            }),
        ], {margin_start: 6, margin_end: 6});

        this._library = new Gtk.FlowBox({
            selection_mode: Gtk.SelectionMode.NONE,
            activate_on_single_click: true,
            homogeneous: true,
            min_children_per_line: 1,
            max_children_per_line: 12,
            column_spacing: 4,
            row_spacing: 4,
            valign: Gtk.Align.START,
            css_classes: ['library'],
        });
        this._library.set_filter_func(child => this._matches(child));
        this._library.connect('child-activated', (_flow, child) => {
            const card = this._cards.get(child);
            if (card)
                this._setVideo(card.path);
        });

        this._libraryEmpty = vbox(8, [
            new Gtk.Image({icon_name: 'folder-videos-symbolic', pixel_size: 32, css_classes: ['tertiary']}),
            text('No videos yet', 'heading', {xalign: 0.5}),
            text(`Put videos in ${tildePath(videosDir().get_path())}, or use Open Video… to ` +
                'play one from anywhere.', 'secondary', {xalign: 0.5, wrap: true, justify: Gtk.Justification.CENTER}),
        ], {css_classes: ['empty'], visible: false, margin_start: 6, margin_end: 6});
        this._noMatch = text('No videos match your search.', 'secondary', {
            xalign: 0.5, visible: false, margin_top: 32,
        });

        const content = vbox(16, [
            this._errorRevealer,
            header,
            this._library,
            this._libraryEmpty,
            this._noMatch,
        ], {margin_top: 20, margin_bottom: 24, margin_start: 18, margin_end: 18});
        return new Gtk.ScrolledWindow({
            child: content,
            hscrollbar_policy: Gtk.PolicyType.NEVER,
            hexpand: true,
        });
    }

    _buildSidebar() {
        // The wallpaper.
        this._preview = new WidePicture(324);
        this._previewEmpty = vbox(6, [
            new Gtk.Image({icon_name: 'video-x-generic-symbolic', pixel_size: 28, css_classes: ['tertiary']}),
            text('No wallpaper yet', 'secondary', {xalign: 0.5}),
        ], {valign: Gtk.Align.CENTER, halign: Gtk.Align.CENTER});
        const preview = new Gtk.Overlay({
            child: this._preview,
            overflow: Gtk.Overflow.HIDDEN,
            css_classes: ['preview'],
        });
        preview.add_overlay(this._previewEmpty);

        this._videoName = text('', 'video-name', {
            wrap: true,
            wrap_mode: Pango.WrapMode.WORD_CHAR,
            lines: 2,
            ellipsize: Pango.EllipsizeMode.END,
        });
        this._videoInfo = text('', 'secondary caption', {ellipsize: Pango.EllipsizeMode.MIDDLE});
        this._dot = new Gtk.Box({css_classes: ['dot'], valign: Gtk.Align.CENTER});
        this._statusText = text('', '', {ellipsize: Pango.EllipsizeMode.END});
        const status = hbox(8, [this._dot, this._statusText]);

        this._pauseButton = button({
            label: 'Pause',
            hexpand: true,
            onClick: () => this._command([this._paused ? 'resume' : 'pause']),
        });
        this._startButton = button({
            label: 'Start',
            hexpand: true,
            onClick: () => this._command([this._state?.running ? 'stop' : 'start']),
        });
        const controls = hbox(8, [this._pauseButton, this._startButton], {homogeneous: true});

        const now = vbox(12, [
            preview,
            vbox(4, [this._videoName, this._videoInfo]),
            status,
            controls,
        ]);

        // Playback.
        this._sound = this._switchRow('Sound', 'Off skips the audio track, which saves CPU',
            on => this._set('sound', onOff(on)));
        this._volume = new Gtk.Scale({
            adjustment: new Gtk.Adjustment({lower: 0, upper: 100, step_increment: 1, page_increment: 10}),
            draw_value: false,
            hexpand: true,
        });
        this._volumeText = text('', 'secondary', {width_chars: 3, xalign: 1});
        this._volume.connect('value-changed', () => {
            this._volumeText.label = String(Math.round(this._volume.get_value()));
            this._volumeChanged();
        });
        this._volumeRow = vbox(2, [
            hbox(8, [text('Volume', '', {hexpand: true}), this._volumeText]),
            this._volume,
        ], {css_classes: ['row']});
        this._fill = this._switchRow('Fill the screen',
            'Crop the video to fill the screen. Off shows all of it.',
            on => this._set('fill', onOff(on)));

        // Pausing.
        this._battery = this._switchRow('Pause on battery',
            'Plays again when the charger is plugged in',
            on => this._set('battery', onOff(on)));
        this._hidden = this._switchRow('Pause when hidden',
            'Behind maximized and fullscreen windows, and on the lock screen. ' +
            'Needs the helper extension.',
            on => this._set('hidden', onOff(on)));

        this._apps = new Gtk.FlowBox({
            selection_mode: Gtk.SelectionMode.NONE,
            max_children_per_line: 8,
            column_spacing: 6,
            row_spacing: 6,
        });
        this._appEntry = new Gtk.Entry({placeholder_text: 'Add an app, such as terminal'});
        this._appEntry.connect('activate', () => {
            const names = this._appEntry.text.split(/[\s,]+/).filter(a => a);
            this._appEntry.text = '';
            if (names.length)
                this._setApps([...this._state?.play_behind ?? [], ...names]);
        });
        this._suggestions = new Gtk.FlowBox({
            selection_mode: Gtk.SelectionMode.NONE,
            max_children_per_line: 8,
            column_spacing: 6,
            row_spacing: 6,
        });
        this._suggestionsBox = vbox(6, [
            text('Maximized now:', 'secondary caption'),
            this._suggestions,
        ], {visible: false});
        const playBehind = vbox(8, [
            text('Keep playing behind'),
            text('Apps that never pause the video, even maximized, such as a transparent terminal.',
                'secondary caption', {wrap: true}),
            this._apps,
            this._appEntry,
            this._suggestionsBox,
        ], {css_classes: ['row']});

        // Monitors, startup.
        this._monitors = vbox(0, [], {css_classes: ['group']});
        this._monitorGroup = this._group('Monitors', [this._monitors],
            'Monitors that are off show a still frame of the video.');
        this._login = this._switchRow('Start at login', 'Play the wallpaper when you log in',
            on => this._set('login', onOff(on)));

        const content = vbox(22, [
            now,
            this._group('Playback', [vbox(0, [this._sound, this._volumeRow, this._fill], {css_classes: ['group']})]),
            this._group('Pausing', [vbox(0, [this._battery, this._hidden, playBehind], {css_classes: ['group']})]),
            this._monitorGroup,
            this._group('Startup', [vbox(0, [this._login], {css_classes: ['group']})]),
        ], {margin_top: 20, margin_bottom: 24, margin_start: 18, margin_end: 18});

        return new Sidebar(content, 360);
    }

    _group(title, children, description) {
        return vbox(8, [
            text(title, 'group-title'),
            ...children,
            description ? text(description, 'tertiary caption', {wrap: true, margin_start: 4}) : null,
        ]);
    }

    /** A row with a switch. `onToggle(on)` runs when the user flips it. */
    _switchRow(title, subtitle, onToggle) {
        const sw = new Gtk.Switch({valign: Gtk.Align.CENTER});
        sw.connect('notify::active', () => {
            if (!this._updating)
                onToggle(sw.active);
        });
        const subtitleLabel = text(subtitle, 'secondary caption', {wrap: true});
        const row = hbox(12, [
            vbox(2, [text(title), subtitleLabel], {hexpand: true}),
            sw,
        ], {css_classes: ['row']});
        row.switch = sw;
        row.subtitle = subtitleLabel;
        // A click anywhere else on the row flips the switch too.
        const click = new Gtk.GestureClick();
        click.connect('released', (_gesture, _n, x, y) => {
            for (let w = row.pick(x, y, Gtk.PickFlags.DEFAULT); w && w !== row; w = w.get_parent()) {
                if (w === sw)
                    return; // the switch flips itself
            }
            sw.active = !sw.active;
        });
        row.add_controller(click);
        return row;
    }

    /** `lumen set <setting> <values...>` */
    _set(...args) {
        this._command(['set', ...args]);
    }

    /** Run a lumen command, then show the new state. Errors become toasts. */
    async _command(args, done) {
        this._busy++;
        // One at a time, in order: each `lumen set` rewrites the settings file,
        // so two at once could lose a change.
        const run = this._commands.then(() => lumen(...args));
        this._commands = run.catch(() => {});
        try {
            await run;
            if (done)
                this._toast(done);
        } catch (e) {
            this._toast(e.message);
        } finally {
            this._busy--;
            this._generation++;
        }
        this._refresh();
    }

    async _refresh() {
        if (this._refreshing) {
            this._refreshAgain = true;
            return;
        }
        this._refreshing = true;
        try {
            do {
                this._refreshAgain = false;
                const generation = this._generation;
                let state = null, error = null;
                try {
                    state = JSON.parse(await lumen('ui-state'));
                } catch (e) {
                    error = e;
                }
                if (this._closed)
                    return;
                // A command ran meanwhile: this answer may be out of date, and
                // the command asks again when it ends.
                if (this._busy > 0 || generation !== this._generation)
                    continue;
                if (error)
                    this._showError(`Cannot read Lumen’s state: ${error.message}`);
                else
                    this._show(state);
            } while (this._refreshAgain);
        } finally {
            this._refreshing = false;
        }
    }

    _showError(message) {
        if (message)
            this._errorText.label = message;
        this._errorRevealer.reveal_child = Boolean(message);
    }

    _show(s) {
        this._state = s;
        this._updating = true;
        try {
            this._showError(s.error ? `The settings file has an error: ${s.error}` : null);

            // The wallpaper and what it is doing.
            const video = s.video ? describe(s.video) : null;
            this._videoName.label = video?.name ?? 'Choose a video';
            this._videoInfo.label = video
                ? [video.resolution, tildePath(dirname(s.video))].filter(Boolean).join(' · ')
                : 'Click one in your library, or drop one here';
            this._videoInfo.tooltip_text = s.video ?? '';
            this._previewEmpty.visible = !video;

            this._paused = s.running && s.summary.startsWith('paused');
            this._statusText.label = s.running ? capitalize(s.summary) : 'Stopped';
            for (const k of ['playing', 'paused'])
                this._dot.remove_css_class(k);
            if (s.running)
                this._dot.add_css_class(this._paused ? 'paused' : 'playing');

            this._pauseButton.label = this._paused ? 'Resume' : 'Pause';
            this._pauseButton.sensitive = s.running;
            this._startButton.label = s.running ? 'Stop' : 'Start';
            this._startButton.sensitive = s.running || Boolean(video);
            if (s.running)
                this._startButton.remove_css_class('primary');
            else
                this._startButton.add_css_class('primary');

            this._sound.switch.active = s.sound;
            this._volumeRow.sensitive = s.sound;
            if (!this._volumeTimer) {
                this._volume.set_value(s.volume);
                this._volumeText.label = String(s.volume);
            }
            this._fill.switch.active = s.fill;
            this._battery.switch.active = s.pause_on_battery;
            this._hidden.switch.active = s.pause_when_hidden;
            this._login.switch.active = s.login;

            this._showApps(s);
            this._showMonitors(s.monitors);
            this._markCurrent(s.video);
        } finally {
            this._updating = false;
        }
        this._showPreview(s);
    }

    _showApps(s) {
        const key = JSON.stringify([s.play_behind, s.maximized]);
        if (key === this._appsKey)
            return;
        this._appsKey = key;
        removeAll(this._apps);
        for (const app of s.play_behind) {
            this._apps.append(hbox(2, [
                text(app),
                button({
                    icon: 'window-close-symbolic',
                    classes: 'flat image-button',
                    tooltip: `Remove ${app}`,
                    onClick: () => this._setApps(s.play_behind.filter(a => a !== app)),
                }),
            ], {css_classes: ['app-chip']}));
        }
        this._apps.visible = s.play_behind.length > 0;

        // Apps maximized right now that don't play behind yet: one click adds them.
        removeAll(this._suggestions);
        const suggestions = s.maximized
            ? s.maximized.split(', ').filter(a => !a.endsWith('(plays behind)')) : [];
        for (const app of suggestions) {
            this._suggestions.append(button({
                label: `+ ${app}`,
                classes: 'pill suggestion',
                tooltip: `Keep playing behind ${app}`,
                onClick: () => this._setApps([...s.play_behind, app]),
            }));
        }
        this._suggestionsBox.visible = suggestions.length > 0;
    }

    _setApps(apps) {
        this._set('play-behind', ...new Set(apps));
    }

    _showMonitors(monitors) {
        const key = JSON.stringify(monitors.map(m => [m.number, m.name, m.width, m.height]));
        if (key !== this._monitorsKey) {
            this._monitorsKey = key;
            removeAll(this._monitors);
            // The switches together make one setting: the monitors that play.
            this._monitorRows = monitors.map(m => {
                const row = this._switchRow(`Monitor ${m.number}`, '', () => this._monitorsChanged());
                this._monitors.append(row);
                return {row, number: m.number};
            });
        }
        // With one monitor there is nothing to choose.
        this._monitorGroup.visible = monitors.length > 1;
        monitors.forEach((m, i) => {
            const {row} = this._monitorRows[i];
            row.switch.active = m.plays;
            row.subtitle.label = [m.name, `${m.width} × ${m.height}`,
                m.shows || (m.plays ? 'plays the video' : 'still frame')].join(' · ');
        });
    }

    _monitorsChanged() {
        const on = this._monitorRows.filter(m => m.row.switch.active).map(m => String(m.number));
        if (on.length === 0) {
            this._toast('At least one monitor plays the video');
            this._refresh(); // turns the switch back on
            return;
        }
        this._set('monitors', ...on.length === this._monitorRows.length ? ['all'] : on);
    }

    _volumeChanged() {
        if (this._updating)
            return;
        // Wait until the slider stops moving.
        if (this._volumeTimer)
            GLib.source_remove(this._volumeTimer);
        this._volumeTimer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 300, () => {
            this._volumeTimer = 0;
            this._set('volume', String(Math.round(this._volume.get_value())));
            return GLib.SOURCE_REMOVE;
        });
    }

    async _showPreview(s) {
        const video = s.video ?? null;
        if (video === this._previewKey)
            return;
        this._previewKey = video;
        if (!video) {
            this._preview.set_paintable(null);
            return;
        }
        // The full-size still frame Lumen saved for the overview, if it has one yet.
        const file = s.frame ?? await this._thumbnail(video, true);
        if (this._previewKey !== video)
            return; // another video was chosen meanwhile
        if (file)
            this._preview.set_filename(file);
        else
            this._preview.set_paintable(null);
    }

    /** The thumbnail's path, or null. The library's wait their turn. */
    _thumbnail(path, now = false) {
        let thumb = this._thumbs.get(path);
        if (!thumb) {
            const make = () => lumen('thumbnail', path).catch(() => null);
            thumb = now ? make() : this._thumbQueue.then(make);
            if (!now)
                this._thumbQueue = thumb;
            this._thumbs.set(path, thumb);
        }
        return thumb;
    }

    async _scanVideos() {
        if (this._scanning)
            return;
        this._scanning = true;
        try {
            const found = [];
            await findVideos(videosDir(), SCAN_DEPTH, found);
            found.sort((a, b) => b.modified - a.modified);
            const videos = found.slice(0, MAX_VIDEOS);
            const key = videos.map(v => v.path).join('\n');
            if (key === this._videosKey || this._closed)
                return;
            this._videosKey = key;

            removeAll(this._library);
            this._cards.clear();
            for (const video of videos)
                this._library.append(this._card(video.path));
            this._libraryEmpty.visible = videos.length === 0;
            this._count.label = videos.length === 1 ? '1 video' : `${videos.length} videos`;
            this._showFolders(videos);
            this._markCurrent(this._state?.video);
        } finally {
            this._scanning = false;
        }
    }

    /** Buttons that show one folder of the library, if it has more than one. */
    _showFolders(videos) {
        removeAll(this._folders);
        const folders = [...new Set(videos.map(v => basename(dirname(v.path))))];
        if (!folders.includes(this._folder))
            this._folder = null;
        if (folders.length > 1) {
            let first = null;
            for (const folder of [null, ...folders]) {
                const pill = new Gtk.ToggleButton({
                    label: folder ?? 'All',
                    active: folder === this._folder,
                    css_classes: ['pill'],
                    valign: Gtk.Align.CENTER,
                });
                if (first)
                    pill.set_group(first);
                first ??= pill;
                pill.connect('toggled', () => {
                    if (pill.active) {
                        this._folder = folder;
                        this._filterChanged();
                    }
                });
                this._folders.append(pill);
            }
        }
        this._filterChanged();
    }

    _filterChanged() {
        this._library.invalidate_filter();
        const shown = [...this._cards.keys()].some(child => this._matches(child));
        this._noMatch.visible = this._cards.size > 0 && !shown;
    }

    _matches(child) {
        const card = this._cards.get(child);
        if (!card)
            return true;
        if (this._folder && card.folder !== this._folder)
            return false;
        const query = this._search.text.trim().toLowerCase();
        return !query || card.name.toLowerCase().includes(query) ||
            basename(card.path).toLowerCase().includes(query);
    }

    _card(path) {
        const video = describe(path);
        const picture = new WidePicture(196);
        const check = new Gtk.Image({
            icon_name: 'object-select-symbolic',
            pixel_size: 12,
            halign: Gtk.Align.END,
            valign: Gtk.Align.START,
            margin_top: 8,
            margin_end: 8,
            visible: false,
            css_classes: ['check'],
        });
        const thumb = new Gtk.Overlay({
            child: picture,
            overflow: Gtk.Overflow.HIDDEN,
            css_classes: ['thumb'],
        });
        thumb.add_overlay(check);

        const info = [video.resolution, video.folder].filter(Boolean).join(' · ');
        const card = vbox(8, [
            thumb,
            vbox(1, [
                text(video.name, 'heading', {ellipsize: Pango.EllipsizeMode.END, max_width_chars: 12}),
                text(info, 'tertiary caption', {ellipsize: Pango.EllipsizeMode.END, max_width_chars: 12}),
            ], {margin_start: 2, margin_end: 2}),
        ]);
        const child = new Gtk.FlowBoxChild({child: card, tooltip_text: tildePath(path)});
        this._cards.set(child, {path, name: video.name, folder: video.folder, check});
        this._thumbnail(path).then(file => {
            if (file)
                picture.set_filename(file);
        });
        return child;
    }

    /** Mark the library card of the wallpaper's video. */
    _markCurrent(video) {
        for (const [child, card] of this._cards) {
            const current = card.path === video;
            card.check.visible = current;
            if (current)
                child.add_css_class('current');
            else
                child.remove_css_class('current');
        }
    }

    async _setVideo(path) {
        if (path === this._state?.video && this._state?.running)
            return;
        await this._command(['set', 'video', path], `Now playing ${describe(path).name}`);
    }

    async _chooseFile() {
        const filter = new Gtk.FileFilter({name: 'Videos'});
        filter.add_mime_type('video/*');
        const filters = new Gio.ListStore({item_type: Gtk.FileFilter});
        filters.append(filter);
        const dialog = new Gtk.FileDialog({
            title: 'Choose a Video',
            modal: true,
            filters,
            default_filter: filter,
            initial_folder: videosDir(),
        });
        let file;
        try {
            file = await dialog.open(this, null);
        } catch (e) {
            if (!e.matches?.(Gtk.DialogError, Gtk.DialogError.DISMISSED))
                this._toast(e.message);
            return;
        }
        const path = file?.get_path();
        if (path)
            this._setVideo(path);
    }

    async _dropped(file) {
        const path = file.get_path();
        let type = '';
        try {
            const info = await file.query_info_async('standard::content-type',
                Gio.FileQueryInfoFlags.NONE, GLib.PRIORITY_DEFAULT, null);
            type = info.get_content_type() ?? '';
        } catch {}
        if (path && type.startsWith('video/'))
            this._setVideo(path);
        else
            this._toast('That isn’t a video file');
    }

    async _openConfig() {
        try {
            // `lumen config` creates the file if it is missing.
            await this._open(await lumen('config'));
        } catch (e) {
            this._toast(e.message);
        }
    }

    async _openLog() {
        const log = this._state?.log_file;
        if (!log || !GLib.file_test(log, GLib.FileTest.EXISTS)) {
            this._toast('No log yet: Lumen writes one when it starts');
            return;
        }
        try {
            await this._open(log);
        } catch (e) {
            this._toast(e.message);
        }
    }

    async _open(path) {
        const launcher = new Gtk.FileLauncher({file: Gio.File.new_for_path(path)});
        await launcher.launch(this, null);
    }

    _about() {
        new Gtk.AboutDialog({
            transient_for: this,
            modal: true,
            program_name: 'Lumen',
            logo_icon_name: APP_ID,
            version: this._state?.version ?? '',
            comments: 'A lightweight live video wallpaper for GNOME',
            website: WEBSITE,
            website_label: 'Lumen on GitHub',
        }).present();
    }

    _toast(message) {
        this._toastText.label = message;
        this._toastRevealer.reveal_child = true;
        if (this._toastTimer)
            GLib.source_remove(this._toastTimer);
        this._toastTimer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 3500, () => {
            this._toastTimer = 0;
            this._toastRevealer.reveal_child = false;
            return GLib.SOURCE_REMOVE;
        });
    }
});

const LumenApp = GObject.registerClass(
class LumenApp extends Gtk.Application {
    constructor() {
        super({application_id: APP_ID, flags: Gio.ApplicationFlags.DEFAULT_FLAGS});
    }

    vfunc_startup() {
        super.vfunc_startup();
        // Lumen has one look, dark, whatever the desktop's theme.
        Gtk.Settings.get_default().gtk_application_prefer_dark_theme = true;
        const css = new Gtk.CssProvider();
        if (css.load_from_string)
            css.load_from_string(CSS);
        else
            css.load_from_data(CSS, -1);
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION);

        const quit = new Gio.SimpleAction({name: 'quit'});
        quit.connect('activate', () => this.quit());
        this.add_action(quit);
        this.set_accels_for_action('app.quit', ['<Control>q']);
        this.set_accels_for_action('window.close', ['<Control>w']);
        this.set_accels_for_action('win.search', ['<Control>f']);
        this.set_accels_for_action('win.open-video', ['<Control>o']);
    }

    vfunc_activate() {
        (this.active_window ?? new LumenWindow(this)).present();
    }
});

GLib.set_application_name('Lumen');
new LumenApp().run([System.programInvocationName, ...System.programArgs]);
