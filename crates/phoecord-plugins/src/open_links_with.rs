//! OpenLinksWith: links of Discord open in the browser you choose, not the system's default one.
//!
//! This plugin is the switch and its two settings; the loader applies them (`phoecord-loader`
//! `browser.rs` and `hooks/browser.rs`, Windows). The choice and the parsing of command lines are
//! here, as plain data.

use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};

pub const PLUGIN_ID: &str = "open_links_with";
/// Which browser: one of [`BROWSERS`], `default` or `custom`.
pub const SETTING_BROWSER: &str = "browser";
/// The program (and its arguments) of the `custom` choice.
pub const SETTING_COMMAND: &str = "command";
pub const DEFAULT: &str = "default";
pub const CUSTOM: &str = "custom";

/// Each browser on offer and how its key under `Clients\StartMenuInternet` begins, lower case and
/// without spaces.
pub const BROWSERS: [(&str, &[&str]); 8] = [
    ("chrome", &["googlechrome"]),
    ("firefox", &["firefox"]),
    ("edge", &["microsoftedge"]),
    ("brave", &["brave"]),
    ("opera", &["operastable"]),
    ("opera_gx", &["operagx", "operasoftwaregx"]),
    ("vivaldi", &["vivaldi"]),
    ("yandex", &["yandex"]),
];

/// The setting's options: the system's browser, each of [`BROWSERS`], then the custom command.
pub fn browser_options() -> Vec<Val> {
    [DEFAULT]
        .into_iter()
        .chain(BROWSERS.iter().map(|(id, _)| *id))
        .chain([CUSTOM])
        .map(|v| Val::Str(v.into()))
        .collect()
}

/// Whether a `StartMenuInternet` key named `key` is the browser `choice`.
pub fn is_browser(choice: &str, key: &str) -> bool {
    let key: String = key.to_lowercase().split_whitespace().collect();
    BROWSERS
        .iter()
        .find(|(id, _)| *id == choice)
        .is_some_and(|(_, begins)| begins.iter().any(|b| key.starts_with(b)))
}

/// Whether `url` is a web page's link: what may be given to a browser chosen here. A quote or a
/// control character has no place in a link and would end an argument early.
pub fn is_web(url: &str) -> bool {
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        url.get(..scheme.len())
            .filter(|s| s.eq_ignore_ascii_case(scheme))
            .map(|_| &url[scheme.len()..])
    });
    rest.is_some_and(|r| !r.is_empty()) && !url.chars().any(|c| c == '"' || c.is_control())
}

/// The arguments of a Windows command line: split at blanks outside double quotes, the quotes
/// left out. Backslashes are kept (they are paths here).
pub fn split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(word);
    }
    out
}

/// The program of a custom command and its arguments with the link in them: where the command
/// writes `%1` or `{url}`, else after the last one. `None` for an empty command. A path with
/// blanks is written in quotes.
pub fn custom(command: &str, url: &str) -> Option<(String, Vec<String>)> {
    let mut words = split(command).into_iter();
    let program = words.next().filter(|p| !p.is_empty())?;
    let mut placed = false;
    let mut args: Vec<String> = words
        .map(|w| {
            let filled = w.replace("%1", "{url}");
            placed |= filled.contains("{url}");
            filled.replace("{url}", url)
        })
        .collect();
    if !placed {
        args.push(url.to_owned());
    }
    Some((program, args))
}

/// The link a command line opens, when its last argument is one: `"browser.exe" https://…`, or
/// everything after `--single-argument`. With the program the line starts with.
pub fn opened_link(line: &str) -> Option<(String, String)> {
    const SINGLE: &str = "--single-argument ";
    let words = split(line);
    let program = words.first()?.clone();
    let url = match line.find(SINGLE) {
        Some(at) => line[at + SINGLE.len()..]
            .trim()
            .trim_matches('"')
            .to_owned(),
        None if words.len() > 1 => words.last()?.clone(),
        None => return None,
    };
    is_web(&url).then_some((program, url))
}

/// The file name of a program's path, lower case and ending in `.exe`.
pub fn exe_name(path: &str) -> String {
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    if name.ends_with(".exe") {
        name
    } else {
        format!("{name}.exe")
    }
}

/// `program` and `args` as one Windows command line, quoted as the C runtime reads it.
pub fn command_line(program: &str, args: &[String]) -> String {
    let mut out = format!("\"{program}\"");
    for arg in args {
        out.push(' ');
        out.push_str(&quoted(arg));
    }
    out
}

/// One argument in quotes: backslashes before the closing quote are doubled.
pub fn quoted(arg: &str) -> String {
    let trailing = arg.len() - arg.trim_end_matches('\\').len();
    format!("\"{arg}{}\"", "\\".repeat(trailing))
}

pub struct OpenLinksWith {
    manifest: Manifest,
}

impl OpenLinksWith {
    pub fn new() -> OpenLinksWith {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "OpenLinksWith",
            env!("CARGO_PKG_VERSION"),
            "Open links in the browser you choose",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        OpenLinksWith { manifest: m }
    }
}

impl Default for OpenLinksWith {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OpenLinksWith {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The loader opens the links; nothing in the traffic changes.
    fn wants(&self, _: &EventKind) -> bool {
        false
    }

    fn on_event(&self, _: &mut dyn Host, _: Event<'_>) -> Verdict {
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_told_by_its_key() {
        assert!(is_browser("chrome", "Google Chrome"));
        assert!(is_browser("firefox", "Firefox-308046B0AF4A39CB"));
        assert!(is_browser("opera_gx", "Opera GXStable"));
        assert!(!is_browser("opera", "Opera GXStable"));
        assert!(!is_browser("edge", "Google Chrome"));
        assert!(!is_browser("default", "Google Chrome"));
    }

    #[test]
    fn only_web_links() {
        assert!(is_web("https://a.example/x?y=1"));
        assert!(is_web("HTTP://a.example"));
        assert!(!is_web("discord://-/channels/1/2"));
        assert!(!is_web("https://"));
        assert!(!is_web("https://a\" --flag"));
        assert!(!is_web("пример"));
    }

    #[test]
    fn a_custom_command_gets_the_link() {
        let url = "https://a.example/?q=1&b=2";
        assert_eq!(
            custom(r#""C:\Program Files\B\b.exe" -new-tab"#, url),
            Some((
                r"C:\Program Files\B\b.exe".into(),
                vec!["-new-tab".into(), url.into()]
            ))
        );
        assert_eq!(
            custom("b.exe --url=%1 -x", url).unwrap().1,
            vec![format!("--url={url}"), "-x".into()]
        );
        assert_eq!(custom("b.exe {url}", url).unwrap().1, vec![url.to_owned()]);
        assert_eq!(custom("   ", url), None);
    }

    #[test]
    fn a_command_line_that_opens_a_link() {
        let opened = opened_link(r#""C:\C\chrome.exe" --single-argument https://a.example/x y"#);
        assert_eq!(
            opened,
            Some((r"C:\C\chrome.exe".into(), "https://a.example/x y".into()))
        );
        assert_eq!(
            opened_link(r#"firefox.exe -osint -url "https://a.example""#)
                .unwrap()
                .1,
            "https://a.example"
        );
        assert_eq!(opened_link(r#""C:\D\Discord.exe" --start-minimized"#), None);
        assert_eq!(opened_link("https://a.example"), None);
        assert_eq!(opened_link("app.exe --app=https://a.example"), None);
    }

    #[test]
    fn program_names_and_quotes() {
        assert_eq!(exe_name(r"C:\A\Chrome.EXE"), "chrome.exe");
        assert_eq!(exe_name("firefox"), "firefox.exe");
        assert_eq!(
            command_line(r"C:\b b\b.exe", &["a b".into(), r"c\".into()]),
            r#""C:\b b\b.exe" "a b" "c\\""#
        );
    }

    #[test]
    fn it_is_a_switch_only() {
        assert!(!OpenLinksWith::new().wants(&EventKind::Dispatch { name: "READY" }));
        assert_eq!(browser_options().len(), BROWSERS.len() + 2);
    }
}
