//! vscene's own screen: a virtual monitor that other programs can share like a real one.
//!
//! The monitor comes from the bundled Virtual Display Driver. Installing it needs administrator
//! rights once. Afterwards the screen is only part of the desktop while an output uses it, and the
//! mouse is kept out of it, because nobody could see it there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use windows::core::{w, BOOL, HSTRING};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{POINT, WIN32_ERROR};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};

use crate::desktop::{self, MonitorInfo};

pub const ADAPTER: &str = "Virtual Display Driver";
/// The output that uses the screen.
pub const OUTPUT: &str = "monitor:virtual";
const HARDWARE_ID: &str = r"Root\MttVDD";
/// Fixed by the driver.
const SETTINGS_DIR: &str = r"C:\VirtualDisplayDriver";

const FILES: [(&str, &[u8]); 3] = [
    ("MttVDD.inf", include_bytes!("../driver/MttVDD.inf")),
    ("MttVDD.cat", include_bytes!("../driver/MttVDD.cat")),
    ("MttVDD.dll", include_bytes!("../driver/MttVDD.dll")),
];
const SETTINGS: &str = include_str!("../driver/vdd_settings.xml");

/// Whether the driver is there and running, even if the screen is switched off.
pub fn installed() -> bool {
    desktop::adapters().iter().any(|(_, name)| name == ADAPTER)
}

struct DeviceList(HDEVINFO);

impl Drop for DeviceList {
    fn drop(&mut self) {
        let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn new_device() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() }
}

/// The sizes that the screen can have at the moment.
pub fn sizes() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for device in own_devices() {
        let device = HSTRING::from(device);
        for i in 0.. {
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            if !unsafe { EnumDisplaySettingsW(&device, ENUM_DISPLAY_SETTINGS_MODE(i), &mut mode) }.as_bool() {
                break;
            }
            out.push((mode.dmPelsWidth, mode.dmPelsHeight));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether [`install`] has to run before the screen can have this size.
pub fn needs_setup(size: (u32, u32)) -> bool {
    !sizes().contains(&size)
}

fn settings_dir() -> PathBuf {
    let mut buf = [0u16; 512];
    let mut len = size_of_val(&buf) as u32;
    let (key, value) = (w!(r"SOFTWARE\MikeTheTech\VirtualDisplayDriver"), w!("VDDPATH"));
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    let dir = desktop::from_wide(&buf);
    if r.is_ok() && !dir.is_empty() {
        dir.into()
    } else {
        SETTINGS_DIR.into()
    }
}

/// Adds a size to the settings of the driver, but keeps everything else in them.
fn with_size(settings: &str, (w, h): (u32, u32)) -> Option<String> {
    let compact: String = settings.split_whitespace().collect();
    if compact.contains(&format!("<width>{w}</width><height>{h}</height>")) {
        return Some(settings.into());
    }
    let at = settings.find("</resolutions>")?;
    let entry =
        format!("<resolution><width>{w}</width><height>{h}</height><refresh_rate>60</refresh_rate></resolution>\n    ");
    Some(format!("{}{entry}{}", &settings[..at], &settings[at..]))
}

/// Installs the driver if it is missing, and makes sure that the screen can have this size. Needs
/// administrator rights. For the driver, Windows asks whether to trust the publisher.
pub fn install(size: (u32, u32)) -> Result<()> {
    let dir = settings_dir();
    let file = dir.join("vdd_settings.xml");
    let current = std::fs::read_to_string(&file).ok();
    let settings = current
        .as_deref()
        .and_then(|s| with_size(s, size))
        .or_else(|| with_size(SETTINGS, size))
        .context("the driver settings are damaged")?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&file, settings).context("writing the driver settings")?;
    if installed() {
        restart()?;
    } else {
        install_driver()?;
    }
    let end = Instant::now() + Duration::from_secs(20);
    while needs_setup(size) {
        if Instant::now() > end {
            bail!("the screen is set up, but Windows does not offer it yet. Restarting the computer may help");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// The driver reads its settings only when it starts.
fn restart() -> Result<()> {
    let (list, found) = devices()?;
    for device in found {
        let params = SP_PROPCHANGE_PARAMS {
            ClassInstallHeader: SP_CLASSINSTALL_HEADER {
                cbSize: size_of::<SP_CLASSINSTALL_HEADER>() as u32,
                InstallFunction: DIF_PROPERTYCHANGE,
            },
            StateChange: DICS_PROPCHANGE,
            Scope: DICS_FLAG_CONFIGSPECIFIC,
            HwProfile: 0,
        };
        let size = size_of::<SP_PROPCHANGE_PARAMS>() as u32;
        unsafe {
            SetupDiSetClassInstallParamsW(list.0, Some(&device), Some(&params.ClassInstallHeader), size)?;
            SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, list.0, Some(&device)).context("restarting the driver")?;
        }
    }
    Ok(())
}

fn install_driver() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("vscene-driver-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let result = install_from(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn install_from(dir: &Path) -> Result<()> {
    for (name, data) in FILES {
        std::fs::write(dir.join(name), data)?;
    }
    unsafe {
        // Left over from an earlier attempt, or disabled by the user.
        let exists = !devices()?.1.is_empty();
        let list = DeviceList(SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_DISPLAY), None)?);
        let mut device = new_device();
        if !exists {
            SetupDiCreateDeviceInfoW(
                list.0,
                w!("Display"),
                &GUID_DEVCLASS_DISPLAY,
                None,
                None,
                DICD_GENERATE_ID,
                Some(&mut device),
            )?;
            // A list of strings, so it ends with an empty one.
            let id: Vec<u8> = HARDWARE_ID.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes).collect();
            SetupDiSetDeviceRegistryPropertyW(list.0, &mut device, SPDRP_HARDWAREID, Some(&id))?;
            SetupDiCallClassInstaller(DIF_REGISTERDEVICE, list.0, Some(&device)).context("creating the device")?;
        }
        let inf = HSTRING::from(dir.join(FILES[0].0).as_path());
        let mut reboot = BOOL(0);
        let result = UpdateDriverForPlugAndPlayDevicesW(
            None,
            &HSTRING::from(HARDWARE_ID),
            &inf,
            INSTALLFLAG_FORCE,
            Some(&mut reboot),
        );
        if result.is_err() && !exists {
            let _ = SetupDiCallClassInstaller(DIF_REMOVE, list.0, Some(&device));
        }
        result.context("installing the display driver")
    }
}

/// All devices that use the driver.
fn devices() -> Result<(DeviceList, Vec<SP_DEVINFO_DATA>)> {
    unsafe {
        let list = DeviceList(SetupDiGetClassDevsW(
            Some(&GUID_DEVCLASS_DISPLAY),
            None,
            None,
            SETUP_DI_GET_CLASS_DEVS_FLAGS(0),
        )?);
        let mut found = Vec::new();
        for i in 0.. {
            let mut device = new_device();
            if SetupDiEnumDeviceInfo(list.0, i, &mut device).is_err() {
                break;
            }
            let mut id = [0u8; 512];
            if SetupDiGetDeviceRegistryPropertyW(list.0, &device, SPDRP_HARDWAREID, None, Some(&mut id), None).is_ok() {
                let id: Vec<u16> = id.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
                if desktop::from_wide(&id).eq_ignore_ascii_case(HARDWARE_ID) {
                    found.push(device);
                }
            }
        }
        Ok((list, found))
    }
}

/// Removes the screen from Windows. Needs administrator rights.
pub fn uninstall() -> Result<()> {
    let (list, found) = devices()?;
    for device in found {
        unsafe { DiUninstallDevice(Default::default(), list.0, &device, 0, None) }.context("removing the screen")?;
    }
    Ok(())
}

type Rect = (i32, i32, i32, i32);

/// Finds a place for the screen where it touches the others only at a corner, so that the mouse
/// does not wander into it. Windows does not allow a gap between screens.
fn place(others: &[Rect], (w, h): (i32, i32)) -> (i32, i32) {
    let corners = others.iter().flat_map(|&(l, t, r, b)| [(r, b), (r, t - h), (l - w, b), (l - w, t - h)]);
    let free = |&(x, y): &(i32, i32)| {
        // Neither overlapping nor sharing an edge.
        others.iter().all(|&(l, t, r, b)| {
            let (dx, dy) = ((x + w).min(r) - x.max(l), (y + h).min(b) - y.max(t));
            dx < 0 || dy < 0 || (dx == 0 && dy == 0)
        })
    };
    let beside = || (others.iter().map(|r| r.2).max().unwrap_or(0), others.iter().map(|r| r.1).min().unwrap_or(0));
    corners.into_iter().find(free).unwrap_or_else(beside)
}

fn source_device(path: &DISPLAYCONFIG_PATH_INFO) -> String {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    name.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
    name.header.adapterId = path.sourceInfo.adapterId;
    name.header.id = path.sourceInfo.id;
    unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
    desktop::from_wide(&name.viewGdiDeviceName)
}

struct Layout {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}

impl Layout {
    fn current() -> Result<Self> {
        for _ in 0..5 {
            let (mut p, mut m) = (0, 0);
            unsafe {
                GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut p, &mut m).ok()?;
                let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); p as usize];
                let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
                let r = QueryDisplayConfig(QDC_ALL_PATHS, &mut p, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None);
                if r.is_ok() {
                    paths.truncate(p as usize);
                    modes.truncate(m as usize);
                    return Ok(Self { paths, modes });
                }
            }
        }
        bail!("Windows keeps changing the screen layout")
    }

    /// The active paths for which `keep` holds, with only the modes they need.
    fn active(&self, keep: impl Fn(&DISPLAYCONFIG_PATH_INFO) -> bool) -> Self {
        let mut out = Self { paths: Vec::new(), modes: Vec::new() };
        let mut moved = HashMap::new();
        for p in self.paths.iter().filter(|p| p.flags & DISPLAYCONFIG_PATH_ACTIVE != 0 && keep(p)) {
            let mut p = *p;
            let mut take = |i: &mut u32| {
                if let Some(mode) = self.modes.get(*i as usize) {
                    *i = *moved.entry(*i).or_insert_with(|| {
                        out.modes.push(*mode);
                        out.modes.len() as u32 - 1
                    });
                }
            };
            unsafe {
                take(&mut p.sourceInfo.Anonymous.modeInfoIdx);
                take(&mut p.targetInfo.Anonymous.modeInfoIdx);
            }
            out.paths.push(p);
        }
        out
    }

    fn apply(&self) -> Result<()> {
        let flags = SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE;
        let r = unsafe { SetDisplayConfig(Some(&self.paths), Some(&self.modes), flags) };
        WIN32_ERROR(r as u32).ok().context("changing the screen layout")
    }
}

fn own_devices() -> Vec<String> {
    desktop::adapters().into_iter().filter(|(_, name)| name == ADAPTER).map(|(device, _)| device).collect()
}

/// Extends the desktop to the screen, like "Extend" after Win+P but only for this one.
fn attach(size: (u32, u32), monitors: &[MonitorInfo]) -> Result<()> {
    let own = own_devices();
    let layout = Layout::current()?;
    let is_own = |p: &DISPLAYCONFIG_PATH_INFO| own.contains(&source_device(p));
    let mut new = layout.active(|p| !is_own(p));
    let mut path = *layout
        .paths
        .iter()
        .filter(|p| p.targetInfo.targetAvailable.as_bool() && is_own(p))
        .max_by_key(|p| p.flags & DISPLAYCONFIG_PATH_ACTIVE)
        .context("Windows does not list vscene's screen")?;

    let others: Vec<Rect> = monitors.iter().filter(|m| !m.is_own()).map(MonitorInfo::rect).collect();
    let (x, y) = place(&others, (size.0 as i32, size.1 as i32));
    let mut mode = DISPLAYCONFIG_MODE_INFO {
        infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
        id: path.sourceInfo.id,
        adapterId: path.sourceInfo.adapterId,
        ..Default::default()
    };
    mode.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE {
        width: size.0,
        height: size.1,
        pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP,
        position: windows::Win32::Foundation::POINTL { x, y },
    };
    path.flags = DISPLAYCONFIG_PATH_ACTIVE;
    path.sourceInfo.Anonymous.modeInfoIdx = new.modes.len() as u32;
    path.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
    path.targetInfo.rotation = DISPLAYCONFIG_ROTATION_IDENTITY;
    path.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
    path.targetInfo.refreshRate = Default::default();
    path.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED;
    new.modes.push(mode);
    new.paths.push(path);
    new.apply()
}

/// Takes the screen out of the desktop. The driver stays installed.
fn detach() -> Result<()> {
    let own = own_devices();
    let layout = Layout::current()?;
    let count = layout.active(|_| true).paths.len();
    let rest = layout.active(|p| !own.contains(&source_device(p)));
    // Never switch off the only screen.
    if rest.paths.is_empty() || rest.paths.len() == count {
        return Ok(());
    }
    rest.apply()
}

/// The size itself if possible, otherwise one with a similar shape and area.
fn closest(sizes: &[(u32, u32)], (w, h): (u32, u32)) -> Option<(u32, u32)> {
    let distance = |s: &&(u32, u32)| s.0.abs_diff(w) + s.1.abs_diff(h);
    sizes.iter().min_by_key(distance).copied()
}

/// Switches the screen on and off as outputs need it.
pub struct OwnScreen {
    /// Exists while vscene uses the screen, so that it is switched off after a crash.
    marker: PathBuf,
    active: Option<(u32, u32)>,
    /// The size that the screen was given, which can differ from the wanted one.
    size: Option<(u32, u32)>,
    next_try: Instant,
    outside: Option<POINT>,
    pub error: Option<String>,
}

impl OwnScreen {
    pub fn new(data_dir: &Path) -> Self {
        let marker = data_dir.join("own-screen-in-use");
        let active = marker.exists().then_some((0, 0));
        Self { marker, active, size: None, next_try: Instant::now(), outside: None, error: None }
    }

    /// Returns whether the screen layout changed.
    pub fn update(&mut self, wanted: Option<(u32, u32)>, monitors: &[MonitorInfo], now: Instant) -> bool {
        let size = monitors.iter().find(|m| m.is_own()).map(|m| (m.width, m.height));
        let settled = match wanted {
            Some(_) => self.active == wanted && size == self.size,
            None => self.active.is_none(),
        };
        if settled || (self.active == wanted && now < self.next_try) || (self.error.is_some() && now < self.next_try) {
            return false;
        }
        self.next_try = now + Duration::from_secs(5);
        let result = match wanted {
            Some(_) if !installed() => {
                // Another virtual monitor may still serve as output.
                self.active = None;
                return false;
            }
            Some(size) => {
                let _ = std::fs::write(&self.marker, "");
                self.size = closest(&sizes(), size);
                attach(self.size.unwrap_or(size), monitors)
            }
            None => detach().map(|()| {
                let _ = std::fs::remove_file(&self.marker);
            }),
        };
        self.error = result.as_ref().err().map(|e| format!("{e:#}"));
        if result.is_ok() {
            self.active = wanted;
        }
        true
    }

    /// Puts the mouse back if it got into the screen. Checking is enough, because the screen is
    /// only reachable through a corner; a hook would slow down every mouse movement.
    pub fn guard_mouse(&mut self, monitors: &[MonitorInfo]) {
        let Some((l, t, r, b)) = self.active.and_then(|_| monitors.iter().find(|m| m.is_own())).map(MonitorInfo::rect)
        else {
            return;
        };
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            return;
        }
        if !(l..r).contains(&p.x) || !(t..b).contains(&p.y) {
            self.outside = Some(p);
            return;
        }
        let back = self.outside.or_else(|| {
            let m = monitors.iter().find(|m| m.primary && !m.is_own())?;
            Some(POINT { x: m.x + m.width as i32 / 2, y: m.y + m.height as i32 / 2 })
        });
        if let Some(p) = back {
            let _ = unsafe { SetCursorPos(p.x, p.y) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touches_other_screens_only_at_a_corner() {
        let full_hd = (1920, 1080);
        assert_eq!(place(&[(0, 0, 1920, 1080)], full_hd), (1920, 1080));
        for others in [
            vec![(0, 0, 1920, 1080), (1920, 0, 3840, 1080), (-1080, -300, 0, 1620)],
            vec![(0, 0, 2560, 1440), (2560, 200, 4480, 1280)],
        ] {
            let (x, y) = place(&others, full_hd);
            for (l, t, r, b) in others {
                let (dx, dy) = ((x + 1920).min(r) - x.max(l), (y + 1080).min(b) - y.max(t));
                assert!(dx < 0 || dy < 0 || (dx, dy) == (0, 0), "({x}, {y}) shares an edge");
            }
        }
        assert_eq!(place(&[], full_hd), (0, 0));
    }

    #[test]
    fn adds_missing_sizes_to_the_settings() {
        assert_eq!(with_size(SETTINGS, (1280, 720)).unwrap(), SETTINGS);
        let more = with_size(SETTINGS, (1000, 700)).unwrap();
        assert!(more.contains("<width>1000</width><height>700</height>"));
        assert_eq!(with_size(&more, (1000, 700)).unwrap(), more);
        assert!(with_size("broken", (1000, 700)).is_none());
        assert_eq!(closest(&[(800, 600), (1920, 1080), (1280, 720)], (1300, 700)), Some((1280, 720)));
    }
}
