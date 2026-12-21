//! The X11 side: finding the monitors, and one window per monitor that the
//! window manager keeps behind everything.
//!
//! GNOME on Wayland won't let a normal Wayland app sit below the desktop, so we
//! go through XWayland and mark each window as `_NET_WM_WINDOW_TYPE_DESKTOP`.

use std::time::Duration;

use anyhow::{Context, Result};
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::Connection;
use x11rb::properties::{WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, PropMode,
    StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::monitor::{self, Monitor};

/// Monitor changes come in bursts. Wait this long for a burst to end.
const SETTLE: Duration = Duration::from_millis(500);

/// One connection to the X server, shared by all of Lumen's windows. The
/// windows live as long as it does, so it stays open until Lumen exits.
pub struct Display {
    conn: RustConnection,
    root: Window,
    visual: u32,
    black: u32,
    /// The server has RandR 1.5, which lists the monitors.
    randr: bool,
    window_type: u32,
    type_desktop: u32,
    state: u32,
    states: [u32; 4],
}

impl Display {
    pub fn connect() -> Result<Self> {
        let (conn, screen_num) = x11rb::connect(None)
            .context("cannot connect to the X server (is XWayland running?)")?;
        let screen = &conn.setup().roots[screen_num];
        let (root, visual, black) = (screen.root, screen.root_visual, screen.black_pixel);

        let randr = conn
            .randr_query_version(1, 5)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|v| (v.major_version, v.minor_version) >= (1, 5));

        let atom = |name: &str| -> Result<u32> {
            Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let window_type = atom("_NET_WM_WINDOW_TYPE")?;
        let type_desktop = atom("_NET_WM_WINDOW_TYPE_DESKTOP")?;
        let state = atom("_NET_WM_STATE")?;
        let states = [
            atom("_NET_WM_STATE_BELOW")?,
            atom("_NET_WM_STATE_SKIP_TASKBAR")?,
            atom("_NET_WM_STATE_SKIP_PAGER")?,
            atom("_NET_WM_STATE_STICKY")?,
        ];

        Ok(Self {
            conn,
            root,
            visual,
            black,
            randr,
            window_type,
            type_desktop,
            state,
            states,
        })
    }

    /// The active monitors, numbered left to right.
    pub fn monitors(&self) -> Result<Vec<Monitor>> {
        let mut monitors = Vec::new();
        if self.randr {
            let reply = self.conn.randr_get_monitors(self.root, true)?.reply()?;
            for m in reply.monitors {
                let name = self.conn.get_atom_name(m.name)?.reply()?.name;
                monitors.push(Monitor {
                    number: 0,
                    name: String::from_utf8_lossy(&name).into_owned(),
                    x: m.x,
                    y: m.y,
                    width: m.width,
                    height: m.height,
                });
            }
        }
        if monitors.is_empty() {
            // No RandR: treat the whole screen as one monitor.
            let root = self.conn.get_geometry(self.root)?.reply()?;
            monitors.push(Monitor {
                number: 0,
                name: "screen".into(),
                x: 0,
                y: 0,
                width: root.width,
                height: root.height,
            });
        }
        Ok(monitor::number(monitors))
    }

    /// Open a desktop window that covers `monitor`.
    pub fn create_window(&self, monitor: &Monitor) -> Result<Window> {
        let conn = &self.conn;
        let id = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            id,
            self.root,
            monitor.x,
            monitor.y,
            monitor.width,
            monitor.height,
            0,
            WindowClass::INPUT_OUTPUT,
            self.visual,
            &CreateWindowAux::new().background_pixel(self.black),
        )?;

        conn.change_property32(
            PropMode::REPLACE,
            id,
            self.window_type,
            AtomEnum::ATOM,
            &[self.type_desktop],
        )?;
        conn.change_property32(
            PropMode::REPLACE,
            id,
            self.state,
            AtomEnum::ATOM,
            &self.states,
        )?;
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"Lumen",
        )?;
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"lumen\0Lumen\0",
        )?;
        self.size_hints(id, monitor)?;

        // Click-through: an empty input region (it also covers mpv's child
        // window) and no keyboard focus. Clicks reach whatever is beneath,
        // and GNOME never raises us above other desktop widgets.
        conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            id,
            0,
            0,
            &[],
        )?;
        let mut hints = WmHints::new();
        hints.input = Some(false);
        hints.set(conn, id)?;

        conn.map_window(id)?;
        // Desktop widgets such as Conky share our layer, and GNOME stacks the
        // newest on top. Ask to go to the bottom so they stay visible.
        conn.configure_window(id, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?;
        conn.flush()?;
        Ok(id)
    }

    /// Move and resize `window` to cover `monitor`.
    pub fn place(&self, window: Window, monitor: &Monitor) -> Result<()> {
        self.size_hints(window, monitor)?;
        self.conn.configure_window(
            window,
            &ConfigureWindowAux::new()
                .x(i32::from(monitor.x))
                .y(i32::from(monitor.y))
                .width(u32::from(monitor.width))
                .height(u32::from(monitor.height)),
        )?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn destroy_window(&self, window: Window) {
        let _ = self.conn.destroy_window(window);
        let _ = self.conn.flush();
    }

    /// Ask to hear about monitors being plugged in, removed or moved.
    pub fn watch_monitors(&self) -> Result<()> {
        if self.randr {
            self.conn.randr_select_input(
                self.root,
                randr::NotifyMask::SCREEN_CHANGE
                    | randr::NotifyMask::CRTC_CHANGE
                    | randr::NotifyMask::OUTPUT_CHANGE,
            )?;
            self.conn.flush()?;
        }
        Ok(())
    }

    /// Block until the monitors change (see `watch_monitors`), and the burst
    /// of changes is over. Without RandR this never returns.
    pub fn wait_for_monitor_change(&self) -> Result<()> {
        loop {
            let event = self.conn.wait_for_event()?;
            if matches!(
                event,
                Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_)
            ) {
                break;
            }
        }
        loop {
            std::thread::sleep(SETTLE);
            let mut more = false;
            while self.conn.poll_for_event()?.is_some() {
                more = true;
            }
            if !more {
                return Ok(());
            }
        }
    }

    /// Tell the window manager where the window goes, so it doesn't place it.
    fn size_hints(&self, window: Window, monitor: &Monitor) -> Result<()> {
        let mut hints = WmSizeHints::new();
        let spec = WmSizeHintsSpecification::UserSpecified;
        hints.position = Some((spec, i32::from(monitor.x), i32::from(monitor.y)));
        hints.size = Some((spec, i32::from(monitor.width), i32::from(monitor.height)));
        hints.set_normal_hints(&self.conn, window)?;
        Ok(())
    }
}
