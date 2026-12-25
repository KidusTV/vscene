//! Windows Graphics Capture of a single window or monitor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use windows::core::{factory, IInspectable, Interface};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

use crate::gpu::{Gpu, Texture};

pub enum Subject {
    Window(isize),
    Monitor(isize),
}

pub struct Capture {
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    closed: Arc<AtomicBool>,
    /// The latest frame. `None` until the first one arrives.
    pub texture: Option<Texture>,
}

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 2;

fn at_least_one(s: SizeInt32) -> SizeInt32 {
    SizeInt32 { Width: s.Width.max(1), Height: s.Height.max(1) }
}

impl Capture {
    pub fn start(gpu: &Gpu, subject: Subject, cursor: bool) -> Result<Self> {
        ensure!(
            GraphicsCaptureSession::IsSupported().unwrap_or(false),
            "Windows Graphics Capture is not available on this system"
        );
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe {
            match subject {
                Subject::Window(h) => interop.CreateForWindow(HWND(h as *mut _)),
                Subject::Monitor(h) => interop.CreateForMonitor(HMONITOR(h as *mut _)),
            }
        }
        .context("this source cannot be captured")?;

        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)? }.cast()?;
        let pool_size = at_least_one(item.Size()?);
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, pool_size)?;
        let session = pool.CreateCaptureSession(&item)?;
        // Both need newer Windows versions than capture itself, so failing is fine.
        let _ = session.SetIsCursorCaptureEnabled(cursor);
        let _ = session.SetIsBorderRequired(false);

        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        item.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            flag.store(true, Ordering::Relaxed);
            Ok(())
        }))?;
        session.StartCapture()?;
        Ok(Self { device, pool, session, pool_size, closed, texture: None })
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// Takes the newest pending frame, dropping older ones. Returns whether there was one.
    pub fn update(&mut self, gpu: &Gpu) -> Result<bool> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _ = Direct3D11CaptureFrame::Close(&old);
            }
        }
        let Some(frame) = newest else { return Ok(false) };
        let content = at_least_one(frame.ContentSize()?);
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let source: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        // After a resize the first frame still has the old buffer size.
        let (w, h) = (desc.Width.min(content.Width as u32), desc.Height.min(content.Height as u32));

        if self.texture.as_ref().is_none_or(|t| (t.width, t.height) != (w, h)) {
            self.texture = Some(gpu.texture(w, h, true, None)?);
        }
        let texture = self.texture.as_ref().context("just created")?;
        {
            let ctx = gpu.context();
            let area = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            unsafe {
                ctx.CopySubresourceRegion(&texture.raw, 0, 0, 0, 0, &source, 0, Some(&area));
                ctx.GenerateMips(&texture.srv);
            }
        }
        frame.Close()?;
        if content != self.pool_size {
            self.pool.Recreate(&self.device, FORMAT, BUFFERS, content)?;
            self.pool_size = content;
        }
        Ok(true)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
