//! OpenLinksWith on Windows: which program opens a web link now. `config.toml` and the registry
//! are read at each link, so a changed choice needs no restart.

use phoecord_plugins::open_links_with as plugin;
use std::path::Path;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey,
    RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};

const CLIENTS: &str = r"SOFTWARE\Clients\StartMenuInternet";

/// The chosen browser's program and arguments for `url`; `None` to leave the link to whoever
/// opens it: the plugin off, the system's browser chosen, no web link, or the chosen browser not
/// installed.
pub fn target(url: &str) -> Option<(String, Vec<String>)> {
    use phoecord_transport::config::{Config, Paths};
    if !plugin::is_web(url) {
        return None;
    }
    let config = Config::load(&Paths::resolve().config).ok()?;
    if !config.is_enabled(plugin::PLUGIN_ID) {
        return None;
    }
    let table = config.plugins.get(plugin::PLUGIN_ID)?;
    let text = |key: &str| table.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    match text(plugin::SETTING_BROWSER) {
        "" | plugin::DEFAULT => None,
        plugin::CUSTOM => plugin::custom(text(plugin::SETTING_COMMAND), url),
        choice => installed()
            .into_iter()
            .find(|(key, _)| plugin::is_browser(choice, key))
            .map(|(_, exe)| (exe, vec![url.to_owned()])),
    }
}

/// Whether `program` is a browser this computer has registered, told by its file name.
pub fn is_registered(program: &str) -> bool {
    let name = plugin::exe_name(program);
    installed()
        .iter()
        .any(|(_, exe)| plugin::exe_name(exe) == name)
}

/// The registered browsers: each key's name and its program.
fn installed() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for name in subkeys(root, CLIENTS) {
            let command = format!(r"{CLIENTS}\{name}\shell\open\command");
            let Some(line) = value(root, &command) else {
                continue;
            };
            // The path is usually quoted; one that is not may hold blanks.
            let exe = if Path::new(line.trim()).is_file() {
                Some(line.trim().to_owned())
            } else {
                plugin::split(&line).into_iter().next()
            };
            if let Some(exe) = exe.filter(|e| Path::new(e).is_file()) {
                out.push((name, exe));
            }
        }
    }
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn subkeys(root: HKEY, path: &str) -> Vec<String> {
    let path = wide(path);
    let mut key: HKEY = std::ptr::null_mut();
    let mut out = Vec::new();
    // SAFETY: the path is NUL-terminated; `name` and `len` are local and match; the key is closed.
    unsafe {
        if RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return out;
        }
        for i in 0..64 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let done = RegEnumKeyExW(
                key,
                i,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if done != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        RegCloseKey(key);
    }
    out
}

/// The default value of `path`, when it is a text.
fn value(root: HKEY, path: &str) -> Option<String> {
    let path = wide(path);
    let mut buf = [0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: the path is NUL-terminated; `bytes` is the size of `buf`.
    let done = unsafe {
        RegGetValueW(
            root,
            path.as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if done != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}
