//! Shared font pack validation, SFNT family reader, disk cache, and [`FontSink`] boundary.

use phoecord_core::{FontFile, FontPack, FontUpdate};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FONT_PLUGIN_ID: &str = "font_loader";
pub const MAX_FONT_FILES: usize = 16;
pub const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;

/// Cache directory for downloaded font packs beneath `data_dir`.
pub fn cache_root(data_dir: &Path) -> PathBuf {
    data_dir.join("plugins").join(FONT_PLUGIN_ID).join("fonts")
}

/// Family name for each SFNT face, preferring typographic family (ID 16) over ID 1 and English.
/// Reads up to 256 faces in a `ttcf` collection; malformed data yields an empty list.
/// A single-face file must start with a known SFNT scaler tag, so arbitrary bytes
/// carrying a fake `name` table are rejected before Discord ever sees them.
pub fn families_in(file: &[u8]) -> Vec<String> {
    const SFNT_SCALER_TAGS: [&[u8]; 4] = [b"\x00\x01\x00\x00", b"OTTO", b"true", b"typ1"];
    if !file.starts_with(b"ttcf") && !SFNT_SCALER_TAGS.iter().any(|tag| file.starts_with(tag)) {
        return Vec::new();
    }
    const FACES: usize = 256;
    let word = |at: usize| {
        Some(u16::from_be_bytes(
            file.get(at..at.checked_add(2)?)?.try_into().ok()?,
        ))
    };
    let long = |at: usize| {
        Some(u32::from_be_bytes(file.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
    };
    let family = |face: usize| -> Option<String> {
        let num_tables = usize::from(word(face.checked_add(4)?)?);
        let table_base = face.checked_add(12)?;
        let mut name_record = None;
        for index in 0..num_tables {
            let at = table_base.checked_add(16usize.checked_mul(index)?)?;
            if file.get(at..at.checked_add(4)?) == Some(b"name") {
                name_record = Some(at);
                break;
            }
        }
        let name = long(name_record?.checked_add(8)?)?;
        let strings = name.checked_add(usize::from(word(name.checked_add(4)?)?))?;
        let count = usize::from(word(name.checked_add(2)?)?);
        let record_base = name.checked_add(6)?;
        let mut best = None::<(u8, String)>;
        for index in 0..count {
            let Some(at) = record_base.checked_add(12usize.checked_mul(index)?) else {
                break;
            };
            let [platform, encoding, language, id, len, offset] = [0, 2, 4, 6, 8, 10]
                .map(|field| at.checked_add(field).and_then(word).unwrap_or(u16::MAX));
            if id != 1 && id != 16 {
                continue;
            }
            let Some(start) = strings.checked_add(usize::from(offset)) else {
                continue;
            };
            let Some(end) = start.checked_add(usize::from(len)) else {
                continue;
            };
            let Some(bytes) = file.get(start..end) else {
                continue;
            };
            let text = match (platform, encoding) {
                (0 | 3, _) => {
                    let units = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&unit| u16::from_be_bytes(unit));
                    String::from_utf16(&units.collect::<Vec<_>>()).ok()
                }
                (1, 0) if bytes.is_ascii() => Some(String::from_utf8_lossy(bytes).into_owned()),
                _ => None,
            };
            let english = match platform {
                0 => true,
                3 => language == 0x409,
                _ => language == 0,
            };
            let rank = u8::from(id == 16) * 2 + u8::from(english);
            if let Some(text) = text.filter(|text| !text.trim().is_empty())
                && best.as_ref().is_none_or(|(known, _)| rank > *known)
            {
                best = Some((rank, text));
            }
        }
        best.map(|(_, text)| text)
    };
    let faces = if file.starts_with(b"ttcf") {
        let count = long(8).map_or(0, |count| count.min(FACES));
        (0..count)
            .filter_map(|index| {
                12usize
                    .checked_add(4usize.checked_mul(index)?)
                    .and_then(long)
            })
            .collect()
    } else {
        vec![0]
    };
    let mut families = Vec::new();
    for found in faces.into_iter().filter_map(family) {
        if !families.contains(&found) {
            families.push(found);
        }
    }
    families
}

pub fn sanitize_slug(slug: &str) -> Result<String, String> {
    let bytes = slug.as_bytes();
    let valid_first = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let valid_rest = |b: u8| valid_first(b) || b == b'_' || b == b'-';
    if bytes.is_empty()
        || bytes.len() > 96
        || !valid_first(bytes[0])
        || !bytes[1..].iter().copied().all(valid_rest)
    {
        return Err(format!("invalid font slug {slug:?}"));
    }
    Ok(slug.to_string())
}

pub fn sanitize_filename(name: &str) -> Result<String, String> {
    let valid_char = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    if name.is_empty()
        || name.starts_with('.')
        || name.contains("..")
        || !name.bytes().all(valid_char)
    {
        return Err(format!("invalid font filename {name:?}"));
    }
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return Err(format!("invalid font filename {name:?}"));
    };
    if stem.is_empty() || !(ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")) {
        return Err(format!("invalid font filename {name:?}"));
    }
    Ok(name.to_string())
}

/// Validates pack bounds, filenames, and that every file shares one SFNT family name.
/// Returns the canonical family casing from the first file.
pub fn validate_pack_files(files: &[FontFile]) -> Result<String, String> {
    if files.is_empty() {
        return Err("font pack must contain at least 1 font file".into());
    }
    if files.len() > MAX_FONT_FILES {
        return Err(format!(
            "font pack has {} files; maximum is {MAX_FONT_FILES}",
            files.len()
        ));
    }
    let mut canonical: Option<String> = None;
    let mut seen: Vec<String> = Vec::new();
    for file in files {
        sanitize_filename(&file.name)?;
        if file.bytes.len() > MAX_FONT_BYTES {
            return Err(format!(
                "font file {:?} exceeds 16 MiB ({MAX_FONT_BYTES} bytes)",
                file.name
            ));
        }
        let families = families_in(&file.bytes);
        let family = match families.as_slice() {
            [one] => one.clone(),
            [] => {
                return Err(format!(
                    "font file {:?} does not contain a readable SFNT family name",
                    file.name
                ));
            }
            many => {
                return Err(format!(
                    "font file {:?} contains multiple SFNT families: {}",
                    file.name,
                    many.join(", ")
                ));
            }
        };
        let lowered = family.to_lowercase();
        if !seen
            .iter()
            .any(|existing| existing.to_lowercase() == lowered)
        {
            seen.push(family.clone());
        }
        if canonical.is_none() {
            canonical = Some(family);
        }
    }
    if seen.len() > 1 {
        return Err(format!(
            "font pack files contain conflicting families: {}",
            seen.join(", ")
        ));
    }
    Ok(canonical.expect("non-empty files validated above"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedPack {
    pub family: String,
    pub slug: String,
    pub files: Vec<String>,
}

pub struct FontCache {
    root: PathBuf,
}

impl FontCache {
    pub fn new(root: PathBuf) -> FontCache {
        FontCache { root }
    }

    pub fn has(&self, slug: &str) -> bool {
        self.read(slug).and_then(|pack| self.paths(&pack)).is_ok()
    }

    pub fn read(&self, slug: &str) -> Result<CachedPack, String> {
        let slug = sanitize_slug(slug)?;
        let dir = self.contained_dir(&slug)?;
        let manifest_path =
            self.contained_file(&dir, "manifest.json", &format!("manifest for {slug:?}"))?;
        let bytes =
            std::fs::read(&manifest_path).map_err(|e| format!("manifest for {slug:?}: {e}"))?;
        let pack: CachedPack =
            serde_json::from_slice(&bytes).map_err(|e| format!("manifest for {slug:?}: {e}"))?;
        if pack.slug != slug {
            return Err(format!(
                "manifest slug {:?} does not match directory {slug:?}",
                pack.slug
            ));
        }
        if pack.family.trim().is_empty() {
            return Err(format!("manifest for {slug:?} has empty family"));
        }
        if pack.files.is_empty() || pack.files.len() > MAX_FONT_FILES {
            return Err(format!(
                "manifest for {slug:?} has invalid file count {}",
                pack.files.len()
            ));
        }
        for name in &pack.files {
            sanitize_filename(name)?;
        }
        Ok(pack)
    }

    pub fn write(&self, pack: &FontPack) -> Result<CachedPack, String> {
        let slug = sanitize_slug(&pack.slug)?;
        let family = validate_pack_files(&pack.files)?;
        if !pack.family.trim().is_empty()
            && pack.family.trim().to_lowercase() != family.to_lowercase()
        {
            return Err(format!(
                "font pack family {:?} does not match SFNT family {family:?}",
                pack.family
            ));
        }
        std::fs::create_dir_all(&self.root)
            .map_err(|e| format!("create font cache root {:?}: {e}", self.root))?;
        let candidate = self.root.join(&slug);
        if std::fs::symlink_metadata(&candidate).is_ok_and(|meta| meta.is_symlink()) {
            return Err(format!(
                "font cache directory {slug:?} must not be a symlink"
            ));
        }
        std::fs::create_dir_all(&candidate)
            .map_err(|e| format!("create font cache dir {slug:?}: {e}"))?;
        let dir = self.contained_dir(&slug)?;
        let mut names = Vec::with_capacity(pack.files.len());
        for file in &pack.files {
            let name = sanitize_filename(&file.name)?;
            let target = dir.join(&name);
            phoecord_core::atomic::write(&target, &file.bytes)
                .map_err(|e| format!("write font file {name:?}: {e}"))?;
            names.push(name);
        }
        let cached = CachedPack {
            family,
            slug: slug.clone(),
            files: names,
        };
        let manifest = serde_json::to_vec_pretty(&cached)
            .map_err(|e| format!("encode manifest for {slug:?}: {e}"))?;
        // Write manifest last so `has` turns true only after every font file is on disk.
        phoecord_core::atomic::write(&dir.join("manifest.json"), &manifest)
            .map_err(|e| format!("write manifest for {slug:?}: {e}"))?;
        Ok(cached)
    }

    pub fn paths(&self, pack: &CachedPack) -> Result<Vec<PathBuf>, String> {
        let slug = sanitize_slug(&pack.slug)?;
        if pack.files.is_empty() || pack.files.len() > MAX_FONT_FILES {
            return Err(format!(
                "cached pack {slug:?} has invalid file count {}",
                pack.files.len()
            ));
        }
        let dir = self.contained_dir(&slug)?;
        let mut out = Vec::with_capacity(pack.files.len());
        for name in &pack.files {
            let name = sanitize_filename(name)?;
            let path = self.contained_file(&dir, &name, &format!("cached font file {name:?}"))?;
            out.push(path);
        }
        Ok(out)
    }

    fn contained_dir(&self, slug: &str) -> Result<PathBuf, String> {
        let candidate = self.root.join(slug);
        if std::fs::symlink_metadata(&candidate).is_ok_and(|meta| meta.is_symlink()) {
            return Err(format!(
                "font cache directory {slug:?} must not be a symlink"
            ));
        }
        let canon_root = std::fs::canonicalize(&self.root)
            .map_err(|e| format!("font cache root {:?}: {e}", self.root))?;
        let canon_dir = std::fs::canonicalize(&candidate)
            .map_err(|e| format!("font cache dir {slug:?}: {e}"))?;
        if canon_dir != canon_root.join(slug) || !canon_dir.is_dir() {
            return Err(format!("font cache dir {slug:?} escapes cache root"));
        }
        Ok(canon_dir)
    }

    fn contained_file(&self, dir: &Path, name: &str, label: &str) -> Result<PathBuf, String> {
        let candidate = dir.join(name);
        if std::fs::symlink_metadata(&candidate).is_ok_and(|meta| meta.is_symlink()) {
            return Err(format!("{label} must not be a symlink"));
        }
        let path = std::fs::canonicalize(&candidate).map_err(|e| format!("{label}: {e}"))?;
        if path != candidate || !path.is_file() {
            return Err(format!("{label} escapes cache directory"));
        }
        Ok(path)
    }
}

/// Destination for validated font pack updates and cache lookups from plugins.
pub trait FontSink: Send + Sync {
    fn has_cached(&self, plugin: &str, slug: &str) -> bool;
    fn apply(&self, plugin: &str, update: FontUpdate) -> Result<(), String>;
    fn clear(&self, plugin: &str);
}

/// Default sink for hosts that cannot cache or load client fonts.
pub struct NoFonts;

impl FontSink for NoFonts {
    fn has_cached(&self, _: &str, _: &str) -> bool {
        false
    }

    fn apply(&self, _: &str, _: FontUpdate) -> Result<(), String> {
        Err("Host::apply_fonts needs the loader or proxy host".into())
    }

    fn clear(&self, _: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use crate::config::Config;
    use crate::host::{ProxyHost, Shared};
    use phoecord_core::{ChainHost, Host, Val};
    use phoecord_plugin_runtime::Chain;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    struct NameRecord<'a> {
        platform: u16,
        encoding: u16,
        language: u16,
        id: u16,
        text: &'a str,
    }

    fn sfnt_with_names(records: &[NameRecord<'_>]) -> Vec<u8> {
        let mut strings = Vec::new();
        let mut table = Vec::new();
        let string_offset = 6 + 12 * records.len();
        table.extend_from_slice(&0u16.to_be_bytes());
        table.extend_from_slice(&(records.len() as u16).to_be_bytes());
        table.extend_from_slice(&(string_offset as u16).to_be_bytes());
        for rec in records {
            let encoded = match rec.platform {
                0 | 3 => rec
                    .text
                    .encode_utf16()
                    .flat_map(u16::to_be_bytes)
                    .collect::<Vec<_>>(),
                _ => rec.text.as_bytes().to_vec(),
            };
            let offset = strings.len() as u16;
            let len = encoded.len() as u16;
            strings.extend_from_slice(&encoded);
            for field in [
                rec.platform,
                rec.encoding,
                rec.language,
                rec.id,
                len,
                offset,
            ] {
                table.extend_from_slice(&field.to_be_bytes());
            }
        }
        table.extend_from_slice(&strings);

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

    fn sfnt_with_family(family: &str) -> Vec<u8> {
        sfnt_with_names(&[NameRecord {
            platform: 3,
            encoding: 1,
            language: 0x409,
            id: 1,
            text: family,
        }])
    }

    fn ttcf_of(families: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"ttcf");
        out.extend_from_slice(&[0, 1, 0, 0]);
        out.extend_from_slice(&(families.len() as u32).to_be_bytes());
        let header_len = 12 + 4 * families.len();
        let mut blobs = Vec::new();
        let mut offsets = Vec::new();
        for family in families {
            let offset = header_len + blobs.len();
            offsets.push(offset as u32);
            let mut face = sfnt_with_family(family);
            // Table offsets inside a TTC are relative to the start of the collection file.
            let name_offset = u32::from_be_bytes(face[20..24].try_into().unwrap()) + offset as u32;
            face[20..24].copy_from_slice(&name_offset.to_be_bytes());
            blobs.extend_from_slice(&face);
        }
        for offset in offsets {
            out.extend_from_slice(&offset.to_be_bytes());
        }
        out.extend_from_slice(&blobs);
        out
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("phoecord-fonts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[derive(Default)]
    struct ClearRecorder(Mutex<Vec<String>>);

    impl FontSink for ClearRecorder {
        fn has_cached(&self, _: &str, _: &str) -> bool {
            false
        }

        fn apply(&self, _: &str, _: FontUpdate) -> Result<(), String> {
            Ok(())
        }

        fn clear(&self, plugin: &str) {
            self.0.lock().unwrap().push(plugin.to_string());
        }
    }

    #[test]
    fn no_fonts_reports_miss_and_refuses_apply() {
        let dir = temp_dir("no-fonts");
        let shared = Shared::read_only(dir.join("plugins"));
        let cfg = Config::default();
        let mut host = ProxyHost::new(&shared, &cfg);
        host.begin_plugin(FONT_PLUGIN_ID);
        assert!(!host.font_cache_has("inter-reg-v1"));
        assert_eq!(
            host.apply_fonts(FontUpdate::default()),
            Err("Host::apply_fonts needs the loader or proxy host".into())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn families_in_prefers_typographic_english_and_rejects_truncated_data() {
        let font = sfnt_with_names(&[
            NameRecord {
                platform: 3,
                encoding: 1,
                language: 0x409,
                id: 1,
                text: "Inter Regular",
            },
            NameRecord {
                platform: 3,
                encoding: 1,
                language: 0x40c,
                id: 16,
                text: "Inter FR",
            },
            NameRecord {
                platform: 3,
                encoding: 1,
                language: 0x409,
                id: 16,
                text: "Inter",
            },
        ]);
        assert_eq!(families_in(&font), vec!["Inter"]);

        let mac = sfnt_with_names(&[NameRecord {
            platform: 1,
            encoding: 0,
            language: 0,
            id: 1,
            text: "Roboto",
        }]);
        assert_eq!(families_in(&mac), vec!["Roboto"]);

        assert_eq!(
            families_in(&ttcf_of(&["Inter", "Roboto"])),
            vec!["Inter", "Roboto"]
        );

        for bad in [
            &b""[..],
            &b"\x00\x01"[..],
            &b"ttcf\x00\x01\x00\x00"[..],
            &font[..20],
            &font[..32],
        ] {
            assert!(families_in(bad).is_empty(), "len={}", bad.len());
        }
    }

    #[test]
    fn families_in_rejects_bogus_magic_with_valid_name_table() {
        let mut bogus = sfnt_with_family("Inter");
        bogus[0..4].copy_from_slice(b"XXXX");
        assert!(families_in(&bogus).is_empty());
        let err = validate_pack_files(&[FontFile {
            name: "Inter-400.ttf".into(),
            bytes: bogus,
        }])
        .unwrap_err();
        assert!(
            err.contains("does not contain a readable SFNT family name"),
            "err={err}"
        );
        for tag in [b"OTTO", b"true", b"typ1"] {
            let mut face = sfnt_with_family("Inter");
            face[0..4].copy_from_slice(tag);
            assert_eq!(families_in(&face), vec!["Inter"], "tag {tag:?}");
        }
    }

    #[test]
    fn slug_and_filename_reject_traversal_and_woff2() {
        assert_eq!(sanitize_slug("inter-reg-v1").as_deref(), Ok("inter-reg-v1"));
        for bad in ["../evil", "a/b", "font.woff2", "", ".ttf", "bad name.ttf"] {
            assert!(sanitize_slug(bad).is_err(), "slug accepted {bad:?}");
            assert!(sanitize_filename(bad).is_err(), "filename accepted {bad:?}");
        }
        assert_eq!(
            sanitize_filename("Inter-400.ttf").as_deref(),
            Ok("Inter-400.ttf")
        );
        assert_eq!(
            sanitize_filename("Roboto-700.otf").as_deref(),
            Ok("Roboto-700.otf")
        );
    }

    #[test]
    fn validate_pack_rejects_mismatched_families_and_lists_conflicts() {
        let files = vec![
            FontFile {
                name: "Inter-400.ttf".into(),
                bytes: sfnt_with_family("Inter"),
            },
            FontFile {
                name: "Inter-700.ttf".into(),
                bytes: sfnt_with_family("Inter Bold"),
            },
        ];
        let err = validate_pack_files(&files).unwrap_err();
        assert!(err.contains("Inter"), "err={err}");
        assert!(err.contains("Inter Bold"), "err={err}");
    }

    #[test]
    fn validate_pack_rejects_over_limit_count_and_size() {
        let valid = sfnt_with_family("Inter");
        let too_many: Vec<FontFile> = (0..=MAX_FONT_FILES)
            .map(|i| FontFile {
                name: format!("Inter-{i}.ttf"),
                bytes: valid.clone(),
            })
            .collect();
        let count_err = validate_pack_files(&too_many).unwrap_err();
        assert!(
            count_err.contains(&MAX_FONT_FILES.to_string()),
            "err={count_err}"
        );

        let too_big = vec![FontFile {
            name: "Inter-400.ttf".into(),
            bytes: vec![0u8; MAX_FONT_BYTES + 1],
        }];
        let size_err = validate_pack_files(&too_big).unwrap_err();
        assert!(
            size_err.contains("16 MiB") || size_err.contains(&MAX_FONT_BYTES.to_string()),
            "err={size_err}"
        );
    }

    #[test]
    fn cache_write_read_has_and_paths_work_atomically_and_contain_root() {
        let dir = temp_dir("cache");
        let root = cache_root(&dir);
        assert_eq!(root, dir.join("plugins").join("font_loader").join("fonts"));
        let cache = FontCache::new(root.clone());
        assert!(!cache.has("inter-reg-v1"));

        let pack = FontPack {
            family: "Inter".into(),
            slug: "inter-reg-v1".into(),
            files: vec![
                FontFile {
                    name: "Inter-400.ttf".into(),
                    bytes: sfnt_with_family("Inter"),
                },
                FontFile {
                    name: "Inter-700.ttf".into(),
                    bytes: sfnt_with_family("inter"),
                },
            ],
        };
        let written = cache.write(&pack).unwrap();
        assert_eq!(
            written,
            CachedPack {
                family: "Inter".into(),
                slug: "inter-reg-v1".into(),
                files: vec!["Inter-400.ttf".into(), "Inter-700.ttf".into()],
            }
        );
        assert!(cache.has("inter-reg-v1"));
        assert_eq!(cache.read("inter-reg-v1").unwrap(), written);

        let canon_root = std::fs::canonicalize(&root).unwrap();
        let paths = cache.paths(&written).unwrap();
        assert_eq!(paths.len(), 2);
        for path in &paths {
            assert!(
                path.starts_with(&canon_root),
                "{path:?} escaped {canon_root:?}"
            );
            assert!(path.is_file());
        }

        let manifest = root.join("inter-reg-v1").join("manifest.json");
        std::fs::write(&manifest, "{broken").unwrap();
        assert!(!cache.has("inter-reg-v1"));
        assert!(cache.read("inter-reg-v1").is_err());

        std::fs::write(
            &manifest,
            r#"{"family":"Inter","slug":"inter-reg-v1","files":["../escape.ttf"]}"#,
        )
        .unwrap();
        assert!(!cache.has("inter-reg-v1"));
        assert!(cache.read("inter-reg-v1").is_err());
        assert!(
            cache
                .paths(&CachedPack {
                    family: "Inter".into(),
                    slug: "inter-reg-v1".into(),
                    files: vec!["../escape.ttf".into()],
                })
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_refuses_manifest_slug_mismatch_and_symlink_redirects() {
        let dir = temp_dir("containment");
        let root = cache_root(&dir);
        let cache = FontCache::new(root.clone());
        let pack = FontPack {
            family: "Inter".into(),
            slug: "inter-reg-v1".into(),
            files: vec![FontFile {
                name: "Inter-400.ttf".into(),
                bytes: sfnt_with_family("Inter"),
            }],
        };
        cache.write(&pack).unwrap();

        let other = root.join("other-reg-v1");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("Inter-400.ttf"), sfnt_with_family("Inter")).unwrap();
        std::fs::write(
            other.join("manifest.json"),
            r#"{"family":"Inter","slug":"inter-reg-v1","files":["Inter-400.ttf"]}"#,
        )
        .unwrap();
        assert!(!cache.has("other-reg-v1"));
        assert!(cache.read("other-reg-v1").is_err());

        let target_dir = root.join("inter-reg-v1");
        let alias_dir = root.join("alias-reg-v1");
        #[cfg(unix)]
        let dir_redirect_created = true;
        #[cfg(windows)]
        let mut dir_redirect_created = false;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target_dir, &alias_dir).unwrap();
        }
        #[cfg(windows)]
        {
            match std::os::windows::fs::symlink_dir(&target_dir, &alias_dir) {
                Ok(()) => dir_redirect_created = true,
                Err(err) if err.raw_os_error() == Some(1314) => {
                    // Unprivileged Windows accounts can still create NTFS junctions without SeCreateSymbolicLinkPrivilege.
                    if std::process::Command::new("cmd")
                        .args([
                            "/C",
                            "mklink",
                            "/J",
                            alias_dir.to_str().unwrap(),
                            target_dir.to_str().unwrap(),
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
            assert!(!cache.has("alias-reg-v1"));
            assert!(cache.read("alias-reg-v1").is_err());
            assert!(
                cache
                    .paths(&CachedPack {
                        family: "Inter".into(),
                        slug: "alias-reg-v1".into(),
                        files: vec!["Inter-400.ttf".into()],
                    })
                    .is_err()
            );
            let _ = std::fs::remove_dir(&alias_dir);
        }

        let target_file = target_dir.join("Inter-400.ttf");
        let alias_file = other.join("Alias-400.ttf");
        #[cfg(unix)]
        let file_symlink_created = true;
        #[cfg(windows)]
        let mut file_symlink_created = false;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target_file, &alias_file).unwrap();
        }
        #[cfg(windows)]
        {
            match std::os::windows::fs::symlink_file(&target_file, &alias_file) {
                Ok(()) => file_symlink_created = true,
                Err(err) if err.raw_os_error() == Some(1314) => {}
                Err(err) => panic!("unexpected symlink_file error: {err}"),
            }
        }
        if file_symlink_created {
            assert!(
                cache
                    .paths(&CachedPack {
                        family: "Inter".into(),
                        slug: "other-reg-v1".into(),
                        files: vec!["Alias-400.ttf".into()],
                    })
                    .is_err()
            );
            let _ = std::fs::remove_file(&alias_file);
        }

        let target_manifest = target_dir.join("manifest.json");
        let alias_manifest = other.join("manifest.json");
        #[cfg(unix)]
        let manifest_symlink_created = true;
        #[cfg(windows)]
        let mut manifest_symlink_created = false;
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&alias_manifest);
            std::os::unix::fs::symlink(&target_manifest, &alias_manifest).unwrap();
        }
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(&alias_manifest);
            match std::os::windows::fs::symlink_file(&target_manifest, &alias_manifest) {
                Ok(()) => manifest_symlink_created = true,
                Err(err) if err.raw_os_error() == Some(1314) => {}
                Err(err) => panic!("unexpected symlink_file error: {err}"),
            }
        }
        if manifest_symlink_created {
            assert!(!cache.has("other-reg-v1"));
            assert!(cache.read("other-reg-v1").is_err());
            let _ = std::fs::remove_file(&alias_manifest);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_setting_updates_engine_live_config_immediately() {
        let dir = temp_dir("live-config");
        let mut shared = Shared::new(dir.join("plugins"));
        shared.config_path = dir.join("config.toml");
        let engine = Engine::new(Chain::new(Vec::new()), shared, Config::default());
        let cfg = engine.cfg();
        let mut host = ProxyHost::new(&engine.shared, &cfg);
        host.begin_plugin(FONT_PLUGIN_ID);
        host.set_setting("selectedFont", Val::Str("Inter".into()))
            .unwrap();
        assert_eq!(
            engine.cfg().plugins[FONT_PLUGIN_ID]
                .get("selectedFont")
                .and_then(|v| v.as_str()),
            Some("Inter")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Records applies and clears; `apply` refuses while the toggle is even,
    // mirroring the real sinks' under-the-lock check.
    struct FontRecorder {
        toggle: Arc<AtomicU64>,
        op: Mutex<()>,
        events: Mutex<Vec<String>>,
    }

    impl FontRecorder {
        fn new(toggle: Arc<AtomicU64>) -> Arc<Self> {
            Arc::new(Self {
                toggle,
                op: Mutex::new(()),
                events: Mutex::new(Vec::new()),
            })
        }
    }

    impl FontSink for FontRecorder {
        fn has_cached(&self, _: &str, _: &str) -> bool {
            true
        }

        fn apply(&self, _: &str, _: FontUpdate) -> Result<(), String> {
            let _op = self.op.lock().unwrap();
            if self.toggle.load(Ordering::Acquire).is_multiple_of(2) {
                return Err("font_loader is off".into());
            }
            self.events.lock().unwrap().push("apply".to_string());
            Ok(())
        }

        fn clear(&self, plugin: &str) {
            let _op = self.op.lock().unwrap();
            self.events.lock().unwrap().push(format!("clear:{plugin}"));
        }
    }

    #[test]
    fn engine_apply_on_off_on_applies_the_cached_font_twice() {
        let dir = temp_dir("apply-off-on");
        let mut shared = Shared::new(dir.join("plugins"));
        let toggle = shared.font_plugin_toggle.clone();
        let recorder = FontRecorder::new(toggle);
        shared.fonts = recorder.clone();

        let mut on = Config::default();
        on.set_enabled(FONT_PLUGIN_ID, true).unwrap();
        on.set_plugin_setting(
            FONT_PLUGIN_ID,
            "selectedFont",
            toml::Value::String("Inter".into()),
        )
        .unwrap();
        let engine = Engine::new(
            Chain::new(vec![Box::new(
                phoecord_plugins::font_loader::FontLoader::new(),
            )]),
            shared,
            on.clone(),
        );
        let ready = || {
            Val::from_json(
                serde_json::from_str(r#"{"op":0,"t":"READY","d":{"user":{"id":"9"},"guilds":[]}}"#)
                    .unwrap(),
            )
        };
        engine.on_dispatch(ready());
        assert_eq!(*recorder.events.lock().unwrap(), vec!["apply"]);

        let mut off = Config::default();
        off.set_enabled(FONT_PLUGIN_ID, false).unwrap();
        off.set_plugin_setting(
            FONT_PLUGIN_ID,
            "selectedFont",
            toml::Value::String("Inter".into()),
        )
        .unwrap();
        engine.apply(off);
        assert_eq!(
            *recorder.events.lock().unwrap(),
            vec!["apply", "clear:font_loader"]
        );
        // A disabled plugin gets no READY: the chain does not run it.
        engine.on_dispatch(ready());
        assert_eq!(recorder.events.lock().unwrap().len(), 2);

        engine.apply(on);
        engine.on_dispatch(ready());
        assert_eq!(
            *recorder.events.lock().unwrap(),
            vec!["apply", "clear:font_loader", "apply"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn engine_apply_clears_fonts_when_font_loader_disabled() {
        let dir = temp_dir("apply-clear");
        let recorder = Arc::new(ClearRecorder::default());
        let mut shared = Shared::new(dir.join("plugins"));
        shared.fonts = recorder.clone();

        let mut enabled = Config::default();
        enabled.set_enabled(FONT_PLUGIN_ID, true).unwrap();
        let engine = Engine::new(Chain::new(Vec::new()), shared, enabled.clone());
        assert!(recorder.0.lock().unwrap().is_empty());

        let mut disabled = Config::default();
        disabled.set_enabled(FONT_PLUGIN_ID, false).unwrap();
        engine.apply(disabled);
        assert_eq!(
            *recorder.0.lock().unwrap(),
            vec![FONT_PLUGIN_ID.to_string()]
        );

        engine.apply(enabled);
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
