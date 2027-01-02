//! OpenLinksWith: the client opens a web link in the chosen browser ([`crate::browser`]).
//! DirectFileDownload: an attachment's link it would open is saved to Downloads instead
//! ([`crate::download`]), which is what the client's own download buttons come to.
//!
//! Three imports of the client's exe are redirected (its import table, no code is patched):
//! `ShellExecuteW`, `ShellExecuteExW` and `CreateProcessW`. A call that opens a web link is made
//! again with the chosen browser; every other call, and every call with nothing to change, goes
//! through as it was. The client reads the default browser from the registry and may start it
//! itself, so `CreateProcessW` counts when its program is a registered browser and its link is
//! what it opens.

use crate::log::Logger;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::{
    Foundation::HINSTANCE,
    System::{
        LibraryLoader::GetModuleHandleW,
        Memory::{PAGE_READWRITE, VirtualProtect},
        Threading::{PROCESS_INFORMATION, STARTUPINFOW},
    },
    UI::Shell::SHELLEXECUTEINFOW,
};

use phoecord_plugins::direct_file_download as direct;
use phoecord_plugins::open_links_with as plugin;
use phoecord_transport::config::{Config, Paths};

static SHELL: AtomicUsize = AtomicUsize::new(0);
static SHELL_EX: AtomicUsize = AtomicUsize::new(0);
static PROCESS: AtomicUsize = AtomicUsize::new(0);

type ShellFn = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    i32,
) -> HINSTANCE;
type ShellExFn = unsafe extern "system" fn(*mut SHELLEXECUTEINFOW) -> i32;
type ProcessFn = unsafe extern "system" fn(
    *const u16,
    *mut u16,
    *const core::ffi::c_void,
    *const core::ffi::c_void,
    i32,
    u32,
    *const core::ffi::c_void,
    *const u16,
    *const STARTUPINFOW,
    *mut PROCESS_INFORMATION,
) -> i32;

/// Redirects the imports when either plugin is on at start.
pub fn install_if_on(log: &Logger) {
    let Ok(config) = Config::load(&Paths::resolve().config) else {
        return;
    };
    let on: Vec<&str> = [plugin::PLUGIN_ID, direct::PLUGIN_ID]
        .into_iter()
        .filter(|id| config.is_enabled(id))
        .collect();
    if on.is_empty() {
        return;
    }
    let done = install();
    log.log(&format!("{}: {done} of 3 calls redirected", on.join(", ")));
}

/// How many of the three imports are now redirected.
fn install() -> usize {
    // SAFETY: a null name gives the host exe's base, mapped for the life of the process; its
    // first page holds the PE headers and `SizeOfImage` bytes are mapped.
    let (base, image) = unsafe {
        let base = GetModuleHandleW(std::ptr::null()) as *const u8;
        if base.is_null() {
            return 0;
        }
        let Ok(size) = crate::pe::Pe::image_size(std::slice::from_raw_parts(base, 0x1000)) else {
            return 0;
        };
        (base, std::slice::from_raw_parts(base, size))
    };
    let mut done = 0;
    for (dll, name, kept, hook) in [
        (
            "shell32.dll",
            "ShellExecuteW",
            &SHELL,
            shell_execute as *const () as usize,
        ),
        (
            "shell32.dll",
            "ShellExecuteExW",
            &SHELL_EX,
            shell_execute_ex as *const () as usize,
        ),
        (
            "kernel32.dll",
            "CreateProcessW",
            &PROCESS,
            create_process as *const () as usize,
        ),
    ] {
        let Some(rva) = crate::iat::import_slot(image, dll, name) else {
            continue;
        };
        // SAFETY: the slot is the 8-aligned IAT entry of that very function (found by name) and
        // the hook has its signature. The original is stored before the slot is written, so a
        // call on another thread always finds it.
        unsafe {
            let slot = base.add(rva as usize) as *mut usize;
            let mut old = 0;
            if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) == 0 {
                continue;
            }
            kept.store(std::ptr::read_volatile(slot), Ordering::SeqCst);
            std::ptr::write_volatile(slot, hook);
            VirtualProtect(slot.cast(), 8, old, &mut old);
        }
        done += 1;
    }
    done
}

/// # Safety
/// `p` null or a NUL-terminated UTF-16 string.
unsafe fn read(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut len = 0;
    // SAFETY: the string is NUL-terminated (caller's contract); 32 768 is Windows' own limit.
    while len < 32_768 && unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: the `len` units just read.
    String::from_utf16(unsafe { std::slice::from_raw_parts(p, len) }).ok()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Whether `verb` asks to open: none given, or `open`.
fn opens(verb: Option<&str>) -> bool {
    verb.is_none_or(|v| v.is_empty() || v.eq_ignore_ascii_case("open"))
}

/// The name to save `link` under, when `config` has DirectFileDownload on and the link is an
/// attachment's.
fn to_save(config: &Config, link: &str) -> Option<String> {
    if !config.is_enabled(direct::PLUGIN_ID) {
        return None;
    }
    let media = config
        .plugins
        .get(direct::PLUGIN_ID)
        .and_then(|t| t.get(direct::SETTING_MEDIA))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    direct::linked_file(link, media)
}

/// Says in the client where the file goes; without its overlay only the log has it.
fn say_saving(config: &Config, path: &str) {
    use phoecord_plugins::outside::{Toast, ToastKind};
    let strings = phoecord_i18n::PluginStrings::new();
    phoecord_plugins::register_strings(&strings);
    let lang = crate::ui::settings::language(config);
    let text = |key, args: &[(&str, &str)]| strings.t(direct::PLUGIN_ID, &lang, key, args);
    let toast = Toast {
        kind: ToastKind::Success,
        text: text("direct-download-saving", &[("path", path)]),
        title: text("menu-download-attachments", &[]),
    };
    if !crate::hooks::overlay::toaster(None, &toast) {
        Logger::from_env().log("DirectFileDownload: saving, no overlay to say it in");
    }
}

/// Starts saving the file of an attachment's link the client is about to open; `false` to let it
/// open: the plugin off, another link, or the download refused (an upstream proxy is set).
///
/// # Safety
/// Both null or NUL-terminated UTF-16 strings.
unsafe fn saved(verb: *const u16, file: *const u16) -> bool {
    // SAFETY: the caller's contract.
    let (verb, file) = unsafe { (read(verb), read(file)) };
    let Some(file) = file.filter(|_| opens(verb.as_deref())) else {
        return false;
    };
    std::panic::catch_unwind(|| {
        if !file.starts_with("https://") {
            return false;
        }
        let paths = Paths::resolve();
        let Ok(config) = Config::load(&paths.config) else {
            return false;
        };
        let Some(path) =
            to_save(&config, &file).and_then(|name| crate::download::start(&file, &name))
        else {
            return false;
        };
        say_saving(&config, &path);
        true
    })
    .unwrap_or(false)
}

/// What a `ShellExecute` that worked answers: anything above 32.
const STARTED: usize = 42;

/// The chosen browser's program and parameters for a `ShellExecute` of `verb` and `file`.
///
/// # Safety
/// Both null or NUL-terminated UTF-16 strings.
unsafe fn redirected(verb: *const u16, file: *const u16) -> Option<(Vec<u16>, Vec<u16>)> {
    // SAFETY: the caller's contract.
    let (verb, file) = unsafe { (read(verb), read(file)?) };
    if !opens(verb.as_deref()) {
        return None;
    }
    std::panic::catch_unwind(|| {
        let (program, args) = crate::browser::target(&file)?;
        let parameters: Vec<String> = args.iter().map(|a| plugin::quoted(a)).collect();
        Some((wide(&program), wide(&parameters.join(" "))))
    })
    .unwrap_or(None)
}

unsafe extern "system" fn shell_execute(
    window: *mut core::ffi::c_void,
    verb: *const u16,
    file: *const u16,
    parameters: *const u16,
    folder: *const u16,
    show: i32,
) -> HINSTANCE {
    // SAFETY: the original, stored before the slot was written; the arguments are the caller's,
    // or strings that live through the call.
    unsafe {
        let original: ShellFn = std::mem::transmute(SHELL.load(Ordering::SeqCst));
        if saved(verb, file) {
            return STARTED as HINSTANCE;
        }
        if let Some((program, args)) = redirected(verb, file) {
            let done = original(window, verb, program.as_ptr(), args.as_ptr(), folder, show);
            // Above 32 is success; else the link opens as it would have.
            if done as usize > 32 {
                return done;
            }
        }
        original(window, verb, file, parameters, folder, show)
    }
}

unsafe extern "system" fn shell_execute_ex(info: *mut SHELLEXECUTEINFOW) -> i32 {
    // SAFETY: the original, stored before the slot was written; `info` is the caller's, its
    // changed fields point at strings that live through the call and are put back.
    unsafe {
        let original: ShellExFn = std::mem::transmute(SHELL_EX.load(Ordering::SeqCst));
        if info.is_null() {
            return original(info);
        }
        let (verb, file, parameters) = ((*info).lpVerb, (*info).lpFile, (*info).lpParameters);
        if saved(verb, file) {
            // No process was started, so none is handed out.
            (*info).hInstApp = STARTED as HINSTANCE;
            (*info).hProcess = std::ptr::null_mut();
            return 1;
        }
        if let Some((program, args)) = redirected(verb, file) {
            (*info).lpFile = program.as_ptr();
            (*info).lpParameters = args.as_ptr();
            let done = original(info);
            (*info).lpFile = file;
            (*info).lpParameters = parameters;
            if done != 0 {
                return done;
            }
        }
        original(info)
    }
}

/// The chosen browser's program and command line for a process about to open a link in another.
fn other_browser(program: Option<&str>, line: &str) -> Option<(String, String)> {
    let (first, url) = plugin::opened_link(line)?;
    let now = program.unwrap_or(&first);
    if !crate::browser::is_registered(now) {
        return None;
    }
    let (chosen, args) = crate::browser::target(&url)?;
    let line = plugin::command_line(&chosen, &args);
    Some((chosen, line))
}

unsafe extern "system" fn create_process(
    program: *const u16,
    line: *mut u16,
    process: *const core::ffi::c_void,
    thread: *const core::ffi::c_void,
    inherit: i32,
    flags: u32,
    environment: *const core::ffi::c_void,
    folder: *const u16,
    startup: *const STARTUPINFOW,
    out: *mut PROCESS_INFORMATION,
) -> i32 {
    // SAFETY: the original, stored before the slot was written; the arguments are the caller's,
    // or strings that live through the call (the command line in a buffer of its own, which
    // Windows may write to).
    unsafe {
        let original: ProcessFn = std::mem::transmute(PROCESS.load(Ordering::SeqCst));
        let other = read(line).and_then(|text| {
            let program = read(program);
            std::panic::catch_unwind(|| other_browser(program.as_deref(), &text)).unwrap_or(None)
        });
        if let Some((chosen, new_line)) = other {
            let (chosen, mut new_line) = (wide(&chosen), wide(&new_line));
            // A bare name in a custom command is looked for on the PATH: only the line names it.
            let named = if chosen.contains(&u16::from(b'\\')) {
                chosen.as_ptr()
            } else {
                std::ptr::null()
            };
            let done = original(
                named,
                new_line.as_mut_ptr(),
                process,
                thread,
                inherit,
                flags,
                environment,
                folder,
                startup,
                out,
            );
            if done != 0 {
                return done;
            }
        }
        original(
            program,
            line,
            process,
            thread,
            inherit,
            flags,
            environment,
            folder,
            startup,
            out,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attachment_is_saved_only_with_the_plugin_on() {
        let zip = "https://cdn.discordapp.com/attachments/1/2/a.zip?ex=1";
        let png = "https://cdn.discordapp.com/attachments/1/2/a.png";
        let config = |toml: &str| -> Config {
            let dir = std::env::temp_dir().join(format!(
                "phoecord-browser-{}-{}",
                std::process::id(),
                toml.len()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("config.toml");
            std::fs::write(&path, toml).unwrap();
            let loaded = Config::load(&path).unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
            loaded
        };
        let off = config("");
        assert_eq!(to_save(&off, zip), None);
        let on = config("[plugins.direct_file_download]\nenabled = true\n");
        assert_eq!(to_save(&on, zip), Some("a.zip".into()));
        assert_eq!(to_save(&on, png), None);
        let all = config("[plugins.direct_file_download]\nenabled = true\nmedia = true\n");
        assert_eq!(to_save(&all, png), Some("a.png".into()));
        assert!(opens(None) && opens(Some("OPEN")) && !opens(Some("runas")));
    }
}
