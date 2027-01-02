//! Linux: the sound of one app as your stream's, through `pactl` (PulseAudio, or PipeWire's
//! PulseAudio server). No native library.
//!
//! While the stream runs:
//!
//! 1. a null sink of our own, `phoecord_share_<pid>`, and a loopback from its monitor to the
//!    default sink, so that you still hear the app;
//! 2. the app's sink inputs are moved into that sink, also the ones it opens later;
//! 3. the capture the client opened on a monitor for the stream is moved to our sink's monitor.
//!    A capture of a monitor that was there before the stream started is left alone (a microphone
//!    that is a monitor), and so is everything that reads no monitor.
//!
//! When the stream ends everything is moved back and both modules are unloaded. A shell that waits
//! for the client's process unloads them when the client dies, and the next start unloads what a
//! dead client left.
//!
//! The parsing and the choice of what to move are plain functions, tested on every platform; the
//! thread that runs `pactl` is Linux only.

use std::collections::{BTreeMap, BTreeSet};

/// The start of our sink's name, followed by the client's process id.
const SINK: &str = "phoecord_share_";

/// Our sink's name in the client with process `pid`.
#[cfg(target_os = "linux")]
fn sink_name(pid: u32) -> String {
    format!("{SINK}{pid}")
}

/// A sink input or a source output of `pactl list`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stream {
    id: u32,
    /// The index of its sink, or of its source.
    at: u32,
    props: BTreeMap<String, String>,
}

impl Stream {
    fn pid(&self) -> Option<u32> {
        self.props.get("application.process.id")?.parse().ok()
    }

    /// What the app picker calls it: its binary, else its name.
    fn app(&self) -> Option<&str> {
        ["application.process.binary", "application.name"]
            .iter()
            .find_map(|key| self.props.get(*key))
            .map(String::as_str)
            .filter(|name| !name.is_empty())
    }

    fn is_of(&self, app: &str) -> bool {
        ["application.process.binary", "application.name"]
            .iter()
            .any(|key| self.props.get(*key).is_some_and(|value| value == app))
    }
}

/// `"a \"b\""` without its quotes and escapes.
fn unquoted(value: &str) -> String {
    let inner = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    out
}

/// The streams of `LC_ALL=C pactl list sink-inputs` (`head` "Sink Input #", `place` "Sink:") or
/// `list source-outputs` ("Source Output #", "Source:"). One without a place is left out.
fn streams(text: &str, head: &str, place: &str) -> Vec<Stream> {
    let mut out: Vec<(Stream, bool)> = Vec::new();
    for line in text.lines() {
        if let Some(id) = line.strip_prefix(head) {
            if let Ok(id) = id.trim().parse() {
                out.push((
                    Stream {
                        id,
                        ..Stream::default()
                    },
                    false,
                ));
            }
            continue;
        }
        let Some((stream, placed)) = out.last_mut() else {
            continue;
        };
        let line = line.trim_start();
        if let Some(at) = line.strip_prefix(place) {
            if let Ok(at) = at.trim().parse() {
                (stream.at, *placed) = (at, true);
            }
        } else if let Some((key, value)) = line.split_once(" = ") {
            stream.props.insert(key.to_owned(), unquoted(value));
        }
    }
    out.into_iter()
        .filter_map(|(stream, placed)| placed.then_some(stream))
        .collect()
}

fn sink_inputs(text: &str) -> Vec<Stream> {
    streams(text, "Sink Input #", "Sink:")
}

fn source_outputs(text: &str) -> Vec<Stream> {
    streams(text, "Source Output #", "Source:")
}

/// The index and name of each line of `pactl list short sinks` or `sources`.
fn named(text: &str) -> BTreeMap<u32, String> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some((fields.next()?.parse().ok()?, fields.next()?.to_owned()))
        })
        .collect()
}

/// The default sink's name in `pactl info`.
fn default_sink(info: &str) -> Option<&str> {
    info.lines()
        .find_map(|line| line.strip_prefix("Default Sink:"))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// The modules of `pactl list short modules` that are ours and of a client that `runs` no more,
/// the loopbacks first.
fn stale_modules(text: &str, runs: &dyn Fn(u32) -> bool) -> Vec<u32> {
    let mut found = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let id = fields.next()?.parse().ok()?;
            let (name, args) = (fields.next()?, fields.next()?);
            let pid = &args[args.find(SINK)? + SINK.len()..];
            let digits = pid.len() - pid.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let pid = pid[..digits].parse().ok()?;
            (!runs(pid)).then_some((name != "module-loopback", id))
        })
        .collect::<Vec<(bool, u32)>>();
    found.sort_unstable();
    found.into_iter().map(|(_, id)| id).collect()
}

/// The apps that play something and are not the client, for the picker.
fn apps(inputs: &[Stream], own: &dyn Fn(u32) -> bool) -> Vec<String> {
    inputs
        .iter()
        .filter(|s| !s.pid().is_some_and(own))
        .filter_map(Stream::app)
        .map(str::to_owned)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// A `pactl` move.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Move {
    Input(u32, String),
    Capture(u32, String),
}

impl Move {
    fn args(&self) -> [String; 3] {
        let (verb, id, to) = match self {
            Move::Input(id, to) => ("move-sink-input", id, to),
            Move::Capture(id, to) => ("move-source-output", id, to),
        };
        [verb.to_owned(), id.to_string(), to.clone()]
    }
}

/// What was moved, to put it back.
#[derive(Debug, Default)]
struct Moved {
    /// Sink input to the sink it played into.
    inputs: BTreeMap<u32, u32>,
    /// Source output to the source it read.
    captures: BTreeMap<u32, u32>,
    /// The captures of a monitor that were there before the stream.
    before: BTreeSet<u32>,
}

/// The sound server now.
struct Server {
    inputs: Vec<Stream>,
    captures: Vec<Stream>,
    sinks: BTreeMap<u32, String>,
    sources: BTreeMap<u32, String>,
    default_sink: Option<String>,
}

impl Server {
    fn reads_a_monitor(&self, capture: &Stream) -> bool {
        self.sources
            .get(&capture.at)
            .is_some_and(|name| name.ends_with(".monitor"))
    }
}

/// The captures of the client's monitors that are there now.
fn monitor_captures(server: &Server, own: &dyn Fn(u32) -> bool) -> BTreeSet<u32> {
    server
        .captures
        .iter()
        .filter(|c| c.pid().is_some_and(own) && server.reads_a_monitor(c))
        .map(|c| c.id)
        .collect()
}

/// What to move now for the sound of `app` to be the stream's, through `sink`; keeps in `moved`
/// where each one was.
fn plan(
    moved: &mut Moved,
    server: &Server,
    app: &str,
    sink: &str,
    own: &dyn Fn(u32) -> bool,
) -> Vec<Move> {
    let monitor = format!("{sink}.monitor");
    let mut moves = Vec::new();
    moved
        .inputs
        .retain(|id, _| server.inputs.iter().any(|s| s.id == *id));
    moved
        .captures
        .retain(|id, _| server.captures.iter().any(|s| s.id == *id));
    for input in &server.inputs {
        if input.pid().is_some_and(own)
            || !input.is_of(app)
            || server.sinks.get(&input.at).is_some_and(|n| n == sink)
        {
            continue;
        }
        moved.inputs.entry(input.id).or_insert(input.at);
        moves.push(Move::Input(input.id, sink.to_owned()));
    }
    for capture in &server.captures {
        if !capture.pid().is_some_and(own)
            || moved.before.contains(&capture.id)
            || !server.reads_a_monitor(capture)
            || server.sources.get(&capture.at) == Some(&monitor)
        {
            continue;
        }
        moved.captures.entry(capture.id).or_insert(capture.at);
        moves.push(Move::Capture(capture.id, monitor.clone()));
    }
    moves
}

/// Whether the client reads our monitor: the stream's capture is there.
fn is_captured(server: &Server, sink: &str, own: &dyn Fn(u32) -> bool) -> bool {
    let monitor = format!("{sink}.monitor");
    server
        .captures
        .iter()
        .any(|c| c.pid().is_some_and(own) && server.sources.get(&c.at) == Some(&monitor))
}

/// What to move back: what plays into our sink and what of the client reads our monitor, also
/// what the server put there by itself (it remembers an app's sink). A place that is gone, or was
/// never seen, gives way to the default; what the user moved elsewhere is left.
fn restore(moved: &Moved, server: &Server, sink: &str, own: &dyn Fn(u32) -> bool) -> Vec<Move> {
    let monitor = format!("{sink}.monitor");
    let fallback = server.default_sink.clone().filter(|name| name != sink);
    let mut moves = Vec::new();
    for input in &server.inputs {
        // Our own loopback plays elsewhere, so it is never one of these.
        if server.sinks.get(&input.at).is_none_or(|n| n != sink) {
            continue;
        }
        let back = moved
            .inputs
            .get(&input.id)
            .and_then(|at| server.sinks.get(at))
            .filter(|name| *name != sink)
            .cloned()
            .or_else(|| fallback.clone());
        if let Some(back) = back {
            moves.push(Move::Input(input.id, back));
        }
    }
    for capture in &server.captures {
        // Left on our monitor it would be given to the default source, a microphone, when the
        // sink goes.
        if !capture.pid().is_some_and(own) || server.sources.get(&capture.at) != Some(&monitor) {
            continue;
        }
        let back = moved
            .captures
            .get(&capture.id)
            .and_then(|at| server.sources.get(at))
            .filter(|name| **name != monitor)
            .cloned()
            .or_else(|| fallback.as_ref().map(|name| format!("{name}.monitor")));
        if let Some(back) = back {
            moves.push(Move::Capture(capture.id, back));
        }
    }
    moves
}

#[cfg(target_os = "linux")]
pub use run::{at_start, start, stop};

#[cfg(target_os = "linux")]
mod run {
    use super::*;
    use crate::log::Logger;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};
    use std::time::{Duration, Instant};

    /// How long a `pactl` may take.
    const PACTL: Duration = Duration::from_secs(2);
    /// Without a capture to redirect this long after the start, the user is told.
    const WARN: Duration = Duration::from_secs(10);
    /// And this long after it the sound is put back.
    const GIVE_UP: Duration = Duration::from_secs(30);
    /// The capture gone this long: the stream ended.
    const ENDED: Duration = Duration::from_secs(3);

    struct Session {
        app: String,
        /// [`Moved::before`] of the stream.
        before: BTreeSet<u32>,
        stop: Arc<AtomicBool>,
        /// Set by the thread when it is over.
        over: Arc<AtomicBool>,
    }

    static SESSION: Mutex<Option<Session>> = Mutex::new(None);
    /// Held by the thread whose modules are loaded.
    static OWNER: Mutex<()> = Mutex::new(());

    fn say(line: &str) {
        Logger::from_env().log(&format!("web_screen_share: app sound: {line}"));
    }

    fn command(program: &str) -> Command {
        let mut command = Command::new(program);
        // Not into the loader again, and in the words the parsing reads.
        command.env_remove("LD_PRELOAD").env("LC_ALL", "C");
        command
    }

    fn pactl<S: AsRef<str>>(args: &[S]) -> Result<String, String> {
        let mut run = command("pactl");
        run.args(args.iter().map(AsRef::as_ref))
            .stdin(Stdio::null());
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(run.output());
        });
        let out = receive
            .recv_timeout(PACTL)
            .map_err(|_| "pactl did not answer".to_owned())?
            .map_err(|e| format!("pactl: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        }
    }

    fn server() -> Result<Server, String> {
        Ok(Server {
            inputs: sink_inputs(&pactl(&["list", "sink-inputs"])?),
            captures: source_outputs(&pactl(&["list", "source-outputs"])?),
            sinks: named(&pactl(&["list", "short", "sinks"])?),
            sources: named(&pactl(&["list", "short", "sources"])?),
            default_sink: default_sink(&pactl(&["info"])?).map(str::to_owned),
        })
    }

    /// The parent of process `pid`.
    fn parent(pid: u32) -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // `pid (name) state ppid ..`, where the name may hold anything.
        stat.get(stat.rfind(')')? + 1..)?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    }

    /// Whether `pid` is the client or a process it started.
    fn own(pid: u32) -> bool {
        let client = std::process::id();
        std::iter::successors(Some(pid), |&p| parent(p))
            .take(16)
            .any(|p| p == client)
    }

    fn runs(pid: u32) -> bool {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }

    /// Unloads what a dead client left and keeps the picker's apps fresh, on a thread of its own.
    pub fn at_start() {
        let work = || {
            match pactl(&["list", "short", "modules"]) {
                Ok(modules) => {
                    for id in stale_modules(&modules, &runs) {
                        let _ = pactl(&["unload-module", &id.to_string()]);
                        say(&format!(
                            "unloaded module {id}, left by a client that ended"
                        ));
                    }
                }
                Err(e) => say(&format!("off ({e}); it needs pactl")),
            }
            loop {
                if let Ok(text) = pactl(&["list", "sink-inputs"]) {
                    phoecord_plugins::web_screen_share::set_apps(apps(&sink_inputs(&text), &own));
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        };
        let thread = std::thread::Builder::new().name("phoecord-apps".into());
        if let Err(e) = thread.spawn(work) {
            say(&format!("no thread for the app list ({e})"));
        }
    }

    /// Makes the sound of `app` the stream's, until [`stop`] or the stream's capture ends. Called
    /// before the client opens that capture.
    pub fn start(app: &str) {
        let mut session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(s) = session.as_ref()
            && s.app == app
            && !s.stop.load(Ordering::Relaxed)
            && !s.over.load(Ordering::Relaxed)
        {
            return;
        }
        // In place of a running one the stream is the same: what was there before it still is, and
        // its capture now reads a monitor that must not count as such.
        let running = session
            .take()
            .filter(|old| !old.over.load(Ordering::Relaxed));
        let before = match running {
            Some(old) => {
                old.stop.store(true, Ordering::Relaxed);
                old.before
            }
            None => server()
                .map(|s| monitor_captures(&s, &own))
                .unwrap_or_default(),
        };
        let kept = before.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let over = Arc::new(AtomicBool::new(false));
        let (app_of, stop_of, over_of) = (app.to_owned(), stop.clone(), over.clone());
        let work = move || {
            let _owner = OWNER.lock().unwrap_or_else(PoisonError::into_inner);
            if let Err(e) = share(&app_of, before, &stop_of) {
                say(&format!("not shared ({e})"));
                warn(&app_of);
            }
            over_of.store(true, Ordering::Relaxed);
        };
        let thread = std::thread::Builder::new().name("phoecord-appsound".into());
        match thread.spawn(work) {
            Ok(_) => {
                *session = Some(Session {
                    app: app.to_owned(),
                    before: kept,
                    stop,
                    over,
                });
            }
            Err(e) => say(&format!("no thread ({e})")),
        }
    }

    /// Puts the sound back, if it is shared.
    pub fn stop() {
        let mut session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(old) = session.take() {
            old.stop.store(true, Ordering::Relaxed);
        }
    }

    fn warn(app: &str) {
        phoecord_transport::host::desktop_notify(
            "PhoeCord",
            &format!(
                "The stream's sound could not be limited to {app}. Viewers may hear other sounds: \
                 stream without sound if that matters."
            ),
        );
    }

    fn load(args: &[&str]) -> Result<u32, String> {
        let out = pactl(args)?;
        out.trim()
            .parse()
            .map_err(|_| format!("pactl gave no module number: {}", out.trim()))
    }

    /// A shell that unloads `modules` once the client is gone.
    fn watchdog(modules: &[u32]) -> Option<Child> {
        const SCRIPT: &str = "while kill -0 \"$0\" 2>/dev/null; do sleep 2; done; \
                              for m in \"$@\"; do pactl unload-module \"$m\"; done";
        command("sh")
            .arg("-c")
            .arg(SCRIPT)
            .arg(std::process::id().to_string())
            .args(modules.iter().map(u32::to_string))
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    }

    fn apply(moves: &[Move]) {
        for one in moves {
            match pactl(&one.args()) {
                Ok(_) => say(&one.args().join(" ")),
                Err(e) => say(&format!("{} failed ({e})", one.args().join(" "))),
            }
        }
    }

    fn share(app: &str, before: BTreeSet<u32>, stop: &AtomicBool) -> Result<(), String> {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let sink = sink_name(std::process::id());
        let speakers = default_sink(&pactl(&["info"])?)
            .map(str::to_owned)
            .ok_or("no default sink")?;
        let null = load(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={sink}"),
            "sink_properties=device.description=PhoeCord_stream_sound",
        ])?;
        let loopback = load(&[
            "load-module",
            "module-loopback",
            &format!("source={sink}.monitor"),
            &format!("sink={speakers}"),
            "latency_msec=60",
            "source_dont_move=true",
        ]);
        let modules = match &loopback {
            Ok(id) => vec![*id, null],
            Err(_) => vec![null],
        };
        let guard = watchdog(&modules);
        let mut moved = Moved {
            before,
            ..Moved::default()
        };
        say(&format!("sharing only {app}, through {sink}"));
        let result = match loopback {
            // Without it you would not hear the app.
            Err(e) => Err(e),
            Ok(_) => {
                follow(&mut moved, app, &sink, stop);
                Ok(())
            }
        };
        if let Ok(server) = server() {
            apply(&restore(&moved, &server, &sink, &own));
        }
        if let Some(mut child) = guard {
            let _ = child.kill();
            let _ = child.wait();
        }
        for id in modules {
            if let Err(e) = pactl(&["unload-module", &id.to_string()]) {
                say(&format!("module {id} was not unloaded ({e})"));
            }
        }
        say("put back");
        result
    }

    /// Moves what belongs to the stream until it ends.
    fn follow(moved: &mut Moved, app: &str, sink: &str, stop: &AtomicBool) {
        let started = Instant::now();
        let mut last_seen = None::<Instant>;
        let mut warned = false;
        while !stop.load(Ordering::Relaxed) {
            match server() {
                Ok(now) => {
                    let moves = plan(moved, &now, app, sink, &own);
                    apply(&moves);
                    if is_captured(&now, sink, &own)
                        || moves.iter().any(|m| matches!(m, Move::Capture(..)))
                    {
                        last_seen = Some(Instant::now());
                    }
                }
                Err(e) => say(&format!("cannot read the sound server ({e})")),
            }
            match last_seen {
                Some(seen) if seen.elapsed() > ENDED => return,
                Some(_) => {}
                None => {
                    if !warned && started.elapsed() > WARN {
                        warned = true;
                        say("no capture of a monitor by the client: nothing to redirect");
                        warn(app);
                    }
                    if started.elapsed() > GIVE_UP {
                        return;
                    }
                }
            }
            // Quick while the capture is awaited: until it is moved it carries more.
            let wait = if last_seen.is_none() && !warned {
                200
            } else {
                1000
            };
            std::thread::sleep(Duration::from_millis(wait));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUTS: &str = "Sink Input #42\n\tDriver: PipeWire\n\tOwner Module: n/a\n\tClient: 41\n\tSink: 55\n\tProperties:\n\t\tapplication.name = \"Firefox\"\n\t\tapplication.process.id = \"900\"\n\t\tapplication.process.binary = \"firefox\"\n\t\tmedia.name = \"a \\\"song\\\" = b\"\n\nSink Input #43\n\tSink: 55\n\tProperties:\n\t\tapplication.name = \"Discord\"\n\t\tapplication.process.id = \"100\"\n\nSink Input #44\n\tSink: 55\n\tProperties:\n\t\tmedia.name = \"loopback-1 output\"\n";

    const CAPTURES: &str = "Source Output #7\n\tSource: 3\n\tProperties:\n\t\tapplication.process.id = \"100\"\nSource Output #8\n\tSource: 4\n\tProperties:\n\t\tapplication.process.id = \"100\"\nSource Output #9\n\tSource: 4\n\tProperties:\n\t\tapplication.process.id = \"900\"\n";

    const SINKS: &str = "55\talsa_output.pci\tPipeWire\ts32le 2ch 48000Hz\tRUNNING\n60\tphoecord_share_100\tPipeWire\n";

    const SOURCES: &str = "3\talsa_input.mic\tPipeWire\n4\talsa_output.pci.monitor\tPipeWire\n5\tphoecord_share_100.monitor\tPipeWire\n";

    const SINK_100: &str = "phoecord_share_100";

    fn own(pid: u32) -> bool {
        pid == 100
    }

    fn server() -> Server {
        Server {
            inputs: sink_inputs(INPUTS),
            captures: source_outputs(CAPTURES),
            sinks: named(SINKS),
            sources: named(SOURCES),
            default_sink: Some("alsa_output.pci".into()),
        }
    }

    #[test]
    fn pactls_lists_are_read() {
        let inputs = sink_inputs(INPUTS);
        assert_eq!(
            inputs.iter().map(|s| s.id).collect::<Vec<_>>(),
            [42, 43, 44]
        );
        assert_eq!((inputs[0].at, inputs[0].pid()), (55, Some(900)));
        assert_eq!(inputs[0].props["media.name"], "a \"song\" = b");
        assert_eq!(source_outputs(CAPTURES)[2].at, 4);
        assert_eq!(named(SINKS)[&60], SINK_100);
        assert_eq!(
            default_sink("Server Name: x\nDefault Sink: a.b\n"),
            Some("a.b")
        );
        assert_eq!(default_sink("Default Sink: \n"), None);
    }

    #[test]
    fn the_picker_lists_what_plays_and_is_not_the_client() {
        assert_eq!(apps(&sink_inputs(INPUTS), &own), ["firefox"]);
    }

    #[test]
    fn only_the_app_and_the_streams_capture_are_moved() {
        let mut moved = Moved::default();
        let moves = plan(&mut moved, &server(), "Firefox", SINK_100, &own);
        assert_eq!(
            moves,
            [
                Move::Input(42, SINK_100.into()),
                // Not the microphone (7), not another app's capture (9).
                Move::Capture(8, format!("{SINK_100}.monitor")),
            ]
        );
        assert_eq!(moved.inputs[&42], 55);
        assert_eq!(moved.captures[&8], 4);
        assert_eq!(moves[0].args(), ["move-sink-input", "42", SINK_100]);
    }

    #[test]
    fn a_monitor_capture_from_before_the_stream_is_left() {
        let mut moved = Moved {
            before: monitor_captures(&server(), &own),
            ..Moved::default()
        };
        assert_eq!(moved.before, BTreeSet::from([8]));
        let moves = plan(&mut moved, &server(), "firefox", SINK_100, &own);
        assert_eq!(moves, [Move::Input(42, SINK_100.into())]);
    }

    #[test]
    fn what_was_moved_is_not_moved_again_and_goes_back() {
        let mut moved = Moved::default();
        plan(&mut moved, &server(), "firefox", SINK_100, &own);
        let mut now = server();
        now.inputs[0].at = 60;
        now.captures[1].at = 5;
        assert!(plan(&mut moved, &now, "firefox", SINK_100, &own).is_empty());
        assert!(is_captured(&now, SINK_100, &own));
        assert_eq!(
            restore(&moved, &now, SINK_100, &own),
            [
                Move::Input(42, "alsa_output.pci".into()),
                Move::Capture(8, "alsa_output.pci.monitor".into()),
            ]
        );
    }

    #[test]
    fn a_gone_place_gives_way_to_the_default_and_what_left_is_left() {
        let mut moved = Moved::default();
        plan(&mut moved, &server(), "firefox", SINK_100, &own);
        // The old sink and monitor are unplugged; a stream the server itself put into ours.
        let mut now = server();
        now.inputs[0].at = 60;
        now.inputs[2].at = 60;
        now.captures[1].at = 5;
        now.sinks.remove(&55);
        now.sources.remove(&4);
        now.default_sink = Some("usb".into());
        assert_eq!(
            restore(&moved, &now, SINK_100, &own),
            [
                Move::Input(42, "usb".into()),
                Move::Input(44, "usb".into()),
                Move::Capture(8, "usb.monitor".into()),
            ]
        );
        // Moved elsewhere by the user meanwhile: not touched.
        assert!(restore(&moved, &server(), SINK_100, &own).is_empty());
    }

    #[test]
    fn only_a_dead_clients_modules_are_stale_and_loopbacks_go_first() {
        let modules = "1\tmodule-null-sink\tsink_name=phoecord_share_50 sink_properties=x\n\
            2\tmodule-loopback\tsource=phoecord_share_50.monitor sink=a\n\
            3\tmodule-null-sink\tsink_name=phoecord_share_100\n\
            4\tmodule-null-sink\tsink_name=other\n\
            5\tmodule-suspend-on-idle\t\n";
        assert_eq!(stale_modules(modules, &|pid| pid == 100), [2, 1]);
    }
}
