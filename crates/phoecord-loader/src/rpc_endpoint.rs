//! The local RPC endpoint apps and games look for (`discord-ipc-N`), taken for RichPresenceBridge
//! (`phoecord_plugins::rich_presence_bridge`).
//!
//! [`spawn`] waits until the plugin runs, then takes `discord-ipc-0` through [`crate::pipe`]
//! (current user only; a name another server owns is refused, so a client that already serves it
//! is left alone) and hands every app that connects to the relay. [`client_endpoint`] opens the
//! client's own endpoint, the lowest other name that answers. [`RpcConn`] is one connection with
//! reads that never wait, so one thread can relay both ways.
//!
//! The names: `\\.\pipe\discord-ipc-N` on Windows; on Linux and macOS `discord-ipc-N` in
//! `$XDG_RUNTIME_DIR`, else `$TMPDIR`, `$TMP`, `$TEMP`, else `/tmp`, where apps look.

// DISCORD-BUG: the client's own endpoint takes apps' SET_ACTIVITY without showing it; remove with RichPresenceBridge when a game's Rich Presence shows with the plugin off (docs/DISCORD-BUGS.md).

use crate::pipe;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How many names apps try (`discord-ipc-0` to `-9`).
const SLOTS: u8 = 10;
/// Apps served at once; more are closed at once.
const MAX_APPS: usize = 32;
/// How often a plugin switched off is asked again whether it runs.
const POLL: Duration = Duration::from_secs(2);

/// The name of endpoint `n` for this user.
pub fn endpoint_name(n: u8) -> Option<String> {
    #[cfg(windows)]
    {
        Some(format!(r"\\.\pipe\discord-ipc-{n}"))
    }
    #[cfg(unix)]
    {
        let dir = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
            .iter()
            .filter_map(std::env::var_os)
            .map(std::path::PathBuf::from)
            .find(|d| d.is_absolute())
            .unwrap_or_else(|| "/tmp".into());
        dir.join(format!("discord-ipc-{n}"))
            .into_os_string()
            .into_string()
            .ok()
    }
}

/// One local RPC connection.
pub struct RpcConn(pipe::Conn);

impl RpcConn {
    fn new(c: pipe::Conn) -> io::Result<RpcConn> {
        #[cfg(unix)]
        c.set_nonblocking(true)?;
        Ok(RpcConn(c))
    }

    /// What has come: `Ok(Some(n))` bytes read, `Ok(Some(0))` once the other end closed,
    /// `Ok(None)` when nothing is there yet.
    pub fn read_now(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        #[cfg(windows)]
        {
            match pipe::bytes_waiting(&self.0)? {
                None => Ok(Some(0)),
                Some(0) => Ok(None),
                Some(n) => {
                    let take = buf.len().min(n);
                    self.0.read(&mut buf[..take]).map(Some)
                }
            }
        }
        #[cfg(unix)]
        {
            match self.0.read(buf) {
                Ok(n) => Ok(Some(n)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    /// Writes all of `data`, waiting up to 5 s while the other end is full.
    pub fn write_all(&mut self, mut data: &[u8]) -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(5);
        while !data.is_empty() {
            match self.0.write(data) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => data = &data[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) && Instant::now() < until =>
                {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
        self.0.flush()
    }
}

/// The client's own endpoint: the lowest name but `ours` that answers.
pub fn client_endpoint(ours: u8) -> Option<RpcConn> {
    (0..SLOTS)
        .filter(|n| *n != ours)
        .filter_map(endpoint_name)
        .find_map(|name| pipe::connect_waiting(&name).ok())
        .and_then(|c| RpcConn::new(c).ok())
}

/// Takes `discord-ipc-0` once `wanted` says the plugin runs and gives each app that connects to
/// `serve` on a thread of its own. Taken, the name is kept for the rest of the run (apps keep
/// reaching the client through the relay even with the plugin off). Taken by someone else (the
/// client, which then serves apps itself), it is said once in `log` and asked for again only
/// after the plugin was off and on.
pub fn spawn(
    wanted: impl Fn() -> bool + Send + 'static,
    serve: impl Fn(RpcConn) + Send + Sync + 'static,
    log: impl Fn(&str) + Send + 'static,
) {
    let serve = Arc::new(serve);
    let _ = std::thread::Builder::new()
        .name("phoecord-rpc-endpoint".into())
        .spawn(move || {
            let Some(name) = endpoint_name(0) else {
                log("rich_presence_bridge: no name for discord-ipc-0, off");
                return;
            };
            let mut was = false;
            loop {
                let now = wanted();
                if now && !was {
                    match pipe::PipeServer::bind(&name) {
                        Ok(server) => {
                            log("rich_presence_bridge: apps reach PhoeCord at discord-ipc-0");
                            accept(server, &serve, &log);
                            return;
                        }
                        Err(e) => log(&format!(
                            "rich_presence_bridge: discord-ipc-0 is taken ({e}); the client serves apps itself until Discord restarts"
                        )),
                    }
                }
                was = now;
                std::thread::sleep(POLL);
            }
        });
}

fn accept(
    mut server: pipe::PipeServer,
    serve: &Arc<impl Fn(RpcConn) + Send + Sync + 'static>,
    log: &impl Fn(&str),
) {
    let busy = Arc::new(AtomicUsize::new(0));
    let mut failures = 0u32;
    loop {
        let conn = match server.accept() {
            Ok(c) => {
                failures = 0;
                c
            }
            Err(e) => {
                failures += 1;
                if failures == 20 {
                    log(&format!(
                        "rich_presence_bridge: accepting keeps failing ({e})"
                    ));
                }
                std::thread::sleep(Duration::from_millis(50 * u64::from(failures.min(20))));
                continue;
            }
        };
        if busy.load(Ordering::Relaxed) >= MAX_APPS {
            continue;
        }
        let Ok(conn) = RpcConn::new(conn) else {
            continue;
        };
        busy.fetch_add(1, Ordering::Relaxed);
        let (serve, done) = (serve.clone(), busy.clone());
        let started = std::thread::Builder::new()
            .name("phoecord-rpc-app".into())
            .spawn(move || {
                serve(conn);
                done.fetch_sub(1, Ordering::Relaxed);
            });
        if started.is_err() {
            busy.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[cfg(any(feature = "dll", feature = "player"))]
impl phoecord_plugins::rich_presence_bridge::Conn for RpcConn {
    fn read_now(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        RpcConn::read_now(self, buf)
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        RpcConn::write_all(self, data)
    }
}

/// [`spawn`] with RichPresenceBridge's relay: what a process running the plugin chain calls once.
#[cfg(any(feature = "dll", feature = "player"))]
pub fn lend(
    wanted: impl Fn() -> bool + Send + Sync + 'static,
    log: impl Fn(&str) + Send + 'static,
) {
    let wanted = Arc::new(wanted);
    let asks = wanted.clone();
    spawn(
        move || asks(),
        move |app| {
            phoecord_plugins::rich_presence_bridge::serve(app, || client_endpoint(0), &*wanted);
        },
        log,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_where_apps_look() {
        let n = endpoint_name(3).unwrap();
        assert!(n.ends_with("discord-ipc-3"), "{n}");
        #[cfg(windows)]
        assert_eq!(n, r"\\.\pipe\discord-ipc-3");
    }

    /// A real pipe: an app talks to a stand-in client through the relay's connection type.
    #[test]
    fn a_connection_reads_without_waiting_and_sees_the_close() {
        #[cfg(windows)]
        let name = format!(r"\\.\pipe\phoecord-rpc-test-{}", std::process::id());
        #[cfg(unix)]
        let name = std::env::temp_dir()
            .join(format!("phoecord-rpc-test-{}", std::process::id()))
            .join("s")
            .display()
            .to_string();
        let mut server = pipe::PipeServer::bind(&name).unwrap();
        let client = std::thread::spawn({
            let name = name.clone();
            move || {
                let mut c = RpcConn::new(pipe::connect_waiting(&name).unwrap()).unwrap();
                c.write_all(b"hello").unwrap();
                let mut buf = [0u8; 8];
                let until = Instant::now() + Duration::from_secs(5);
                loop {
                    match c.read_now(&mut buf).unwrap() {
                        Some(n) if n > 0 => return buf[..n].to_vec(),
                        _ if Instant::now() > until => panic!("no answer"),
                        _ => std::thread::sleep(Duration::from_millis(2)),
                    }
                }
            }
        });
        let mut s = RpcConn::new(server.accept().unwrap()).unwrap();
        let mut got = Vec::new();
        let until = Instant::now() + Duration::from_secs(5);
        let mut buf = [0u8; 8];
        while got.len() < 5 {
            assert!(Instant::now() < until);
            if let Some(n) = s.read_now(&mut buf).unwrap() {
                got.extend_from_slice(&buf[..n]);
            }
        }
        assert_eq!(got, b"hello");
        assert_eq!(s.read_now(&mut buf).unwrap(), None, "nothing more yet");
        s.write_all(b"hi").unwrap();
        assert_eq!(client.join().unwrap(), b"hi");
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match s.read_now(&mut buf) {
                Ok(Some(0)) | Err(_) => break,
                _ if Instant::now() > until => panic!("the close was not seen"),
                _ => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    }
}
