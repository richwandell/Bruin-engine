//! The window, as something the renderer draws into and the game can name.

use bruin_render::Surface;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;
use web_sys::ImageBitmap;
use winit::window::CursorGrabMode;

#[derive(Clone)]
pub struct Window {
    window: Arc<winit::window::Window>,
    /// The size of the picture the engine asked for.
    size: Rc<Cell<(u32, u32)>>,
}

impl Window {
    pub fn new(window: Arc<winit::window::Window>) -> Self {
        let size = window.inner_size();
        Self {
            window,
            size: Rc::new(Cell::new((size.width, size.height))),
        }
    }

    pub fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }

    pub fn lock_pointer(&self, locked: bool) {
        let mode = if locked {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        // Refused on some systems, where the pointer just stays free.
        let _ = self.window.set_cursor_grab(mode);
        self.window.set_cursor_visible(!locked);
    }
}

impl Surface for Window {
    fn window(&self) -> *mut c_void {
        match self.window.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::AppKit(handle)) => handle.ns_view.as_ptr(),
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as *mut c_void,
            Ok(RawWindowHandle::Xlib(handle)) => handle.window as *mut c_void,
            _ => std::ptr::null_mut(),
        }
    }

    fn size(&self) -> (u32, u32) {
        self.size.get()
    }

    fn set_size(&mut self, width: u32, height: u32) {
        self.size.set((width, height));
    }

    fn pixels(&mut self, _: &ImageBitmap) -> Result<(u32, u32, Vec<u8>), String> {
        Err("there are no browser images here".into())
    }

    fn lost(&self) -> bool {
        false
    }
}
