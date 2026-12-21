//! A fullscreen X11 window that the window manager keeps behind everything.
//!
//! GNOME on Wayland won't let a normal Wayland app sit below the desktop, so we
//! go through XWayland and mark the window as `_NET_WM_WINDOW_TYPE_DESKTOP`.

use anyhow::{Context, Result};
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::Connection;
use x11rb::properties::WmHints;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, PropMode,
    StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub struct DesktopWindow {
    // The window lives as long as this connection, so keep it around.
    _conn: RustConnection,
    pub id: Window,
}

impl DesktopWindow {
    pub fn create() -> Result<Self> {
        let (conn, screen_num) = x11rb::connect(None)
            .context("cannot connect to the X server (is XWayland running?)")?;

        let screen = &conn.setup().roots[screen_num];
        let (root, visual, black) = (screen.root, screen.root_visual, screen.black_pixel);
        let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);

        let id = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            id,
            root,
            0,
            0,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &CreateWindowAux::new().background_pixel(black),
        )?;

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

        conn.change_property32(
            PropMode::REPLACE,
            id,
            window_type,
            AtomEnum::ATOM,
            &[type_desktop],
        )?;
        conn.change_property32(PropMode::REPLACE, id, state, AtomEnum::ATOM, &states)?;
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
        hints.set(&conn, id)?;

        conn.map_window(id)?;
        // Desktop widgets such as Conky share our layer, and GNOME stacks the
        // newest on top. Ask to go to the bottom so they stay visible.
        conn.configure_window(id, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?;
        conn.flush()?;

        Ok(Self { _conn: conn, id })
    }
}
