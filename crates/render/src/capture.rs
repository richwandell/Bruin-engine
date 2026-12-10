//! Screenshots, for checking what a native build draws. bgfx gives them to a
//! callback table, which therefore has to answer everything else it asks too.

use crate::ffi::*;
use std::ffi::{c_char, c_void, CStr};
use std::sync::Mutex;

/// RGBA pixels, top row first.
pub struct Screenshot {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

static TAKEN: Mutex<Option<Screenshot>> = Mutex::new(None);

/// Asks for the next frame shown.
pub fn request_screenshot() {
    // SAFETY: an invalid frame buffer handle means the window.
    unsafe {
        let window = bgfx_frame_buffer_handle_t { idx: u16::MAX };
        bgfx_request_screen_shot(window, c"screenshot".as_ptr());
    }
}

/// The picture asked for, once it has arrived.
pub fn take_screenshot() -> Option<Screenshot> {
    TAKEN.lock().ok()?.take()
}

unsafe extern "C" fn fatal(
    _: *mut bgfx_callback_interface_t,
    file: *const c_char,
    line: u16,
    _: bgfx_fatal_t,
    message: *const c_char,
) {
    let [file, message] = [file, message].map(|s| CStr::from_ptr(s).to_string_lossy());
    eprintln!("bgfx stopped at {file}:{line}: {message}");
    std::process::abort();
}

unsafe extern "C" fn trace(
    _: *mut bgfx_callback_interface_t,
    _: *const c_char,
    _: u16,
    _: *const c_char,
    _: va_list,
) {
}

unsafe extern "C" fn profile(
    _: *mut bgfx_callback_interface_t,
    _: *const c_char,
    _: u32,
    _: *const c_char,
    _: u16,
) {
}

unsafe extern "C" fn profile_end(_: *mut bgfx_callback_interface_t) {}

unsafe extern "C" fn cache_size(_: *mut bgfx_callback_interface_t, _: u64) -> u32 {
    0
}

unsafe extern "C" fn cache_read(
    _: *mut bgfx_callback_interface_t,
    _: u64,
    _: *mut c_void,
    _: u32,
) -> bool {
    false
}

unsafe extern "C" fn cache_write(
    _: *mut bgfx_callback_interface_t,
    _: u64,
    _: *const c_void,
    _: u32,
) {
}

unsafe extern "C" fn screen_shot(
    _: *mut bgfx_callback_interface_t,
    _: *const c_char,
    width: u32,
    height: u32,
    pitch: u32,
    format: bgfx_texture_format_t,
    data: *const c_void,
    size: u32,
    flipped: bool,
) {
    let data = std::slice::from_raw_parts(data.cast::<u8>(), size as usize);
    let blue_first = format == BGFX_TEXTURE_FORMAT_BGRA8;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let y = if flipped { height - 1 - y } else { y };
        let row = &data[(y * pitch) as usize..][..(width * 4) as usize];
        for &[a, g, b, _] in row.as_chunks::<4>().0 {
            let [r, b] = if blue_first { [b, a] } else { [a, b] };
            pixels.extend([r, g, b, 255]);
        }
    }
    if let Ok(mut taken) = TAKEN.lock() {
        *taken = Some(Screenshot {
            width,
            height,
            pixels,
        });
    }
}

unsafe extern "C" fn capture_begin(
    _: *mut bgfx_callback_interface_t,
    _: u32,
    _: u32,
    _: u32,
    _: bgfx_texture_format_t,
    _: bool,
) {
}

unsafe extern "C" fn capture_end(_: *mut bgfx_callback_interface_t) {}

unsafe extern "C" fn capture_frame(_: *mut bgfx_callback_interface_t, _: *const c_void, _: u32) {}

/// Work bgfx could spread over threads is done on this one.
unsafe extern "C" fn parallel_for(
    _: *mut bgfx_callback_interface_t,
    count: u32,
    _: u32,
    work: bgfx_job_fn_t,
    data: *mut c_void,
) {
    if let Some(work) = work {
        work(0, count, data);
    }
}

static TABLE: bgfx_callback_vtbl_t = bgfx_callback_vtbl_t {
    fatal: Some(fatal),
    trace_vargs: Some(trace),
    profiler_begin: Some(profile),
    profiler_begin_literal: Some(profile),
    profiler_end: Some(profile_end),
    cache_read_size: Some(cache_size),
    cache_read: Some(cache_read),
    cache_write: Some(cache_write),
    screen_shot: Some(screen_shot),
    capture_begin: Some(capture_begin),
    capture_end: Some(capture_end),
    capture_frame: Some(capture_frame),
    parallel_for: Some(parallel_for),
};

/// What `bgfx_init` is given. bgfx only reads it.
pub fn callbacks() -> *mut bgfx_callback_interface_t {
    struct Interface(bgfx_callback_interface_t);
    // SAFETY: it holds only a pointer to a table that never changes.
    unsafe impl Sync for Interface {}
    static INTERFACE: Interface = Interface(bgfx_callback_interface_t { vtbl: &TABLE });
    (&raw const INTERFACE.0).cast_mut()
}
