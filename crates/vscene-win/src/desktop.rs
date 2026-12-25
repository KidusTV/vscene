//! Lists windows and monitors and resolves the selectors stored in scenes.

use anyhow::Context;
use serde::Serialize;
use vscene_core::Source;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Serialize)]
pub struct WindowInfo {
    pub title: String,
    pub process: String,
    pub pid: u32,
    #[serde(skip)]
    pub hwnd: isize,
}

#[derive(Clone, Debug, Serialize)]
pub struct MonitorInfo {
    /// Stable across restarts, unlike `device`.
    pub id: String,
    /// `DISPLAY1`, `DISPLAY2`, ...
    pub device: String,
    pub name: String,
    pub adapter: String,
    pub primary: bool,
    /// Whether the adapter looks like a virtual display driver.
    pub is_virtual: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub handle: isize,
}

impl MonitorInfo {
    /// Whether this is the screen that vscene brings along.
    pub fn is_own(&self) -> bool {
        self.adapter == crate::own_screen::ADAPTER
    }

    /// Left, top, right, bottom.
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.x + self.width as i32, self.y + self.height as i32)
    }

    pub fn label(&self) -> String {
        let tag = match (self.primary, self.is_virtual) {
            (true, _) => " (primary)",
            (_, true) => " (virtual)",
            _ => "",
        };
        format!("{}: {} {}x{}{tag}", self.device, self.name, self.width, self.height)
    }
}

pub(crate) fn from_wide(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default())
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().map(str::to_string)
    }
}

/// Visible top-level windows of other processes, front to back.
pub fn windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<HWND>) };
        out.push(hwnd);
        TRUE
    }
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut handles as isize));
    }
    let own = std::process::id();
    handles
        .into_iter()
        .filter_map(|hwnd| unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return None;
            }
            let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
            if ex.contains(WS_EX_TOOLWINDOW) {
                return None;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            if cloaked != 0 {
                return None;
            }
            let mut buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut buf);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if len == 0 || pid == own {
                return None;
            }
            Some(WindowInfo {
                title: from_wide(&buf),
                process: process_name(pid).unwrap_or_default(),
                pid,
                hwnd: hwnd.0 as isize,
            })
        })
        .collect()
}

/// Size of a window as a capture sees it. For a minimised window, the size it returns to.
pub fn window_size(window: &WindowInfo) -> Option<(u32, u32)> {
    let hwnd = HWND(window.hwnd as *mut _);
    let mut r = RECT::default();
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(hwnd, &mut p).ok()?;
            r = p.rcNormalPosition;
        } else {
            let size = size_of::<RECT>() as u32;
            DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size)
                .or_else(|_| GetWindowRect(hwnd, &mut r))
                .ok()?;
        }
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 0 && h > 0).then_some((w as u32, h as u32))
}

/// The current size of a picture source, if it has one and is available.
pub fn source_size(source: &Source) -> Option<(u32, u32)> {
    match source {
        Source::Window { window_selector, process, .. } => {
            window_size(find_window(&windows(), window_selector, process)?)
        }
        Source::Monitor { monitor_selector, .. } => {
            find_monitor(&monitors(), monitor_selector).map(|m| (m.width, m.height))
        }
        Source::Image { path } => image::image_dimensions(path).ok(),
        _ => None,
    }
}

/// Prefers an exact title over a title that merely contains the selector.
pub fn find_window<'a>(windows: &'a [WindowInfo], title: &str, process: &str) -> Option<&'a WindowInfo> {
    let (title, process) = (title.trim().to_lowercase(), process.trim().to_lowercase());
    if title.is_empty() && process.is_empty() {
        return None;
    }
    let matches = |w: &&WindowInfo| {
        (process.is_empty() || w.process.to_lowercase() == process) && w.title.to_lowercase().contains(&title)
    };
    windows.iter().filter(matches).find(|w| w.title.to_lowercase() == title).or_else(|| windows.iter().find(matches))
}

/// Hides a window of this process from every capture, or shows it again. It stays visible on the
/// screen itself.
/// Lets the title bar blend in with the editor. Windows 10 ignores the color.
pub fn set_title_bar_color(hwnd: HWND, [r, g, b]: [u8; 3]) {
    let color = u32::from_le_bytes([r, g, b, 0]);
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&raw const color).cast(), 4) };
}

pub fn set_hidden_from_capture(hwnd: HWND, hidden: bool) -> anyhow::Result<()> {
    let affinity = if hidden { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    unsafe { SetWindowDisplayAffinity(hwnd, affinity) }.context("changing the capture visibility of the editor")
}

fn display_device(name: PCWSTR, index: u32, flags: u32) -> Option<DISPLAY_DEVICEW> {
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    unsafe { EnumDisplayDevicesW(name, index, &mut dd, flags) }.as_bool().then_some(dd)
}

/// Device path and adapter name of every possible screen, including those that are switched off.
pub fn adapters() -> Vec<(String, String)> {
    let all = (0..).map_while(|i| display_device(PCWSTR::null(), i, 0));
    all.map(|a| (from_wide(&a.DeviceName), from_wide(&a.DeviceString))).collect()
}

pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<HMONITOR>) };
        out.push(m);
        TRUE
    }
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    const MONITORINFOF_PRIMARY: u32 = 1;
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize));
    }
    let adapters = adapters();
    let mut out: Vec<MonitorInfo> = handles
        .into_iter()
        .filter_map(|handle| {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) }.as_bool() {
                return None;
            }
            let path = from_wide(&info.szDevice);
            let device = path.trim_start_matches(r"\\.\").to_string();
            let adapter =
                adapters.iter().find(|(device, _)| *device == path).map(|(_, name)| name.clone()).unwrap_or_default();
            let monitor = display_device(PCWSTR(info.szDevice.as_ptr()), 0, EDD_GET_DEVICE_INTERFACE_NAME);
            let (name, id) = monitor.map(|m| (from_wide(&m.DeviceString), from_wide(&m.DeviceID))).unwrap_or_default();
            let r = info.monitorInfo.rcMonitor;
            let lower = adapter.to_lowercase();
            Some(MonitorInfo {
                id: if id.is_empty() { device.clone() } else { id },
                name: if name.is_empty() { "Monitor".into() } else { name },
                is_virtual: ["virtual", "indirect", "iddsample", "parsec"].iter().any(|k| lower.contains(k)),
                device,
                adapter,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                x: r.left,
                y: r.top,
                width: (r.right - r.left) as u32,
                height: (r.bottom - r.top) as u32,
                handle: handle.0 as isize,
            })
        })
        .collect();
    out.sort_by(|a, b| (a.device.len(), &a.device).cmp(&(b.device.len(), &b.device)));
    out
}

/// Accepts `primary`, `virtual`, a device such as `DISPLAY2`, a stable id, or part of a name.
pub fn find_monitor<'a>(monitors: &'a [MonitorInfo], selector: &str) -> Option<&'a MonitorInfo> {
    let s = selector.trim().to_lowercase();
    match s.as_str() {
        "" => None,
        "primary" => monitors.iter().find(|m| m.primary),
        "virtual" => monitors.iter().find(|m| m.is_own()).or_else(|| monitors.iter().find(|m| m.is_virtual)),
        _ => monitors
            .iter()
            .find(|m| m.id.to_lowercase() == s || m.device.to_lowercase() == s.trim_start_matches(r"\\.\"))
            .or_else(|| monitors.iter().find(|m| m.name.to_lowercase().contains(&s))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_matching() {
        let w =
            |title: &str, process: &str| WindowInfo { title: title.into(), process: process.into(), pid: 0, hwnd: 0 };
        let all = [w("Notes - Editor", "a.exe"), w("Editor", "b.exe"), w("Game", "Game.exe")];
        assert_eq!(find_window(&all, "editor", "").unwrap().process, "b.exe");
        assert_eq!(find_window(&all, "edit", "").unwrap().process, "a.exe");
        assert_eq!(find_window(&all, "", "game.EXE").unwrap().title, "Game");
        assert!(find_window(&all, "Game", "a.exe").is_none());
        assert!(find_window(&all, " ", "").is_none());
    }
}
