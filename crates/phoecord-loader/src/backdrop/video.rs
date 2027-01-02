//! A local video read frame by frame with Windows' Media Foundation: the first video stream only
//! (no sound is decoded), as BGRX no larger than [`super::limits::fitted`] says, and from the
//! start again after its last frame. No frame but the one asked for is copied into memory of
//! PhoeCord's.
//!
//! The graphics card decodes and scales where it can (a Direct3D 11 device of the reader's own,
//! apart from the one that draws); where it cannot, or fails on the way, the processor does.
//!
//! `mfplat.dll` and `mfreadwrite.dll` are loaded when a video is opened, never imported: a Windows
//! without them ("N" editions without the Media Feature Pack) still starts, and only has no video.

use super::layer::{CreateDevice, function};
use super::limits;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    ID3D11Device, ID3D11Multithread,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::VT_I8;
use windows::core::{GUID, HRESULT, Interface, PCWSTR};
use windows_sys::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// `MF_VERSION` and `MFSTARTUP_LITE`.
const VERSION: u32 = 0x0002_0070;
const LITE: u32 = 1;
/// Reads in a row that give no frame before the file is given up.
const EMPTY: u32 = 1000;
/// The length a frame without one is taken to have, in Media Foundation's 100 ns.
const FRAME: i64 = 333_333;

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;
type Attributes = unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT;
type MediaType = unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT;
type DeviceManager =
    unsafe extern "system" fn(*mut u32, *mut Option<IMFDXGIDeviceManager>) -> HRESULT;
type ReaderFromUrl = unsafe extern "system" fn(
    PCWSTR,
    *mut core::ffi::c_void,
    *mut Option<IMFSourceReader>,
) -> HRESULT;

fn failed(what: &str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what}: {:#010x}", e.code().0)
}

/// COM and Media Foundation, started for this thread while it is held.
struct Platform {
    shutdown: usize,
    com: bool,
}

impl Platform {
    fn start() -> Result<Platform, String> {
        let startup = function("mfplat.dll", c"MFStartup")?;
        let shutdown = function("mfplat.dll", c"MFShutdown")?;
        // SAFETY: a null reserved pointer; undone on the same thread in `drop` when it succeeded.
        let com = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) } >= 0;
        // SAFETY: `startup` is MFStartup, whose signature this is.
        let started = unsafe { std::mem::transmute::<usize, Startup>(startup)(VERSION, LITE) };
        if let Err(e) = started.ok() {
            if com {
                // SAFETY: the initialization above.
                unsafe { CoUninitialize() };
            }
            return Err(failed("MFStartup")(e));
        }
        Ok(Platform { shutdown, com })
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        // SAFETY: MFShutdown after the MFStartup of `start`, then COM's, on the same thread.
        unsafe {
            let _ = std::mem::transmute::<usize, Shutdown>(self.shutdown)();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

fn media_type() -> Result<IMFMediaType, String> {
    let at = function("mfplat.dll", c"MFCreateMediaType")?;
    let mut made = None;
    // SAFETY: `at` is MFCreateMediaType, whose signature this is.
    unsafe { std::mem::transmute::<usize, MediaType>(at)(&mut made) }
        .ok()
        .map_err(failed("MFCreateMediaType"))?;
    made.ok_or_else(|| "no media type".into())
}

/// A graphics device for decoding; `None` where there is none that can.
fn graphics() -> Option<IMFDXGIDeviceManager> {
    let create = function("d3d11.dll", c"D3D11CreateDevice").ok()?;
    let manage = function("mfplat.dll", c"MFCreateDXGIDeviceManager").ok()?;
    let mut device: Option<ID3D11Device> = None;
    let (mut token, mut manager) = (0, None);
    // SAFETY: the functions are the ones named, with these signatures; every pointer is valid for
    // its call.
    unsafe {
        std::mem::transmute::<usize, CreateDevice>(create)(
            std::ptr::null_mut(),
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            std::ptr::null(),
            0,
            D3D11_SDK_VERSION,
            &mut device,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
        .ok()
        .ok()?;
        let device = device?;
        // Media Foundation's threads share it.
        let _ = device
            .cast::<ID3D11Multithread>()
            .ok()?
            .SetMultithreadProtected(true);
        std::mem::transmute::<usize, DeviceManager>(manage)(&mut token, &mut manager)
            .ok()
            .ok()?;
        let manager: IMFDXGIDeviceManager = manager?;
        manager.ResetDevice(&device, token).ok()?;
        Some(manager)
    }
}

/// The two numbers Media Foundation packs into one value (a size).
fn pair(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

/// The size of the picture of `kind`: its display aperture, without the rows a codec pads with,
/// or else its frame.
fn picture_size(kind: &IMFMediaType) -> Result<(u32, u32), String> {
    // `MFVideoArea`: two offsets of four bytes each, then the width and the height.
    let mut area = [0u8; 16];
    // SAFETY: plain reads of a live media type into a buffer of the area's size.
    unsafe {
        if kind
            .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None)
            .is_ok()
        {
            let side =
                |at: usize| u32::from_le_bytes(area[at..at + 4].try_into().unwrap_or([0; 4]));
            if side(8) > 0 && side(12) > 0 {
                return Ok((side(8), side(12)));
            }
        }
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE);
        Ok(pair(size.map_err(failed("the frame size"))?))
    }
}

/// A source reader of the file whose only stream is its first video, as BGRX; with `graphics`
/// the card decodes.
fn reader(
    path: &Path,
    graphics: Option<&IMFDXGIDeviceManager>,
) -> Result<(IMFSourceReader, u32, u32), String> {
    let attributes = function("mfplat.dll", c"MFCreateAttributes")?;
    let open = function("mfreadwrite.dll", c"MFCreateSourceReaderFromURL")?;
    let url: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut settings = None;
    let mut made = None;
    // SAFETY: the functions are the ones named, with these signatures; `url` ends in a zero and
    // every object lives through its calls.
    unsafe {
        std::mem::transmute::<usize, Attributes>(attributes)(&mut settings, 3)
            .ok()
            .map_err(failed("MFCreateAttributes"))?;
        let settings = settings.ok_or("no attributes")?;
        // Converts to BGRX and scales.
        settings
            .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
            .map_err(failed("the reader's settings"))?;
        // No frame rate conversion: a WebM file says half its rate, and the processor would
        // drop every other frame to keep to it.
        settings
            .SetUINT32(&MF_XVP_DISABLE_FRC, 1)
            .map_err(failed("the reader's settings"))?;
        if let Some(manager) = graphics {
            settings
                .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager)
                .map_err(failed("the reader's settings"))?;
        }
        std::mem::transmute::<usize, ReaderFromUrl>(open)(
            PCWSTR(url.as_ptr()),
            settings.as_raw(),
            &mut made,
        )
        .ok()
        .map_err(failed("Windows cannot read this file"))?;
    }
    let reader: IMFSourceReader = made.ok_or("no reader")?;
    // SAFETY: plain calls on live objects.
    unsafe {
        reader
            .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
            .map_err(failed("the streams"))?;
        reader
            .SetStreamSelection(STREAM, true)
            .map_err(failed("no video stream"))?;
        let native = reader
            .GetNativeMediaType(STREAM, 0)
            .map_err(failed("no video stream"))?;
        let (width, height) = picture_size(&native)?;
        if width == 0 || height == 0 {
            return Err("an empty video".into());
        }
        let (width, height) = limits::fitted(width, height);
        let wanted = media_type()?;
        let set = |key: &GUID, value: &GUID| wanted.SetGUID(key, value);
        set(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(failed("the output type"))?;
        set(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(failed("the output type"))?;
        wanted
            .SetUINT64(
                &MF_MT_FRAME_SIZE,
                u64::from(width) << 32 | u64::from(height),
            )
            .map_err(failed("the output type"))?;
        reader
            .SetCurrentMediaType(STREAM, None, &wanted)
            .map_err(failed("Windows has no decoder for this video"))?;
        let got = reader
            .GetCurrentMediaType(STREAM)
            .map_err(failed("the output type"))?;
        let size = got.GetUINT64(&MF_MT_FRAME_SIZE);
        let (width, height) = pair(size.map_err(failed("the output size"))?);
        let (most_wide, most_high) = (limits::MAX_VIDEO_WIDTH, limits::MAX_VIDEO_HEIGHT);
        if width == 0
            || height == 0
            || width.max(height) > most_wide + 16
            || width.min(height) > most_high + 16
        {
            return Err(format!("decoded at {width}x{height}"));
        }
        Ok((reader, width, height))
    }
}

pub struct Video {
    /// The reader and its device before the platform they were made with.
    reader: IMFSourceReader,
    /// The device the card decodes with; `None` when the processor does.
    graphics: Option<IMFDXGIDeviceManager>,
    pub width: u32,
    pub height: u32,
    /// The frame last read: `width * height` pixels, rows from the top, four bytes each.
    pixels: Vec<u8>,
    path: std::path::PathBuf,
    /// Frames read since the start or the last start over.
    read: usize,
    /// The time in the file of the frame shown last, in 100 ns; `None` at the start.
    shown: Option<i64>,
    /// How long the frame before it stayed.
    step: i64,
    _platform: Platform,
}

impl Video {
    pub fn open(path: &Path) -> Result<Video, String> {
        Video::open_with(path, true)
    }

    /// [`Video::open`]; with `card` off the processor decodes.
    fn open_with(path: &Path, card: bool) -> Result<Video, String> {
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        limits::check_file(meta.len())?;
        let platform = Platform::start()?;
        let card = card.then(graphics).flatten().and_then(|manager| {
            let opened = reader(path, Some(&manager)).ok()?;
            Some((opened, manager))
        });
        let ((reader, width, height), graphics) = match card {
            Some((opened, manager)) => (opened, Some(manager)),
            None => (reader(path, None)?, None),
        };
        Ok(Video {
            reader,
            graphics,
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
            path: path.to_owned(),
            read: 0,
            shown: None,
            step: FRAME,
            _platform: platform,
        })
    }

    /// What decodes it, for the log.
    pub fn decoder(&self) -> &'static str {
        match self.graphics {
            Some(_) => "the graphics card",
            None => "the processor",
        }
    }

    /// Opens the file again, for the processor when `card` is off.
    fn reopen(&mut self, card: bool) -> Result<(), String> {
        if !card {
            self.graphics = None;
        }
        let (next, width, height) = reader(&self.path, self.graphics.as_ref())?;
        if (width, height) != (self.width, self.height) {
            return Err("the file changed".into());
        }
        self.reader = next;
        self.read = 0;
        self.shown = None;
        Ok(())
    }

    /// Back to the first frame; a file that cannot seek is opened again.
    fn rewind(&mut self) -> Result<(), String> {
        let mut start = PROPVARIANT::default();
        // SAFETY: a `VT_I8` of zero, which owns nothing; the call reads it only.
        let sought = unsafe {
            (*start.Anonymous.Anonymous).vt = VT_I8;
            self.reader.SetCurrentPosition(&GUID::zeroed(), &start)
        };
        if sought.is_err() {
            return self.reopen(true);
        }
        self.read = 0;
        self.shown = None;
        Ok(())
    }

    /// The next frame to show and how long it stays: frames are passed over until those passed
    /// make up `1/fps` of a second, 30 at most.
    pub fn next_frame(&mut self, fps: u32) -> Result<(&[u8], Duration), String> {
        match self.decode(fps) {
            Ok(stays) => Ok((&self.pixels, stays)),
            // A card's decoder that gives up leaves the file to the processor, from its start.
            Err(_) if self.graphics.is_some() => {
                self.reopen(false)?;
                let stays = self.decode(fps)?;
                Ok((&self.pixels, stays))
            }
            Err(why) => Err(why),
        }
    }

    fn decode(&mut self, fps: u32) -> Result<Duration, String> {
        // In Media Foundation's 100 ns.
        let shortest = (limits::shortest(fps).as_nanos() / 100) as i64;
        let mut empty = 0;
        loop {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            // SAFETY: a synchronous read; the out pointers outlive it.
            unsafe {
                self.reader.ReadSample(
                    STREAM,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut at),
                    Some(&mut sample),
                )
            }
            .map_err(failed("a frame does not decode"))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err("the video stops with an error".into());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                // SAFETY: plain reads of the reader's current type.
                let size = unsafe {
                    self.reader
                        .GetCurrentMediaType(STREAM)
                        .and_then(|kind| kind.GetUINT64(&MF_MT_FRAME_SIZE))
                };
                if pair(size.map_err(failed("the output size"))?) != (self.width, self.height) {
                    return Err("the video changes its size".into());
                }
            }
            let Some(sample) = sample else {
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    if self.read == 0 {
                        return Err("no frame in the video".into());
                    }
                    self.rewind()?;
                }
                empty += 1;
                if empty > EMPTY {
                    return Err("no frame in the video".into());
                }
                continue;
            };
            empty = 0;
            self.read += 1;
            // By the frames' own times: a file's lengths of frames are not to be relied on. The
            // first one stays as long as the last one did.
            if let Some(shown) = self.shown {
                let passed = at.saturating_sub(shown);
                if (0..shortest).contains(&passed) {
                    continue;
                }
                if passed > 0 {
                    self.step = passed;
                }
            }
            self.copy(&sample)?;
            self.shown = Some(at);
            return Ok(Duration::from_nanos(self.step as u64 * 100));
        }
    }

    /// The pixels of `sample` into [`Video::pixels`].
    fn copy(&mut self, sample: &IMFSample) -> Result<(), String> {
        let row = self.width as usize * 4;
        let rows = self.height as usize;
        // SAFETY: the buffer is the sample's; it is read only while locked, and only within what
        // the lock says it holds.
        unsafe {
            let buffer = sample
                .ConvertToContiguousBuffer()
                .map_err(failed("a frame's buffer"))?;
            if let Ok(plane) = buffer.cast::<IMF2DBuffer>() {
                let (mut top, mut pitch) = (std::ptr::null_mut(), 0i32);
                plane
                    .Lock2D(&mut top, &mut pitch)
                    .map_err(failed("Lock2D"))?;
                // A negative pitch is a picture stored bottom up; `top` is its top row anyway.
                let enough = !top.is_null() && pitch.unsigned_abs() as usize >= row;
                if enough {
                    for (y, out) in self.pixels.chunks_exact_mut(row).enumerate() {
                        let from = top.offset(y as isize * pitch as isize);
                        std::ptr::copy_nonoverlapping(from, out.as_mut_ptr(), row);
                    }
                }
                let _ = plane.Unlock2D();
                return match enough {
                    true => Ok(()),
                    false => Err("a frame of another size".into()),
                };
            }
            let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
            buffer
                .Lock(&mut data, None, Some(&mut len))
                .map_err(failed("Lock"))?;
            let enough = !data.is_null() && len as usize >= row * rows;
            if enough {
                std::ptr::copy_nonoverlapping(data, self.pixels.as_mut_ptr(), row * rows);
            }
            let _ = buffer.Unlock();
            match enough {
                true => Ok(()),
                false => Err("a frame of another size".into()),
            }
        }
    }
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
