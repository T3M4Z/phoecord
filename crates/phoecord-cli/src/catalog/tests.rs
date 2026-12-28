use super::*;
use phoecord_catalog::catalog::sha256_hex;
use phoecord_catalog::index::Entry;
use phoecord_catalog::sources::CatalogSource;
use std::collections::HashMap;
use std::io::Read;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const TOML: &str = "id = \"hello_wasm\"\nname = \"Hello\"\nversion = \"1.0.0\"\napi = 1\nevents = [\"dispatch:MESSAGE_CREATE\"]\nrights = [\"notify\", \"rest\"]\nfetch = [\"api.example.com\"]\n";

fn staged(t: &Path) -> (Store, Candidate) {
    let dir = t.join("pkg");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("plugin.toml"), TOML).unwrap();
    std::fs::write(dir.join("plugin.wasm"), b"x").unwrap();
    let s = Store::new(&t.join("data"), &t.join("config.toml"));
    let c = s.stage_path(&dir, &|_: &Path| Ok(())).unwrap();
    (s, c)
}

fn by(author: &str) -> Shown {
    Shown {
        author: author.into(),
        ..Shown::default()
    }
}

fn paths(t: &Path) -> Paths {
    Paths {
        config: t.join("config.toml"),
        data: t.join("data"),
    }
}

#[test]
fn the_rights_are_shown_in_both_languages() {
    let t = tempfile::tempdir().unwrap();
    let (_s, c) = staged(t.path());
    let en = describe(&Localizer::new("en"), &c, &by("Aigerim")).join("\n");
    assert!(en.contains("Hello 1.0.0 by Aigerim asks for"), "{en}");
    assert!(en.contains("(notify)") && en.contains("(rest)"), "{en}");
    assert!(en.contains("api.example.com") && en.contains("MESSAGE_CREATE"));
    let ru = describe(&Localizer::new("ru"), &c, &by("Aigerim")).join("\n");
    assert!(ru.contains("автор Aigerim"), "{ru}");
    assert_ne!(en, ru);
}

#[test]
fn the_prompt_says_whether_the_team_read_the_code() {
    let t = tempfile::tempdir().unwrap();
    let (_s, mut c) = staged(t.path());
    let l = Localizer::new("en");
    let text = |c: &Candidate, shown: &Shown| describe(&l, c, shown).join("\n");
    let (checked, warning) = (l.t("gui-catalog-checked"), l.t("gui-catalog-warning"));
    let mut mark = Mark {
        version: "1.0.0".into(),
        sha256: String::new(),
        source: None,
        checked: true,
    };
    c.from_catalog = Some(mark.clone());
    let out = text(&c, &by("A"));
    assert!(out.contains(&checked) && !out.contains(&warning), "{out}");

    mark.checked = false;
    c.from_catalog = Some(mark.clone());
    let out = text(&c, &by("A"));
    assert!(out.contains(&warning), "{out}");
    assert!(out.contains(&l.t("gui-catalog-unchecked")), "{out}");

    mark.source = Some("https://a.example/p.json".into());
    c.from_catalog = Some(mark);
    let shown = Shown {
        source: Some("Mine".into()),
        ..by("A\u{1b}[2J")
    };
    let out = text(&c, &shown);
    assert!(out.contains(&warning) && out.contains("Mine"), "{out}");
    assert!(!out.contains(&checked) && !out.contains('\u{1b}'), "{out}");
}

#[test]
fn without_yes_and_without_a_terminal_nothing_is_installed() {
    let t = tempfile::tempdir().unwrap();
    let (s, c) = staged(t.path());
    let l = Localizer::new("en");
    // Test runs have no terminal on stdin.
    assert!(finish(&l, &s, c, &by("A"), false).is_err());
    assert!(s.list().is_empty());
    assert!(!s.staging.exists());
}

#[test]
fn yes_installs_and_remove_takes_it_away() {
    let t = tempfile::tempdir().unwrap();
    let (s, c) = staged(t.path());
    let l = Localizer::new("en");
    finish(&l, &s, c, &by("A"), true).unwrap();
    assert_eq!(s.list().len(), 1);
    remove(&paths(t.path()), &l, "hello_wasm").unwrap();
    assert!(s.list().is_empty());
    assert!(remove(&paths(t.path()), &l, "hello_wasm").is_err());
}

#[test]
fn is_yes_accepts_indonesian() {
    assert!(is_yes("ya"));
    assert!(is_yes("Ya\n"));
    assert!(is_yes("y"));
    assert!(!is_yes("tidak"));
}

/// The test build has no JavaScript engine to load a package with.
fn ok(_: &Path) -> std::result::Result<(), String> {
    Ok(())
}

/// A local HTTP server that answers every path it was given a body for.
struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let r = routes.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("/");
                let body = r.lock().unwrap().get(path).cloned();
                let status = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let body = body.unwrap_or_default();
                let _ = write!(
                    s,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(&body);
            }
        });
        Server { base, routes }
    }

    /// Put `hello_wasm` in `version` in the list at `path`, asking for `rights`.
    fn publish(&self, path: &str, version: &str, rights: &str) {
        let js = format!("/** @name Hello @id hello_wasm @version {version} @rights {rights} */");
        let file = format!("{path}-{version}.js");
        let index = Index {
            schema_ref: None,
            name: None,
            schema: 1,
            plugins: vec![Entry {
                id: "hello_wasm".into(),
                name: "Hello".into(),
                author: "A".into(),
                description: "Hi".into(),
                version: version.into(),
                download: format!("{}{file}", self.base),
                sha256: sha256_hex(js.as_bytes()),
                rights: ["notify", "rest"].map(String::from).to_vec(),
                checked: false,
                repo: None,
            }],
        };
        let mut routes = self.routes.lock().unwrap();
        routes.insert(file, js.into_bytes());
        routes.insert(path.into(), serde_json::to_vec(&index).unwrap());
    }
}

#[test]
fn update_installs_the_quiet_ones_and_needs_a_yes_for_new_rights() {
    let server = Server::start();
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    let l = Localizer::new("en");
    let link = format!("{}/a.json", server.base);
    source_add(&p, &l, &link, Some("Mine")).unwrap();
    let sources = user_sources(&p, &l).unwrap();
    // The official list is left out: it is on the network.
    let lists = || sources::load_all(vec![Origin::Custom(sources[0].clone())]);
    let version = || {
        store(&p).list()[0]
            .manifest
            .clone()
            .unwrap()
            .manifest
            .version
    };

    server.publish("/a.json", "1.0.0", "notify");
    let s = store(&p);
    let index = sources::fetch(&Origin::Custom(sources[0].clone())).unwrap();
    let c = catalog::stage_entry(&s, &index.plugins[0], Some(&link), &ok).unwrap();
    s.commit(&c).unwrap();

    server.publish("/a.json", "1.1.0", "notify");
    update_from(&p, &l, &sources, &lists(), &ok, None, false).unwrap();
    assert_eq!(version(), "1.1.0");

    server.publish("/a.json", "1.2.0", "notify, rest");
    assert!(update_from(&p, &l, &sources, &lists(), &ok, None, false).is_err());
    assert_eq!(version(), "1.1.0", "no terminal and no --yes");
    update_from(&p, &l, &sources, &lists(), &ok, None, true).unwrap();
    assert_eq!(version(), "1.2.0");

    source_remove(&p, &l, "mine").unwrap();
    assert_eq!(store(&p).list().len(), 1);
    assert!(
        user_sources(&p, &l).unwrap().is_empty()
            && sources::orphans(&[], &store(&p).list()).len() == 1
    );
}

#[test]
fn an_id_in_two_lists_or_only_outside_an_unreachable_official_one_needs_source() {
    let index = |id: &str| Index {
        schema_ref: None,
        name: None,
        schema: 1,
        plugins: vec![Entry {
            id: id.into(),
            name: "N".into(),
            author: "A".into(),
            description: "D".into(),
            version: "1.0.0".into(),
            download: "https://example.com/p.zip".into(),
            sha256: "a".repeat(64),
            rights: vec![],
            checked: false,
            repo: None,
        }],
    };
    let mine = Origin::Custom(CatalogSource {
        link: "https://a.example/p.json".into(),
        name: Some("Mine".into()),
    });
    let l = Localizer::new("en");
    let list = |origin: &Origin, index: Result<Index, Error>| Loaded {
        origin: origin.clone(),
        index,
    };
    let both = [
        list(&Origin::Official, Ok(index("p1"))),
        list(&mine, Ok(index("p1"))),
    ];
    let why = pick(&l, &both, "p1", false).unwrap_err().to_string();
    assert!(why.contains("--source") && why.contains("Mine"), "{why}");
    assert!(pick(&l, &both, "p2", false).is_err());

    let down = [
        list(&Origin::Official, Err(Error::Download("down".into()))),
        list(&mine, Ok(index("p1"))),
    ];
    assert!(pick(&l, &down, "p1", false).is_err());
    assert_eq!(pick(&l, &down[1..], "p1", true).unwrap().origin, mine);
}
