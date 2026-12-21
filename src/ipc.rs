//! Talking to the running wallpaper over a Unix socket.
//!
//! One request line per connection ("pause", "status", ...). The reply is
//! "ok [message]" or "error <message>" and ends when the daemon closes the
//! connection, so messages may span several lines.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::paths;

/// Send `request` to the running wallpaper. `None` means Lumen isn't running.
pub fn request(request: &str) -> Result<Option<String>> {
    let mut stream = match UnixStream::connect(paths::socket()) {
        Ok(s) => s,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
            return Ok(None);
        }
        Err(e) => return Err(e).context("cannot reach Lumen"),
    };
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    writeln!(stream, "{request}")?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .context("no reply from Lumen")?;
    Ok(Some(reply.trim_end().to_owned()))
}

/// Claim the control socket. Fails if another Lumen is already running.
pub fn bind() -> Result<UnixListener> {
    let path = paths::socket();
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) if e.kind() == ErrorKind::AddrInUse => {
            if UnixStream::connect(&path).is_ok() {
                bail!("Lumen is already running");
            }
            // Left over from a crash: nobody is listening, so take it over.
            std::fs::remove_file(&path)?;
            UnixListener::bind(&path)?
        }
        Err(e) => return Err(e).with_context(|| format!("cannot create {}", path.display())),
    };
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Read one request line from a client.
pub fn read_request(stream: &UnixStream) -> Result<String> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

pub fn reply(mut stream: &UnixStream, result: &Result<String>) {
    let text = match result {
        Ok(msg) => format!("ok {msg}"),
        Err(e) => format!("error {e:#}"),
    };
    let _ = stream.write_all(text.trim_end().as_bytes());
}
