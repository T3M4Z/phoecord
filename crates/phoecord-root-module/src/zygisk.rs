//! What Zygisk calls, and what we do then. Nothing here may panic: it would take the app with it.

use std::ffi::{CStr, c_char, c_int, c_long, c_void};
use std::ptr;

use jni_sys::{JNIEnv, jstring};

/// The version of `zygisk.hpp` this follows; Magisk 24 and ZygiskNext know it.
const API_VERSION: c_long = 4;
/// `zygisk::DLCLOSE_MODULE_LIBRARY`.
const DLCLOSE_MODULE_LIBRARY: c_int = 1;
/// `ANDROID_DLEXT_USE_LIBRARY_FD`.
const USE_LIBRARY_FD: u64 = 0x10;
/// Where the loader is in the module's folder.
const LIBRARY: &CStr = c"lib/libpcl.so";
/// libpcl.so is a few MB; anything far larger is not it.
const MAX_LIBRARY: usize = 256 << 20;
const TAG: &CStr = c"PhoeCord";
const INFO: c_int = 4;

/// `zygisk::internal::api_table`. Zygisk fills the functions in when the module registers.
#[repr(C)]
pub struct ApiTable {
    this: *mut c_void,
    register_module: Option<unsafe extern "C" fn(*mut ApiTable, *mut ModuleAbi) -> bool>,
    hook_jni_native_methods: *const c_void,
    plt_hook_register: *const c_void,
    exempt_fd: *const c_void,
    plt_hook_commit: *const c_void,
    connect_companion: *const c_void,
    set_option: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    get_module_dir: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
    get_flags: *const c_void,
}

/// `zygisk::internal::module_abi`.
#[repr(C)]
pub struct ModuleAbi {
    api_version: c_long,
    this: *mut Module,
    pre_app: unsafe extern "C" fn(*mut Module, *mut AppArgs),
    post_app: unsafe extern "C" fn(*mut Module, *const AppArgs),
    pre_server: unsafe extern "C" fn(*mut Module, *mut c_void),
    post_server: unsafe extern "C" fn(*mut Module, *const c_void),
}

/// The start of `zygisk::AppSpecializeArgs`, as far as it is read: each field is a reference.
#[repr(C)]
pub struct AppArgs {
    uid: *const c_void,
    gid: *const c_void,
    gids: *const c_void,
    runtime_flags: *const c_void,
    rlimits: *const c_void,
    mount_external: *const c_void,
    se_info: *const c_void,
    nice_name: *const jstring,
    instruction_set: *const c_void,
    app_data_dir: *const jstring,
}

pub struct Module {
    api: *mut ApiTable,
    env: *mut JNIEnv,
    /// The loader's bytes, in Discord's process between the two calls.
    library: Option<Vec<u8>>,
}

#[repr(C)]
struct DlExtInfo {
    flags: u64,
    reserved_addr: *mut c_void,
    reserved_size: usize,
    relro_fd: c_int,
    library_fd: c_int,
    library_fd_offset: i64,
    library_namespace: *mut c_void,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn android_dlopen_ext(name: *const c_char, flags: c_int, info: *const DlExtInfo)
    -> *mut c_void;
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn log(text: &CStr) {
    // SAFETY: both strings are NUL-terminated.
    unsafe { __android_log_write(INFO, TAG.as_ptr(), text.as_ptr()) };
}

/// The one symbol Zygisk looks for.
///
/// # Safety
/// Called by Zygisk, once per process, with its table and the process's `JNIEnv`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zygisk_module_entry(api: *mut ApiTable, env: *mut JNIEnv) {
    // Both live as long as the module is loaded, which Zygisk decides.
    let module = Box::into_raw(Box::new(Module {
        api,
        env,
        library: None,
    }));
    let abi = Box::into_raw(Box::new(ModuleAbi {
        api_version: API_VERSION,
        this: module,
        pre_app,
        post_app,
        pre_server,
        post_server,
    }));
    // SAFETY: `api` is Zygisk's table.
    if let Some(register) = unsafe { (*api).register_module } {
        // SAFETY: the table and the ABI are what the function takes; both stay.
        unsafe { register(api, abi) };
    }
}

unsafe extern "C" fn pre_server(_: *mut Module, _: *mut c_void) {}
unsafe extern "C" fn post_server(_: *mut Module, _: *const c_void) {}

unsafe extern "C" fn pre_app(module: *mut Module, args: *mut AppArgs) {
    // SAFETY: Zygisk passes back the pointer we registered, and the arguments of this process,
    // which is single-threaded here.
    let (module, args) = unsafe { (&mut *module, &*args) };
    // SAFETY: the table was filled when we registered.
    let api = unsafe { &*module.api };
    // Whatever happens below, the module itself is not needed after this process has started.
    if let Some(set) = api.set_option {
        // SAFETY: Zygisk's own function, with its own first argument.
        unsafe { set(api.this, DLCLOSE_MODULE_LIBRARY) };
    }
    // SAFETY: `env` is this thread's, and the two references are live strings or null.
    let ours = unsafe {
        let name = text(module.env, args.nice_name);
        let data = text(module.env, args.app_data_dir);
        crate::is_target(&name, &data)
    };
    if !ours {
        return;
    }
    let Some(get_dir) = api.get_module_dir else {
        return;
    };
    // SAFETY: as above. The descriptor is ours to close.
    let dir = unsafe { get_dir(api.this) };
    if dir < 0 {
        log(c"root module: no module folder");
        return;
    }
    // SAFETY: `dir` is the module's folder and the name is NUL-terminated; both descriptors are
    // closed here, so the process starts with no more of them than before.
    unsafe {
        let file = libc::openat(dir, LIBRARY.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        libc::close(dir);
        if file < 0 {
            log(c"root module: lib/libpcl.so is missing");
            return;
        }
        module.library = read_all(file);
        libc::close(file);
    }
}

unsafe extern "C" fn post_app(module: *mut Module, _: *const AppArgs) {
    // SAFETY: the pointer we registered.
    let module = unsafe { &mut *module };
    let Some(library) = module.library.take() else {
        return;
    };
    // SAFETY: the descriptor is made, filled, loaded from and closed here.
    unsafe {
        let name = c"libpcl";
        let file = libc::syscall(libc::SYS_memfd_create, name.as_ptr(), libc::MFD_CLOEXEC);
        let Ok(file) = c_int::try_from(file) else {
            return;
        };
        if file < 0 {
            log(c"root module: no memory file, nothing is loaded");
            return;
        }
        if write_all(file, &library) {
            let info = DlExtInfo {
                flags: USE_LIBRARY_FD,
                reserved_addr: ptr::null_mut(),
                reserved_size: 0,
                relro_fd: -1,
                library_fd: file,
                library_fd_offset: 0,
                library_namespace: ptr::null_mut(),
            };
            if android_dlopen_ext(c"libpcl.so".as_ptr(), libc::RTLD_NOW, &info).is_null() {
                log(c"root module: libpcl.so did not load");
            } else {
                log(c"root module: loaded into Discord");
            }
        }
        libc::close(file);
    }
}

/// The text of a `jstring` behind `reference`; empty for null.
///
/// # Safety
/// `env` is this thread's, and `reference` null or a pointer to a live `jstring` or null.
unsafe fn text(env: *mut JNIEnv, reference: *const jstring) -> Vec<u8> {
    // SAFETY: by the contract above; the characters are released after the copy.
    unsafe {
        if reference.is_null() || (*reference).is_null() {
            return Vec::new();
        }
        let string = *reference;
        let chars = ((**env).v1_6.GetStringUTFChars)(env, string, ptr::null_mut());
        if chars.is_null() {
            return Vec::new();
        }
        let bytes = CStr::from_ptr(chars).to_bytes().to_vec();
        ((**env).v1_6.ReleaseStringUTFChars)(env, string, chars);
        bytes
    }
}

/// # Safety
/// `file` is an open file to read.
unsafe fn read_all(file: c_int) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    let mut piece = vec![0u8; 1 << 16];
    loop {
        // SAFETY: the buffer is as long as is said.
        let read = unsafe { libc::read(file, piece.as_mut_ptr().cast(), piece.len()) };
        let Ok(read) = usize::try_from(read) else {
            return None;
        };
        if read == 0 {
            return Some(all);
        }
        if all.len() + read > MAX_LIBRARY {
            return None;
        }
        all.extend_from_slice(&piece[..read]);
    }
}

/// # Safety
/// `file` is an open file to write.
unsafe fn write_all(file: c_int, mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        // SAFETY: the buffer is as long as is said.
        let written = unsafe { libc::write(file, bytes.as_ptr().cast(), bytes.len()) };
        match usize::try_from(written) {
            Ok(written) if written > 0 => bytes = &bytes[written..],
            _ => return false,
        }
    }
    true
}
