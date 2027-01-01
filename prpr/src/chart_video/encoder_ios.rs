use super::VideoOptions;
use anyhow::{anyhow, ensure, Result};
use std::{ffi::{c_char, c_void, CStr, CString}, path::Path, ptr::{null_mut, NonNull}};

unsafe extern "C" {
    fn phira_video_open(out: *const c_char, audio: *const c_char, w: u32, h: u32, fps: u32, error: *mut *mut c_char) -> *mut c_void;
    fn phira_video_write(encoder: *mut c_void, rgba: *const u8, error: *mut *mut c_char) -> bool;
    fn phira_video_finish(encoder: *mut c_void, error: *mut *mut c_char) -> bool;
    fn phira_video_close(encoder: *mut c_void);
}

pub(super) struct Encoder {
    handle: NonNull<c_void>,
    frame_bytes: usize,
}

fn result<T>(value: Option<T>, message: *mut c_char) -> Result<T> {
    if !message.is_null() {
        let message_text = unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned();
        unsafe { libc::free(message.cast()) };
        return Err(anyhow!("System video encoding failed: {message_text}"));
    }
    value.ok_or_else(|| anyhow!("System video encoding failed"))
}

impl Encoder {
    pub fn spawn(options: &VideoOptions, out: &Path, soundtrack: &Path, _: f64) -> Result<Self> {
        use std::os::unix::ffi::OsStrExt;
        let out = CString::new(out.as_os_str().as_bytes())?;
        let soundtrack = CString::new(soundtrack.as_os_str().as_bytes())?;
        let mut error = null_mut();
        let handle = unsafe {
            phira_video_open(out.as_ptr(), soundtrack.as_ptr(), options.width, options.height, options.fps, &mut error)
        };
        Ok(Self {
            handle: result(NonNull::new(handle), error)?,
            frame_bytes: options.width as usize * options.height as usize * 4,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(bytes.len() == self.frame_bytes, "Invalid video frame size");
        let mut error = null_mut();
        let ok = unsafe { phira_video_write(self.handle.as_ptr(), bytes.as_ptr(), &mut error) };
        result(ok.then_some(()), error)
    }

    pub fn finish(self) -> Result<()> {
        let mut error = null_mut();
        let ok = unsafe { phira_video_finish(self.handle.as_ptr(), &mut error) };
        result(ok.then_some(()), error)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { phira_video_close(self.handle.as_ptr()) };
    }
}
