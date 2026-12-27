//! Forward one typed destination to the running Phoenix instance. Use the
//! client's own executable so Windows cannot send the link to Electron. On
//! Linux the forwarding process must not start another loader. Keep Phoenix's
//! normal data directory and single-instance settings intact.

use super::Route;
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A burst of clicks should only start the last requested handoff.
const COALESCE: Duration = Duration::from_millis(80);
const TIMEOUT: Duration = Duration::from_secs(5);
/// Some builds leave their forwarding process alive until Phoenix exits.
/// Bound those processes and never kill a child that might own a window.
const MAX_CHILDREN: usize = 8;

fn command(exe: &Path, route: Route) -> io::Result<Command> {
    let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let client = if cfg!(windows) {
        [
            "Discord.exe",
            "DiscordCanary.exe",
            "DiscordDevelopment.exe",
            "DiscordPTB.exe",
        ]
        .iter()
        .any(|expected| name.eq_ignore_ascii_case(expected))
    } else {
        name == "discord-phoenix"
    };
    if !client || !exe.is_absolute() || !route.valid() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid Phoenix destination",
        ));
    }
    let mut cmd = Command::new(exe);
    cmd.arg(route.link())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "linux")]
    cmd.env_remove("LD_PRELOAD");
    Ok(cmd)
}

#[derive(Default)]
pub struct Navigator {
    queued: Option<(Route, Instant)>,
    handed_off: Option<(Route, Instant)>,
    children: Vec<Child>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Waiting,
    HandedOff,
    Failed,
}

impl Navigator {
    pub fn request(&mut self, route: Route, now: Instant) {
        self.queued = Some((route, now + COALESCE));
        self.handed_off = None;
    }

    /// Sleep until a handoff or timeout is due. Also wake for account
    /// and settings changes when no UI event arrives.
    pub fn wait(&self, now: Instant) -> Duration {
        let poll = Duration::from_secs(1);
        self.queued
            .map(|(_, when)| when)
            .or(self.handed_off.map(|(_, when)| when))
            .map_or(poll, |when| when.saturating_duration_since(now).min(poll))
    }

    /// Only a route that was actually handed to the client can be counted
    /// as a confirmed command in the optional integration diagnostics.
    pub fn handed_off(&self) -> Option<Route> {
        self.handed_off.map(|(route, _)| route)
    }

    pub fn cancel(&mut self) {
        self.queued = None;
        self.handed_off = None;
    }

    /// A successful spawn is not confirmation of a switch. Only the pane
    /// observer clears the request on success. Never loop on a stale tab.
    pub fn tick(&mut self, now: Instant) -> Step {
        self.step(now, |route| {
            command(&std::env::current_exe()?, route)?.spawn()
        })
    }

    pub(crate) fn step(
        &mut self,
        now: Instant,
        spawn: impl FnOnce(Route) -> io::Result<Child>,
    ) -> Step {
        self.children
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
        if self.handed_off.is_some_and(|(_, end)| now >= end) {
            self.cancel();
            return Step::Failed;
        }
        let Some((route, due)) = self.queued else {
            return Step::Waiting;
        };
        if now < due {
            return Step::Waiting;
        }
        self.queued = None;
        if self.children.len() >= MAX_CHILDREN || now >= due + TIMEOUT {
            return Step::Failed;
        }
        match spawn(route) {
            Ok(child) => {
                self.children.push(child);
                self.handed_off = Some((route, now + TIMEOUT));
                Step::HandedOff
            }
            Err(_) => Step::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DM: Route = Route {
        channel: 1_000_000_000_000_000_001,
        guild: None,
    };
    const GUILD: Route = Route {
        channel: 1_000_000_000_000_000_002,
        guild: Some(DM.channel),
    };

    #[test]
    fn only_a_valid_typed_route_to_the_client_is_allowed() {
        let path = std::env::current_exe().unwrap();
        assert!(command(&path, DM).is_err());
        let client = path.with_file_name(if cfg!(windows) {
            "Discord.exe"
        } else {
            "discord-phoenix"
        });
        assert!(command(&client, Route { channel: 0, ..DM }).is_err());
        let cmd = command(&client, GUILD).unwrap();
        assert_eq!(cmd.get_program(), client.as_os_str());
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [GUILD.link().as_str()]);
    }

    #[test]
    fn bursts_coalesce_and_cancel_and_failure_do_not_retry() {
        let mut nav = Navigator::default();
        let now = Instant::now();
        nav.request(DM, now);
        nav.request(GUILD, now);
        assert_eq!(nav.step(now, |_| panic!()), Step::Waiting);
        assert_eq!(
            nav.step(now + COALESCE, |r| {
                assert_eq!(r, GUILD);
                Err(io::ErrorKind::PermissionDenied.into())
            }),
            Step::Failed
        );
        assert_eq!(nav.step(now + TIMEOUT, |_| panic!()), Step::Waiting);
        nav.request(GUILD, now);
        nav.cancel();
        assert_eq!(nav.step(now + TIMEOUT, |_| panic!()), Step::Waiting);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_real_child_gets_one_link_without_inheriting_the_loader_and_times_out_without_a_render() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let client = dir.path().join("discord-phoenix");
        let receipt = dir.path().join("received");
        std::fs::write(
            &client,
            r#"#!/bin/sh
test "$#" = 1 && test -z "$LD_PRELOAD" && printf %s "$1" > "$RECEIPT"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o700)).unwrap();
        for route in [GUILD, DM] {
            let mut nav = Navigator::default();
            let now = Instant::now();
            nav.request(route, now);
            let start = now + COALESCE;
            assert_eq!(
                nav.step(start, |r| command(&client, r)?
                    .env("RECEIPT", &receipt)
                    .spawn()),
                Step::HandedOff
            );
            assert_eq!(nav.handed_off(), Some(route));
            assert!(nav.children[0].wait().unwrap().success());
            assert_eq!(std::fs::read_to_string(&receipt).unwrap(), route.link());
            assert_eq!(nav.step(start + TIMEOUT, |_| panic!()), Step::Failed);
            assert!(nav.children.is_empty());
            assert_eq!(nav.handed_off(), None);
            assert_eq!(
                nav.step(start + TIMEOUT + TIMEOUT, |_| panic!()),
                Step::Waiting
            );
        }
    }
}
