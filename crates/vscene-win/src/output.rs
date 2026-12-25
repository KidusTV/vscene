//! Win32 windows that show a rendered display. They live on the engine thread.

use std::cell::RefCell;
use std::collections::HashMap;

use anyhow::{Context, Result};
use vscene_core::geometry::Rect;
use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::desktop::MonitorInfo;
use crate::gpu::{Gpu, Quad, Target};

const CLASS: windows::core::PCWSTR = w!("vscene.output");

pub struct OutputWindow {
    hwnd: HWND,
    swapchain: Option<IDXGISwapChain1>,
    rtv: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
    /// Position on the monitor in exclusive use, `None` for a normal window.
    pub monitor: Option<(i32, i32, u32, u32)>,
}

/// Bit in the window's user data: the user asked to close it.
const CLOSE_REQUESTED: isize = 1;
/// Bit in the window's user data: the content was invalidated.
const REPAINT: isize = 2;
/// Posted by the window to itself after Windows minimised it.
const WM_PARK: u32 = WM_APP + 1;

thread_local! {
    /// Windows that are out of the way, and where they belong.
    static PARKED: RefCell<HashMap<isize, RECT>> = RefCell::default();
}

/// Stands in for minimising. Windows stops delivering pictures of a minimised window, which would
/// freeze a stream, so the window moves next to the screens instead and keeps its size.
unsafe fn park(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let covers_monitor = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32).contains(WS_EX_TOOLWINDOW);
        let mut r = RECT::default();
        if covers_monitor
            || PARKED.with_borrow(|p| p.contains_key(&(hwnd.0 as isize)))
            || GetWindowRect(hwnd, &mut r).is_err()
        {
            return;
        }
        let was_active = GetForegroundWindow() == hwnd;
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 100;
        let flags = SWP_NOSIZE | SWP_NOACTIVATE;
        if SetWindowPos(hwnd, Some(HWND_BOTTOM), x, r.top, 0, 0, flags).is_err() {
            return;
        }
        PARKED.with_borrow_mut(|p| p.insert(hwnd.0 as isize, r));
        if was_active {
            // As with minimising, the window below becomes active. It must not stay this one,
            // or a click on the taskbar button would not activate it again.
            let mut next = GetTopWindow(None);
            while let Ok(h) = next {
                if h != hwnd && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && GetWindowTextLengthW(h) > 0 {
                    let _ = SetForegroundWindow(h);
                    break;
                }
                next = GetWindow(h, GW_HWNDNEXT);
            }
        }
    }
}

unsafe fn unpark(hwnd: HWND) {
    let Some(mut r) = PARKED.with_borrow_mut(|p| p.remove(&(hwnd.0 as isize))) else { return };
    unsafe {
        if MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() {
            (r.left, r.top) = (80, 80); // its monitor is gone
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, 0, 0, SWP_NOSIZE);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let set = |flag| {
            let v = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, v | flag);
        };
        match msg {
            WM_CLOSE => {
                set(CLOSE_REQUESTED);
                LRESULT(0)
            }
            WM_PAINT => {
                set(REPAINT);
                let _ = ValidateRect(Some(hwnd), None);
                LRESULT(0)
            }
            WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_MINIMIZE => {
                park(hwnd);
                LRESULT(0)
            }
            // Minimised without asking, for example by "Show desktop".
            WM_SIZE if wp.0 as u32 == SIZE_MINIMIZED => {
                let _ = PostMessageW(Some(hwnd), WM_PARK, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_PARK => {
                park(hwnd);
                LRESULT(0)
            }
            // Clicked in the taskbar or chosen with Alt+Tab.
            WM_ACTIVATE if wp.0 as u32 & 0xFFFF != WA_INACTIVE => {
                unpark(hwnd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_NCDESTROY => {
                PARKED.with_borrow_mut(|p| p.remove(&(hwnd.0 as isize)));
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_LBUTTONDBLCLK => {
                toggle_fullscreen(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Switches a normal output window between borderless full screen and a regular frame.
unsafe fn toggle_fullscreen(hwnd: HWND) {
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
        if WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32).contains(WS_EX_TOOLWINDOW) {
            return; // already covers a monitor
        }
        let (style, area) = if style.contains(WS_CAPTION) {
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
            // The minimise box makes a click on the taskbar button work in full screen, too.
            (WS_POPUP | WS_VISIBLE | WS_SYSMENU | WS_MINIMIZEBOX, mi.rcMonitor)
        } else {
            (WS_OVERLAPPEDWINDOW | WS_VISIBLE, RECT { left: 80, top: 80, right: 1360, bottom: 840 })
        };
        SetWindowLongPtrW(hwnd, GWL_STYLE, style.0 as isize);
        let _ = SetWindowPos(
            hwnd,
            None,
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

impl OutputWindow {
    /// Opens a normal window, or covers `monitor` completely.
    pub fn open(title: &str, canvas: (u32, u32), monitor: Option<&MonitorInfo>) -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            // Registering the same class again fails harmlessly.
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: LoadIconW(Some(instance), windows::core::PCWSTR(1 as _)).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            });
            let (style, ex, x, y, w, h) = match monitor {
                Some(m) => (
                    WS_POPUP,
                    WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    m.x,
                    m.y,
                    m.width as i32,
                    m.height as i32,
                ),
                None => {
                    // As large as fits comfortably, with the canvas' aspect ratio.
                    let sw = GetSystemMetrics(SM_CXSCREEN) as f32 * 0.7;
                    let sh = GetSystemMetrics(SM_CYSCREEN) as f32 * 0.7;
                    let k = (sw / canvas.0 as f32).min(sh / canvas.1 as f32).min(1.0);
                    let mut r = RECT {
                        right: (canvas.0 as f32 * k) as i32,
                        bottom: (canvas.1 as f32 * k) as i32,
                        ..Default::default()
                    };
                    AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0))?;
                    (
                        WS_OVERLAPPEDWINDOW,
                        WINDOW_EX_STYLE(0),
                        CW_USEDEFAULT,
                        CW_USEDEFAULT,
                        r.right - r.left,
                        r.bottom - r.top,
                    )
                }
            };
            let hwnd =
                CreateWindowExW(ex, CLASS, &HSTRING::from(title), style, x, y, w, h, None, None, Some(instance), None)
                    .context("creating the output window")?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(Self {
                hwnd,
                swapchain: None,
                rtv: None,
                size: (0, 0),
                monitor: monitor.map(|m| (m.x, m.y, m.width, m.height)),
            })
        }
    }

    fn take(&self, flag: isize) -> bool {
        unsafe {
            let v = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, v & !flag);
            v & flag != 0
        }
    }

    pub fn close_requested(&self) -> bool {
        self.take(CLOSE_REQUESTED)
    }

    /// Whether the window was resized or uncovered since the last call.
    pub fn needs_paint(&self) -> bool {
        self.take(REPAINT) || self.client_size() != self.size
    }

    fn client_size(&self) -> (u32, u32) {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        if r.right == 0 || r.bottom == 0 {
            return self.size; // minimised
        }
        (r.right as u32, r.bottom as u32)
    }

    pub fn present(&mut self, gpu: &Gpu, frame: &Target) -> Result<()> {
        let size = self.client_size();
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        let ctx = gpu.context();
        unsafe {
            if self.swapchain.is_none() {
                self.swapchain = Some(create_swapchain(gpu, self.hwnd, size)?);
            } else if size != self.size {
                self.rtv = None;
                ctx.ClearState();
                let chain = self.swapchain.as_ref().context("swapchain")?;
                chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            }
            self.size = size;
            let chain = self.swapchain.as_ref().context("swapchain")?;
            if self.rtv.is_none() {
                self.rtv = Some(gpu.rtv(&chain.GetBuffer(0)?)?);
            }
            let rtv = self.rtv.as_ref().context("rtv")?;
            let t = &frame.texture;
            let (sw, sh) = (size.0 as f32, size.1 as f32);
            let k = (sw / t.width as f32).min(sh / t.height as f32);
            let (w, h) = (t.width as f32 * k, t.height as f32 * k);
            gpu.begin(&ctx, rtv, size.0, size.1, [0.0, 0.0, 0.0, 1.0]);
            let quad = Quad::new(Rect { x: (sw - w) / 2.0, y: (sh - h) / 2.0, w, h });
            gpu.draw(&ctx, size, Some(t), &quad);
            chain.Present(0, DXGI_PRESENT(0)).ok()?;
            Ok(())
        }
    }
}

impl Drop for OutputWindow {
    fn drop(&mut self) {
        self.rtv = None;
        self.swapchain = None;
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// A flip-model swapchain. The caller holds the immediate context.
pub fn create_swapchain(gpu: &Gpu, hwnd: HWND, size: (u32, u32)) -> Result<IDXGISwapChain1> {
    unsafe {
        let factory: IDXGIFactory2 = gpu.device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
        let chain = factory
            .CreateSwapChainForHwnd(
                &gpu.device,
                hwnd,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    ..Default::default()
                },
                None,
                None,
            )
            .context("creating a swapchain")?;
        factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
        Ok(chain)
    }
}
