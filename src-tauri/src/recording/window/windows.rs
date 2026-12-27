//! Windows Graphics Capture の対象は選択した HWND のみ。画面全体の取得や PrintWindow は使わない。
use std::{
    mem::size_of,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

use image::RgbaImage;
use windows::{
    core::{factory, IInspectable, Interface},
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{
            GetAncestor, GetCursorInfo, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WindowFromPoint,
            CURSORINFO, CURSOR_SHOWING, GA_ROOT,
        },
    },
};
use xcap::FrameBufferPool;

use super::{fit, unavailable, Result, Spec, Target};

fn hwnd(target: Target) -> HWND {
    HWND(target.identity().0 as usize as _)
}

pub(super) fn bounds(target: Target) -> Option<(i32, i32, u32, u32)> {
    let window = hwnd(target);
    let mut pid = 0;
    let mut r = RECT::default();
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid != target.identity().1 || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    (r.right > r.left && r.bottom > r.top).then_some((
        r.left,
        r.top,
        (r.right - r.left) as u32,
        (r.bottom - r.top) as u32,
    ))
}

pub(super) fn cursor(target: Target, size: (u32, u32)) -> Option<(i32, i32)> {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetCursorInfo(&mut info).ok()?;
        let p = info.ptScreenPos;
        if info.flags != CURSOR_SHOWING || GetAncestor(WindowFromPoint(p), GA_ROOT) != hwnd(target) {
            return None;
        }
        let (x, y, w, h) = bounds(target)?;
        super::position((p.x - x, p.y - y), (w, h), size)
    }
}

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

pub(super) struct Stream {
    item: GraphicsCaptureItem,
    closed_token: i64,
    closed: Receiver<()>,
    session: GraphicsCaptureSession,
    frames: Direct3D11CaptureFramePool,
    token: i64,
    ready: Receiver<()>,
    graphics: IDirect3DDevice,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: Option<ID3D11Texture2D>,
    scratch: Vec<u8>,
    input: SizeInt32,
    size: (u32, u32),
    pool: FrameBufferPool,
    interval: Duration,
    next: Instant,
}

fn device() -> Result<ID3D11Device> {
    let mut output = None;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let result = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut output),
                None,
                None,
            )
        };
        if result.is_ok() || driver == D3D_DRIVER_TYPE_WARP {
            result?;
            break;
        }
    }
    let device = output.ok_or_else(unavailable)?;
    unsafe {
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
    }
    Ok(device)
}

fn dimensions(size: SizeInt32) -> Result<(u32, u32)> {
    if size.Width <= 0 || size.Height <= 0 {
        return Err(unavailable());
    }
    let (w, h) = (size.Width as u32, size.Height as u32);
    if w.max(h) > 16384 || u64::from(w) * u64::from(h) > 40_000_000 {
        return Err(tr!(
            "録画対象のウィンドウが大きすぎます",
            "The window is too large to record."
        )
        .into());
    }
    Ok((w, h))
}

impl Stream {
    pub(super) fn open(target: Target, spec: Spec, pool: FrameBufferPool) -> Result<Self> {
        let factory = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { factory.CreateForWindow(hwnd(target))? };
        bounds(target).ok_or_else(unavailable)?;
        let input = item.Size()?;
        dimensions(input)?;
        let device = device()?;
        let context = unsafe { device.GetImmediateContext()? };
        let dxgi = device.cast::<IDXGIDevice>()?;
        let graphics: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let frames = Direct3D11CaptureFramePool::CreateFreeThreaded(&graphics, FORMAT, 2, input)?;
        let session = frames.CreateCaptureSession(&item)?;
        // 古い Windows ではポインターが常に含まれる。非表示を指定したときは勝手に映さない。
        if let Err(error) = session.SetIsCursorCaptureEnabled(spec.cursor) {
            if !spec.cursor {
                return Err(error.into());
            }
        }
        let (stop, closed) = mpsc::sync_channel(1);
        let closed_token = item.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(
            move |_, _| {
                let _ = stop.try_send(());
                Ok(())
            },
        ))?;
        let (tx, ready) = mpsc::sync_channel(1);
        let token = frames.FrameArrived(
            &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }),
        )?;
        let stream = Self {
            item,
            closed_token,
            closed,
            session,
            frames,
            token,
            ready,
            graphics,
            device,
            context,
            staging: None,
            scratch: Vec::new(),
            input,
            size: spec.size,
            pool,
            interval: Duration::from_secs_f64(1. / f64::from(spec.fps)),
            next: Instant::now(),
        };
        stream.session.StartCapture()?;
        Ok(stream)
    }

    pub(super) fn next_frame(&mut self) -> Result<Option<RgbaImage>> {
        if self.closed.try_recv().is_ok() {
            return Err(unavailable());
        }
        let wait = Duration::from_millis(40);
        let delay = self.next.saturating_duration_since(Instant::now());
        if !delay.is_zero() {
            std::thread::sleep(delay.min(wait));
            if delay > wait {
                return Ok(None);
            }
        }
        match self.ready.recv_timeout(wait) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => {
                self.item.Size()?;
                unsafe {
                    self.device.GetDeviceRemovedReason()?;
                }
                return Ok(None);
            }
            Err(_) => return Err(unavailable()),
        }
        // 信号が重なったときは古いフレームを捨てる。空の場合は WinRT が null を返す。
        let mut latest = None;
        for _ in 0..2 {
            match self.frames.TryGetNextFrame() {
                Ok(frame) => latest = Some(frame),
                Err(e) if e.code() == windows::core::Error::empty().code() => break,
                Err(e) => return Err(e.into()),
            }
        }
        let Some(frame) = latest else {
            return Ok(None);
        };
        let size = frame.ContentSize()?;
        dimensions(size)?;
        if size != self.input {
            // サイズが変わった最初のフレームには古い領域や欠けた部分があるので送らない。
            frame.Close()?;
            self.frames.Recreate(&self.graphics, FORMAT, 2, size)?;
            self.input = size;
            self.staging = None;
            self.scratch = Vec::new();
            return Ok(None);
        }
        self.next = Instant::now() + self.interval;
        let image = self.read(&frame)?;
        frame.Close()?;
        let (w, h) = self.size;
        let (x, y, fw, fh) = fit(image.dimensions(), self.size);
        if image.dimensions() == self.size {
            return Ok(Some(image));
        }
        let resized = crate::recording::resize::shrink(&image, (fw, fh), &self.pool);
        self.scratch = image.into_raw();
        if (fw, fh) == self.size {
            return Ok(Some(resized));
        }
        let mut canvas = RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
        image::imageops::replace(&mut canvas, &resized, x.into(), y.into());
        self.pool.recycle(resized.into_raw());
        Ok(Some(canvas))
    }

    fn read(&mut self, frame: &Direct3D11CaptureFrame) -> Result<RgbaImage> {
        let source = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?;
        let texture: ID3D11Texture2D = unsafe { source.GetInterface()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            texture.GetDesc(&mut desc);
        }
        let (w, h) = dimensions(self.input)?;
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || (desc.Width, desc.Height) != (w, h) {
            return Err(tr!("録画フレームの形式が不正です", "Invalid video frame format.").into());
        }
        if self.staging.is_none() {
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            unsafe {
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut self.staging))?;
            }
        }
        let staging = self.staging.as_ref().ok_or_else(unavailable)?;
        let len = (w * h * 4) as usize;
        // 4K などの縮小元は、出力用バッファーと別に 1 枚分を使い回す。
        let mut pixels = if (w, h) == self.size {
            self.pool.take(len)
        } else {
            std::mem::take(&mut self.scratch)
        };
        pixels.resize(len, 0);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopyResource(staging, &texture);
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            if mapped.pData.is_null() || mapped.RowPitch < w * 4 {
                self.context.Unmap(staging, 0);
                return Err(unavailable());
            }
            // 各行の余白は読み取らず、マップしている間に BGRA から RGBA に変換する。
            for (y, row) in pixels.chunks_exact_mut(w as usize * 4).enumerate() {
                let src = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                row.copy_from_slice(std::slice::from_raw_parts(src, row.len()));
                for pixel in row.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                    pixel[3] = 255;
                }
            }
            self.context.Unmap(staging, 0);
        }
        RgbaImage::from_raw(w, h, pixels).ok_or_else(unavailable)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.frames.RemoveFrameArrived(self.token);
        let _ = self.session.Close();
        let _ = self.frames.Close();
    }
}
