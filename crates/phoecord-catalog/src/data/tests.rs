use super::*;
use crate::catalog::sha256_hex;
use crate::catalog::tests::Fixture;
use crate::signed::tests::{public, sign};
use std::io::Write as _;

const APP: &str = "1.6.25";

/// A WASM package of the frozen example component, under a built-in plugin's id.
fn hotfix_zip(version: &str) -> Vec<u8> {
    const WASM: &[u8] =
        include_bytes!("../../../phoecord-plugin-runtime/tests/fixtures/hello_plugin-1.6.3.wasm");
    let toml = format!(
        "id = \"clear_urls\"\nname = \"ClearURLs hotfix\"\nversion = \"{version}\"\ndescription = \"d\"\napi = 1\n"
    );
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in [("plugin.toml", toml.as_bytes()), ("plugin.wasm", WASM)] {
        w.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(body).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Serve a bundle of `files` (`(json of the item's own keys, bytes)`) signed by `seed`.
fn publish(fx: &Fixture, seed: u8, serial: u64, files: &[(&str, &[u8])], hot: Option<&[u8]>) {
    let mut items = Vec::new();
    for (n, (keys, body)) in files.iter().enumerate() {
        fx.serve(&format!("/f{n}"), body.to_vec());
        items.push(format!(
            "{{{keys},\"path\":\"f{n}\",\"sha256\":\"{}\"}}",
            sha256_hex(body)
        ));
    }
    let hotfixes = hot.map_or_else(String::new, |zip| {
        fx.serve("/hot.zip", zip.to_vec());
        format!(
            "{{\"id\":\"clear_urls\",\"version\":\"99.0.0\",\"path\":\"hot.zip\",\"sha256\":\"{}\",\"max_app\":\"{APP}\"}}",
            sha256_hex(zip)
        )
    });
    let manifest = format!(
        "{{\"schema\":1,\"serial\":{serial},\"files\":[{}],\"hotfixes\":[{hotfixes}]}}",
        items.join(",")
    );
    let sig = sign(
        seed,
        manifest.as_bytes(),
        &format!("phoecord-data {serial}"),
    );
    fx.serve("/data.json", manifest.into_bytes());
    fx.serve("/data.json.minisig", sig);
}

fn bundles(data: &Path, app: &str) -> Bundles {
    Bundles::with(data, vec![public(1)], app)
}

const LIST: &str = "\"kind\":\"list\",\"name\":\"test_list\"";
const STRINGS: &str = "\"kind\":\"strings\",\"name\":\"clear_urls\",\"lang\":\"en\"";
const TABLE: &str = "\"kind\":\"signatures\",\"max_app\":\"1.6.25\"";

/// The lists and the app strings are of the whole process: one test reads and writes them.
#[test]
fn a_signed_bundle_is_synced_checked_again_and_put_into_effect() {
    let fx = Fixture::start();
    let tmp = tempfile::tempdir().unwrap();
    let (data, sigs) = (tmp.path().join("data"), tmp.path().join("signatures"));
    let b = bundles(&data, APP);
    let url = fx.url("/data.json");
    let files: &[(&str, &[u8])] = &[
        (LIST, b"one\n"),
        (STRINGS, b"hello = Hi"),
        (TABLE, b"# table"),
    ];
    publish(&fx, 1, 5, files, None);
    assert_eq!(b.sync(&url), Ok(Some(5)));
    assert_eq!(b.sync(&url), Ok(None), "the same serial");

    let active = b.activate(Some(&sigs), true);
    assert_eq!(active.serial, 5);
    assert_eq!(
        phoecord_core::plugin_data::get("test_list")
            .unwrap()
            .as_ref(),
        "one\n"
    );
    assert_eq!(active.plugin_strings.len(), 1);
    let table = sigs.join(format!("{SIGNATURES_PREFIX}{APP}.toml"));
    assert_eq!(std::fs::read_to_string(&table).unwrap(), "# table");

    // Switched off: nothing of a bundle stays.
    b.activate(Some(&sigs), false);
    assert_eq!(phoecord_core::plugin_data::get("test_list"), None);
    assert!(!table.exists());

    // An older serial is never taken, and another key's bundle never.
    publish(&fx, 1, 4, &[(LIST, b"old")], None);
    assert_eq!(b.sync(&url), Ok(None));
    publish(&fx, 2, 9, &[(LIST, b"evil")], None);
    assert!(b.sync(&url).is_err());

    // A file that changed on disk is left out, and so is a table of another release.
    let blob = data.join("signed/current/files").join(sha256_hex(b"one\n"));
    std::fs::write(blob, "tampered").unwrap();
    let active = bundles(&data, "1.6.26").activate(Some(&sigs), true);
    assert_eq!(phoecord_core::plugin_data::get("test_list"), None);
    assert!(active.log.iter().any(|l| l.contains("missing or changed")));
    assert!(
        !sigs
            .join(format!("{SIGNATURES_PREFIX}1.6.26.toml"))
            .exists()
    );

    // A manifest that changed on disk turns the whole bundle off.
    let manifest = data.join("signed/current/data.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("\"serial\":5", "\"serial\":6")).unwrap();
    let active = b.activate(Some(&sigs), true);
    assert_eq!(active.serial, 0);
    assert!(!table.exists());
}

#[test]
fn a_download_that_is_not_the_signed_one_is_refused() {
    let fx = Fixture::start();
    let tmp = tempfile::tempdir().unwrap();
    publish(&fx, 1, 1, &[(LIST, b"one")], None);
    fx.serve("/f0", b"other".to_vec());
    let b = bundles(tmp.path(), APP);
    assert_eq!(b.sync(&fx.url("/data.json")), Err(Error::HashMismatch));
    assert!(!tmp.path().join("signed/current").exists());
}

#[test]
fn a_manifest_must_be_tidy() {
    let item = |keys: &str| format!("{{\"schema\":1,\"serial\":1,\"files\":[{{{keys}}}]}}");
    let sha = "0".repeat(64);
    let ok = item(&format!("\"path\":\"a/b.txt\",\"sha256\":\"{sha}\""));
    assert!(Manifest::parse(ok.as_bytes()).is_ok());
    for path in ["../x", "/x", "https://x/y", "a//b", ".hidden"] {
        let bad = item(&format!("\"path\":\"{path}\",\"sha256\":\"{sha}\""));
        assert!(Manifest::parse(bad.as_bytes()).is_err(), "{path}");
    }
    let open = item(&format!(
        "\"kind\":\"signatures\",\"path\":\"s\",\"sha256\":\"{sha}\""
    ));
    assert!(Manifest::parse(open.as_bytes()).is_err());
}

#[test]
fn a_newer_hotfix_replaces_its_builtin_and_the_builtin_is_the_fallback() {
    let fx = Fixture::start();
    let tmp = tempfile::tempdir().unwrap();
    let b = bundles(tmp.path(), APP);
    let version_of = |plugins: &[Box<dyn Plugin>]| {
        plugins
            .iter()
            .find(|p| p.manifest().id == "clear_urls")
            .map(|p| p.manifest().version.clone())
            .unwrap()
    };
    let built_in = version_of(&phoecord_plugins::builtin());

    publish(&fx, 1, 1, &[], Some(&hotfix_zip("99.0.0")));
    assert_eq!(b.sync(&fx.url("/data.json")), Ok(Some(1)));
    let mut active = b.activate(None, true);
    let plugins = active.replace_builtins(tmp.path(), phoecord_plugins::builtin());
    assert_eq!(version_of(&plugins), "99.0.0", "{:?}", active.log);
    assert_eq!(plugins.len(), phoecord_plugins::builtin().len());

    // For a later PhoeCord the hotfix no longer applies.
    let mut later = bundles(tmp.path(), "1.6.26").activate(None, true);
    let plugins = later.replace_builtins(tmp.path(), phoecord_plugins::builtin());
    assert_eq!(version_of(&plugins), built_in);

    // A package that does not load leaves the built-in running.
    publish(&fx, 1, 2, &[], Some(b"not a zip"));
    assert_eq!(b.sync(&fx.url("/data.json")), Ok(Some(2)));
    let mut active = b.activate(None, true);
    let plugins = active.replace_builtins(tmp.path(), phoecord_plugins::builtin());
    assert_eq!(version_of(&plugins), built_in);
    assert!(active.log.iter().any(|l| l.contains("not loaded")));
}
