//! FontLoader's active cached font packs on the proxy transport: the proxy downloads and caches
//! font files, then pushes metadata (`fonts.push`) over a `fonts.sub` connection so the loader
//! validates the files on disk and hands them to `element_rules::fonts`.

use crate::ipc::{self, Msg, WireFontPack};
use phoecord_transport::fonts::{
    MAX_FONT_BYTES, MAX_FONT_FILES, families_in, sanitize_filename, sanitize_slug,
};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

#[cfg(native_hooks)]
const RECONNECT: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(native_hooks)]
const RECONNECT_MAX: std::time::Duration = std::time::Duration::from_secs(30);

fn is_symlink_or_reparse(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            meta.is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        }
        #[cfg(not(windows))]
        {
            meta.is_symlink()
        }
    })
}

fn validate_slot(
    wire: Option<WireFontPack>,
    cache_dir: &Path,
) -> Result<Option<(String, Vec<PathBuf>)>, String> {
    let Some(wire) = wire else {
        return Ok(None);
    };
    let family = wire.family.trim();
    if family.is_empty() {
        return Err("font pack has empty family".into());
    }
    let slug = sanitize_slug(&wire.slug)?;
    if wire.files.is_empty() || wire.files.len() > MAX_FONT_FILES {
        return Err(format!(
            "font pack {slug:?} has invalid file count {}",
            wire.files.len()
        ));
    }
    let canon_root = std::fs::canonicalize(cache_dir)
        .map_err(|e| format!("font cache root {}: {e}", cache_dir.display()))?;
    // Check only entries inside `cache_dir`; system temp roots like `/var` on macOS may be symlinks.
    let dir_candidate = cache_dir.join(&slug);
    if is_symlink_or_reparse(&dir_candidate) {
        return Err(format!("font cache dir {slug:?} must not be a symlink"));
    }
    let canon_dir = std::fs::canonicalize(&dir_candidate)
        .map_err(|e| format!("font cache dir {slug:?}: {e}"))?;
    if !canon_dir.starts_with(&canon_root)
        || canon_dir != canon_root.join(&slug)
        || !canon_dir.is_dir()
    {
        return Err(format!("font cache dir {slug:?} escapes cache root"));
    }

    let expected = family.to_lowercase();
    let mut canonical_family: Option<String> = None;
    let mut paths = Vec::with_capacity(wire.files.len());
    for raw_name in &wire.files {
        let name = sanitize_filename(raw_name)?;
        let file_candidate = canon_dir.join(&name);
        if is_symlink_or_reparse(&file_candidate) {
            return Err(format!("font file {name:?} must not be a symlink"));
        }
        let canon_file = std::fs::canonicalize(&file_candidate)
            .map_err(|e| format!("font file {name:?}: {e}"))?;
        if !canon_file.starts_with(&canon_dir)
            || canon_file == canon_dir
            || canon_file != file_candidate
            || !canon_file.is_file()
        {
            return Err(format!("font file {name:?} escapes cache directory"));
        }
        let len = std::fs::metadata(&canon_file)
            .map_err(|e| format!("font file {name:?}: {e}"))?
            .len();
        if len > MAX_FONT_BYTES as u64 {
            return Err(format!("font file {name:?} exceeds {MAX_FONT_BYTES} bytes"));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(&canon_file)
            .map_err(|e| format!("font file {name:?}: {e}"))?
            .take((MAX_FONT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("font file {name:?}: {e}"))?;
        if bytes.len() > MAX_FONT_BYTES {
            return Err(format!("font file {name:?} exceeds {MAX_FONT_BYTES} bytes"));
        }
        match families_in(&bytes).as_slice() {
            [only] if only.to_lowercase() == expected => {
                if canonical_family.is_none() {
                    canonical_family = Some(only.clone());
                }
            }
            [only] => {
                return Err(format!(
                    "font file {name:?} holds family {only:?}, not {family:?}"
                ));
            }
            [] => {
                return Err(format!(
                    "font file {name:?} has no readable SFNT family name"
                ));
            }
            many => {
                return Err(format!(
                    "font file {name:?} holds multiple SFNT families: {}",
                    many.join(", ")
                ));
            }
        }
        paths.push(canon_file);
    }
    Ok(Some((
        canonical_family.expect("non-empty files validated above"),
        paths,
    )))
}

/// Reads `fonts.push` lines from `r` until the connection ends, invoking `apply` only when the
/// generation changes and both slots pass cache and SFNT validation. The generation is marked
/// seen only after `apply` succeeds, so a failed one is retried by the next push. Does not
/// clear on disconnect.
pub fn read_pushes<R: BufRead>(
    r: &mut R,
    cache_dir: &Path,
    mut apply: impl FnMut(
        Option<(String, Vec<PathBuf>)>,
        Option<(String, Vec<PathBuf>)>,
    ) -> Result<(), String>,
) -> String {
    let mut seen_generation: Option<u64> = None;
    let mut rejected_generation: Option<u64> = None;
    let mut ever_set = false;
    loop {
        match ipc::read_line(r) {
            Err(e) => return format!("read failed: {e}"),
            Ok(Err(e)) => return format!("bad line: {e}"),
            Ok(Ok(ipc::Read1::Eof)) => return "closed".into(),
            Ok(Ok(ipc::Read1::Line(l))) => match ipc::decode_line(&l) {
                Ok(Msg::FontsPush {
                    generation,
                    main,
                    mono,
                }) => {
                    if seen_generation == Some(generation) {
                        continue;
                    }
                    // An empty push before any override was ever set is a no-op:
                    // no sync, no redraw. After an override existed, an empty
                    // push must still clear it.
                    if !ever_set && main.is_none() && mono.is_none() {
                        seen_generation = Some(generation);
                        continue;
                    }
                    let validated = validate_slot(main, cache_dir)
                        .and_then(|m| validate_slot(mono, cache_dir).map(|o| (m, o)));
                    match validated {
                        Ok((main, mono)) => {
                            let had_override = main.is_some() || mono.is_some();
                            match apply(main, mono) {
                                Ok(()) => {
                                    seen_generation = Some(generation);
                                    rejected_generation = None;
                                    if had_override {
                                        ever_set = true;
                                    }
                                }
                                Err(why) => {
                                    // Not seen: a later push retries. Log once per generation.
                                    if rejected_generation != Some(generation) {
                                        crate::log::Logger::from_env().log(&format!(
                                            "fonts feed: could not apply generation {generation} ({why})"
                                        ));
                                        rejected_generation = Some(generation);
                                    }
                                }
                            }
                        }
                        Err(why) => {
                            // Keep `seen_generation` unchanged so a later fixed push can apply,
                            // but log each refused generation once to avoid keep-alive spam.
                            if rejected_generation != Some(generation) {
                                crate::log::Logger::from_env().log(&format!(
                                    "fonts feed: refused generation {generation} ({why})"
                                ));
                                rejected_generation = Some(generation);
                            }
                        }
                    }
                }
                Ok(_) => return "not a fonts.push".into(),
                Err(e) => return format!("bad line: {e}"),
            },
        }
    }
}

#[cfg(native_hooks)]
fn is_in_process() -> bool {
    crate::worker::in_process().is_some()
        || crate::choice::Launched::from_env()
            .is_some_and(|l| l.mode == crate::choice::Mode::InProcess)
}

#[cfg(native_hooks)]
fn subscribe_forever() {
    use std::io::{BufReader, Write};
    let cache_dir =
        phoecord_transport::fonts::cache_root(&phoecord_transport::config::Paths::resolve().data);
    let mut pause = RECONNECT;
    let mut said = false;
    loop {
        let began = std::time::Instant::now();
        let Ok(name) = crate::pipe::current_pipe_name() else {
            return;
        };
        if is_in_process() {
            return;
        }
        if !plugin_enabled() {
            // Off: stay subscribed but inert; re-check on the next reconnect.
            std::thread::sleep(pause);
            pause = (pause * 2).min(RECONNECT_MAX);
            continue;
        }
        if let Ok(mut f) = crate::pipe::connect_waiting(&name)
            && let Ok(line) = ipc::encode_line(&Msg::FontsSub)
            && f.write_all(&line).and_then(|()| f.flush()).is_ok()
        {
            let why = read_pushes(&mut BufReader::new(f), &cache_dir, |main, mono| {
                let log = crate::log::Logger::from_env();
                if let Some(why) = super::element_rules::unusable() {
                    return Err(format!("element rules unavailable ({why})"));
                }
                super::element_rules::fonts::set_override(
                    main.as_ref().map(|(f, p)| (f.as_str(), p.as_slice())),
                    mono.as_ref().map(|(f, p)| (f.as_str(), p.as_slice())),
                    &log,
                )?;
                super::element_rules::sync_fonts(&log);
                Ok(())
            });
            if !said || began.elapsed() > RECONNECT_MAX {
                crate::log::Logger::from_env()
                    .log(&format!("fonts feed: proxy subscription ended ({why})"));
                said = true;
            }
            if began.elapsed() > RECONNECT_MAX {
                pause = RECONNECT;
            }
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(RECONNECT_MAX);
    }
}

/// Whether FontLoader is on in the live config. A file that cannot be read is
/// treated as off, so a broken config does not start the feed.
#[cfg(native_hooks)]
fn plugin_enabled() -> bool {
    phoecord_transport::config::Config::load(&phoecord_transport::config::Paths::resolve().config)
        .is_ok_and(|cfg| cfg.is_enabled(phoecord_transport::fonts::FONT_PLUGIN_ID))
}

/// Starts the proxy font subscription thread once per process; no-op in in-process
/// mode or while FontLoader is off. Idempotent: repeated calls (enable twice, or
/// enable→disable→enable) spawn nothing new, because `STARTED` is a `OnceLock`.
/// Disable leaves the thread running but inert: `subscribe_forever` re-checks
/// `plugin_enabled` before subscribing, so a push while off is not applied.
#[cfg(native_hooks)]
pub fn start() {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if is_in_process() || !plugin_enabled() {
        return;
    }
    STARTED.get_or_init(|| {
        if let Err(e) = std::thread::Builder::new()
            .name("phoecord-fonts-sub".into())
            .spawn(subscribe_forever)
        {
            crate::log::Logger::from_env()
                .log(&format!("fonts feed: proxy subscription not started ({e})"));
        }
    });
}

/// Starts the feed if FontLoader is on now (called from the enable transition);
/// a no-op when it is off or already started.
#[cfg(native_hooks)]
pub fn start_if_enabled() {
    start();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sfnt_with_family(family: &str) -> Vec<u8> {
        let text: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut table = Vec::new();
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&1u16.to_be_bytes());
        table.extend_from_slice(&18u16.to_be_bytes());
        for field in [3u16, 1, 0x409, 1, u16::try_from(text.len()).unwrap(), 0] {
            table.extend_from_slice(&field.to_be_bytes());
        }
        table.extend_from_slice(&text);

        let mut font = Vec::new();
        font.extend_from_slice(&[0, 1, 0, 0]);
        font.extend_from_slice(&1u16.to_be_bytes());
        font.extend_from_slice(&[0; 6]);
        font.extend_from_slice(b"name");
        font.extend_from_slice(&0u32.to_be_bytes());
        font.extend_from_slice(&28u32.to_be_bytes());
        font.extend_from_slice(&(table.len() as u32).to_be_bytes());
        font.extend_from_slice(&table);
        font
    }

    fn write_pack_file(root: &Path, slug: &str, name: &str, family: &str) -> PathBuf {
        let dir = root.join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, sfnt_with_family(family)).unwrap();
        std::fs::canonicalize(path).unwrap()
    }

    fn push_line(
        generation: u64,
        main: Option<WireFontPack>,
        mono: Option<WireFontPack>,
    ) -> Vec<u8> {
        ipc::encode_line(&Msg::FontsPush {
            generation,
            main,
            mono,
        })
        .unwrap()
    }

    #[test]
    fn pushes_apply_only_on_generation_change_and_preserve_last_font_on_eof() {
        let dir = tempfile::tempdir().unwrap();
        let inter_path = write_pack_file(dir.path(), "inter-v1", "Inter-400.ttf", "Inter");
        let mono_path =
            write_pack_file(dir.path(), "mono-v1", "JetBrains-400.ttf", "JetBrains Mono");
        let inter = WireFontPack {
            family: "Inter".into(),
            slug: "inter-v1".into(),
            files: vec!["Inter-400.ttf".into()],
        };
        let mono = WireFontPack {
            family: "JetBrains Mono".into(),
            slug: "mono-v1".into(),
            files: vec!["JetBrains-400.ttf".into()],
        };

        let bytes = [
            push_line(1, Some(inter.clone()), None),
            push_line(1, Some(inter.clone()), None),
            push_line(2, Some(inter.clone()), Some(mono.clone())),
            push_line(2, Some(inter), Some(mono)),
        ]
        .concat();
        let mut applied = Vec::new();
        let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |m, o| {
            applied.push((m, o));
            Ok(())
        });
        assert_eq!(why, "closed");
        assert_eq!(applied.len(), 2);
        assert_eq!(
            applied[0],
            (Some(("Inter".into(), vec![inter_path.clone()])), None)
        );
        assert_eq!(
            applied[1],
            (
                Some(("Inter".into(), vec![inter_path])),
                Some(("JetBrains Mono".into(), vec![mono_path])),
            )
        );
    }

    #[test]
    fn empty_push_before_any_override_does_not_apply() {
        let dir = tempfile::tempdir().unwrap();
        let mut applied = 0;
        let bytes = [push_line(1, None, None), push_line(2, None, None)].concat();
        let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |_, _| {
            applied += 1;
            Ok(())
        });
        assert_eq!(why, "closed");
        assert_eq!(applied, 0);
    }

    #[test]
    fn empty_push_after_an_override_clears_it() {
        let dir = tempfile::tempdir().unwrap();
        let inter_path = write_pack_file(dir.path(), "inter-v1", "Inter-400.ttf", "Inter");
        let inter = WireFontPack {
            family: "Inter".into(),
            slug: "inter-v1".into(),
            files: vec!["Inter-400.ttf".into()],
        };
        let bytes = [push_line(1, Some(inter), None), push_line(2, None, None)].concat();
        let mut applied = Vec::new();
        let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |m, o| {
            applied.push((m, o));
            Ok(())
        });
        assert_eq!(why, "closed");
        assert_eq!(
            applied,
            vec![
                (Some(("Inter".into(), vec![inter_path])), None),
                (None, None),
            ]
        );
    }

    #[test]
    fn push_rejects_traversal_slug_or_filename_and_woff2() {
        let dir = tempfile::tempdir().unwrap();
        let valid_path = write_pack_file(dir.path(), "valid-v1", "Inter-400.ttf", "Inter");
        std::fs::write(
            dir.path().join("valid-v1").join("bad.woff2"),
            sfnt_with_family("Inter"),
        )
        .unwrap();
        let bad_cases = [
            WireFontPack {
                family: "Inter".into(),
                slug: "../x".into(),
                files: vec!["Inter-400.ttf".into()],
            },
            WireFontPack {
                family: "Inter".into(),
                slug: "valid-v1".into(),
                files: vec!["a/b.ttf".into()],
            },
            WireFontPack {
                family: "Inter".into(),
                slug: "valid-v1".into(),
                files: vec!["x.woff2".into()],
            },
            WireFontPack {
                family: "Inter".into(),
                slug: "valid-v1".into(),
                files: vec!["bad.woff2".into()],
            },
        ];
        for (idx, bad) in bad_cases.into_iter().enumerate() {
            let mut applied = 0;
            let bytes = push_line(idx as u64 + 1, Some(bad), None);
            let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |_, _| {
                applied += 1;
                Ok(())
            });
            assert_eq!(why, "closed");
            assert_eq!(applied, 0, "bad case {idx} should not apply");
        }

        // A valid main slot paired with an invalid mono slot must reject the entire push.
        let valid = WireFontPack {
            family: "Inter".into(),
            slug: "valid-v1".into(),
            files: vec!["Inter-400.ttf".into()],
        };
        let invalid_mono = WireFontPack {
            family: "Inter".into(),
            slug: "valid-v1".into(),
            files: vec!["bad.woff2".into()],
        };
        let bytes = [
            push_line(1, Some(valid.clone()), None),
            push_line(2, Some(valid), Some(invalid_mono)),
        ]
        .concat();
        let mut applied = Vec::new();
        let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |m, o| {
            applied.push((m, o));
            Ok(())
        });
        assert_eq!(why, "closed");
        assert_eq!(
            applied,
            vec![(Some(("Inter".into(), vec![valid_path])), None)]
        );
    }

    #[test]
    fn push_rejects_pack_whose_sfnt_family_disagrees_with_wire_family() {
        let dir = tempfile::tempdir().unwrap();
        let inter_path = write_pack_file(dir.path(), "inter-v1", "Inter-400.ttf", "Inter");
        let wrong_family = WireFontPack {
            family: "Roboto".into(),
            slug: "inter-v1".into(),
            files: vec!["Inter-400.ttf".into()],
        };
        let matching_ci = WireFontPack {
            family: "inter".into(),
            slug: "inter-v1".into(),
            files: vec!["Inter-400.ttf".into()],
        };

        let bytes = [
            push_line(1, Some(wrong_family), None),
            push_line(2, Some(matching_ci), None),
        ]
        .concat();
        let mut applied = Vec::new();
        let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |m, o| {
            applied.push((m, o));
            Ok(())
        });
        assert_eq!(why, "closed");
        assert_eq!(
            applied,
            vec![(Some(("Inter".into(), vec![inter_path])), None)]
        );
    }

    #[test]
    fn a_failed_apply_leaves_the_generation_unseen_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        let inter_path = write_pack_file(dir.path(), "inter-v1", "Inter-400.ttf", "Inter");
        let inter = WireFontPack {
            family: "Inter".into(),
            slug: "inter-v1".into(),
            files: vec!["Inter-400.ttf".into()],
        };
        // First push fails to apply; the same generation pushed again must retry.
        let mut attempts = 0;
        let bytes = [
            push_line(1, Some(inter.clone()), None),
            push_line(1, Some(inter), None),
        ]
        .concat();
        let mut applied = Vec::new();
        let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |m, o| {
            attempts += 1;
            if attempts == 1 {
                return Err("element rules unavailable (skipped)".into());
            }
            applied.push((m, o));
            Ok(())
        });
        assert_eq!(why, "closed");
        assert_eq!(attempts, 2);
        assert_eq!(
            applied,
            vec![(Some(("Inter".into(), vec![inter_path])), None)]
        );
    }

    #[test]
    fn non_fonts_push_message_ends_connection() {
        let dir = tempfile::tempdir().unwrap();
        let line = ipc::encode_line(&Msg::FontsSub).unwrap();
        let mut applied = 0;
        let why = read_pushes(&mut Cursor::new(line), dir.path(), |_, _| {
            applied += 1;
            Ok(())
        });
        assert_eq!(why, "not a fonts.push");
        assert_eq!(applied, 0);
    }

    #[test]
    fn push_rejects_symlinks_and_junctions() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("real-v1");
        std::fs::create_dir_all(&real_dir).unwrap();
        let real_file = real_dir.join("Inter-400.ttf");
        std::fs::write(&real_file, sfnt_with_family("Inter")).unwrap();

        let alias_dir = dir.path().join("alias-v1");
        #[cfg(unix)]
        let dir_redirect_created = true;
        #[cfg(windows)]
        let mut dir_redirect_created = false;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&real_dir, &alias_dir).unwrap();
        }
        #[cfg(windows)]
        {
            match std::os::windows::fs::symlink_dir(&real_dir, &alias_dir) {
                Ok(()) => dir_redirect_created = true,
                Err(err) if err.raw_os_error() == Some(1314) => {
                    if std::process::Command::new("cmd")
                        .args([
                            "/C",
                            "mklink",
                            "/J",
                            alias_dir.to_str().unwrap(),
                            real_dir.to_str().unwrap(),
                        ])
                        .status()
                        .is_ok_and(|status| status.success())
                    {
                        dir_redirect_created = true;
                    }
                }
                Err(err) => panic!("unexpected symlink_dir error: {err}"),
            }
        }
        if dir_redirect_created {
            let mut applied = 0;
            let bytes = push_line(
                1,
                Some(WireFontPack {
                    family: "Inter".into(),
                    slug: "alias-v1".into(),
                    files: vec!["Inter-400.ttf".into()],
                }),
                None,
            );
            let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |_, _| {
                applied += 1;
                Ok(())
            });
            assert_eq!(why, "closed");
            assert_eq!(applied, 0);
            let _ = std::fs::remove_dir(&alias_dir);
        }

        let alias_file = real_dir.join("Alias-400.ttf");
        #[cfg(unix)]
        let file_symlink_created = true;
        #[cfg(windows)]
        let mut file_symlink_created = false;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&real_file, &alias_file).unwrap();
        }
        #[cfg(windows)]
        {
            match std::os::windows::fs::symlink_file(&real_file, &alias_file) {
                Ok(()) => file_symlink_created = true,
                Err(err) if err.raw_os_error() == Some(1314) => {}
                Err(err) => panic!("unexpected symlink_file error: {err}"),
            }
        }
        if file_symlink_created {
            let mut applied = 0;
            let bytes = push_line(
                1,
                Some(WireFontPack {
                    family: "Inter".into(),
                    slug: "real-v1".into(),
                    files: vec!["Alias-400.ttf".into()],
                }),
                None,
            );
            let why = read_pushes(&mut Cursor::new(bytes), dir.path(), |_, _| {
                applied += 1;
                Ok(())
            });
            assert_eq!(why, "closed");
            assert_eq!(applied, 0);
            let _ = std::fs::remove_file(&alias_file);
        }
    }
}
