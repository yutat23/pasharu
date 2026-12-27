use std::{ffi::c_void, ptr::NonNull};

use image::RgbaImage;
use xcap::FrameBufferPool;

use super::{Result, Spec, Target};

extern "C" {
    fn pasharu_window_bounds(id: u32, pid: u32, rect: *mut i32) -> bool;
    fn pasharu_window_open(
        id: u32,
        pid: u32,
        width: u32,
        height: u32,
        fps: u32,
        cursor: bool,
        out: *mut *mut c_void,
    ) -> i32;
    fn pasharu_window_next(handle: *mut c_void, buffer: *mut u8, length: usize) -> i32;
    fn pasharu_window_close(handle: *mut c_void);
}

pub(super) fn bounds(target: Target) -> Option<(i32, i32, u32, u32)> {
    let (id, pid) = target.identity();
    let mut rect = [0; 4];
    if !unsafe { pasharu_window_bounds(id, pid, rect.as_mut_ptr()) } {
        return None;
    }
    let [x, y, w, h] = rect;
    (w > 0 && h > 0).then_some((x, y, w as u32, h as u32))
}

pub(super) fn cursor(target: Target, size: (u32, u32)) -> Option<(i32, i32)> {
    let (px, py) = crate::platform::cursor_position()?;
    let point = (px.floor() as i32, py.floor() as i32);
    let (id, pid, [x, y, w, h]) = crate::platform::window_at(point)?;
    if (id, pid) != target.identity() || w <= 0 || h <= 0 {
        return None;
    }
    super::position((point.0 - x, point.1 - y), (w as u32, h as u32), size)
}

pub(super) struct Stream {
    handle: NonNull<c_void>,
    size: (u32, u32),
    pool: FrameBufferPool,
}

fn error(code: i32) -> crate::Error {
    tr_format!(
        "ウィンドウを取得できません（ScreenCaptureKit {code}）",
        "Window unavailable (ScreenCaptureKit {code})."
    )
    .into()
}

impl Stream {
    pub(super) fn open(target: Target, spec: Spec, pool: FrameBufferPool) -> Result<Self> {
        let (id, pid) = target.identity();
        let (w, h) = spec.size;
        let mut handle = std::ptr::null_mut();
        let code = unsafe { pasharu_window_open(id, pid, w, h, spec.fps, spec.cursor, &mut handle) };
        let handle = NonNull::new(handle).ok_or_else(|| error(code))?;
        Ok(Self {
            handle,
            size: spec.size,
            pool,
        })
    }

    pub(super) fn next_frame(&mut self) -> Result<Option<RgbaImage>> {
        let (w, h) = self.size;
        let len = (w * h * 4) as usize;
        let mut data = self.pool.take(len);
        data.resize(len, 0);
        // コールバック側には Rust のポインターを渡さない。最新の 1 枚を同期的にコピーする。
        match unsafe { pasharu_window_next(self.handle.as_ptr(), data.as_mut_ptr(), len) } {
            1 => Ok(RgbaImage::from_raw(w, h, data)),
            0 => {
                self.pool.recycle(data);
                Ok(None)
            }
            code => Err(error(code)),
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { pasharu_window_close(self.handle.as_ptr()) };
    }
}
