//! Runs the real engine and checks the pixels it produces.
#![cfg(windows)]

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use vscene_core::store::Store;
use vscene_core::Config;
use vscene_win::shared::lock;
use vscene_win::{desktop, engine, pipe, Shared};

fn wine() -> bool {
    use vscene_win::windows::core::{s, w};
    use vscene_win::windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe { GetModuleHandleW(w!("ntdll.dll")).is_ok_and(|m| GetProcAddress(m, s!("wine_get_version")).is_some()) }
}

struct Running {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    dir: std::path::PathBuf,
}

impl Running {
    fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("vscene-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = Config::default();
        let d = config.displays.get_mut("main").unwrap();
        (d.width, d.height) = (320, 200);
        config.scenes.get_mut("default").unwrap().background = "#204060".into();
        config.hotkeys.privacy = String::new();
        let shared = Shared::new(Store { dir: dir.clone() }, config);
        let thread = Some(engine::spawn(shared.clone()));
        Self { shared, thread, dir }
    }

    fn run(&self, command: &str, payload: serde_json::Value) {
        self.shared.execute(command, payload).unwrap();
    }

    /// Waits until the pixel at (x, y) has roughly the expected color.
    fn expect(&self, x: usize, y: usize, rgb: [u8; 3]) {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let last = match self.shared.snapshot("main") {
                Ok(i) => {
                    let p = (y * i.width as usize + x) * 4;
                    let got = &i.rgba[p..p + 4];
                    if got[3] == 255 && got.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 3) {
                        return;
                    }
                    format!("{got:?}")
                }
                Err(e) => format!("{e:#}"),
            };
            let status = self.shared.execute("engine.status", json!({})).unwrap();
            assert!(Instant::now() < end, "({x},{y}): expected {rgb:?}, got {last}; {status:#}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        let _ = self.thread.take().unwrap().join();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn area(id: &str, source: serde_json::Value, r: [i32; 4]) -> serde_json::Value {
    let mut v = json!({ "scene": "default", "id": id, "x": r[0], "y": r[1], "width": r[2], "height": r[3] });
    v.as_object_mut().unwrap().extend(source.as_object().unwrap().clone());
    v
}

#[test]
fn composes_layers() {
    let e = Running::start("compose");
    let color = |c: &str| json!({ "source": "color", "color": c });
    e.expect(160, 100, [0x20, 0x40, 0x60]);

    // Order, opacity and rotation.
    e.run("layer.add", area("red", color("#FF0000"), [0, 0, 100, 100]));
    let mut half = area("half", color("#0000FF"), [50, 0, 50, 50]);
    half["opacity"] = json!(0.5);
    e.run("layer.add", half);
    e.expect(20, 20, [255, 0, 0]);
    e.expect(75, 25, [128, 0, 128]);
    e.run("layer.update", json!({ "scene": "default", "id": "half", "visible": false }));
    e.expect(75, 25, [255, 0, 0]);
    let mut bar = area("bar", color("#00FF00"), [200, 90, 100, 20]);
    bar["rotation_deg"] = json!(90);
    e.run("layer.add", bar);
    e.expect(250, 60, [0, 255, 0]);
    e.expect(210, 100, [0x20, 0x40, 0x60]);

    // An image that is letterboxed: left half white, right half black.
    let path = e.dir.join("i.png");
    let pixels: Vec<u8> = (0..8 * 4).flat_map(|i| if i % 8 < 4 { [255; 4] } else { [0, 0, 0, 255] }).collect();
    image::save_buffer(&path, &pixels, 8, 4, image::ColorType::Rgba8).unwrap();
    e.run("layer.add", area("img", json!({ "source": "image", "path": path }), [0, 100, 80, 80]));
    e.expect(10, 140, [255, 255, 255]);
    e.expect(70, 140, [0, 0, 0]);
    e.expect(10, 110, [0x20, 0x40, 0x60]);

    // Pixelate averages what is below, blackout hides it.
    e.run("layer.add", area("redact", json!({ "source": "redact", "mode": "blackout" }), [0, 0, 60, 60]));
    e.expect(20, 20, [0, 0, 0]);
    e.run("layer.update", json!({ "scene": "default", "id": "redact", "mode": "pixelate" }));
    e.expect(20, 20, [255, 0, 0]);
    e.run("layer.update", json!({ "scene": "default", "id": "redact", "mode": "blur" }));
    e.expect(5, 5, [255, 0, 0]);

    // Privacy covers everything.
    e.shared.set_privacy(true);
    e.expect(20, 20, [15, 15, 18]);
    e.shared.set_privacy(false);
    e.expect(60, 20, [255, 0, 0]);
}

#[test]
fn draws_text() {
    let e = Running::start("text");
    let text = json!({ "source": "text", "text": "HHHH", "font": "Tahoma", "size": 90, "color": "#FFFF00" });
    e.run("layer.add", area("t", text, [0, 0, 320, 200]));
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        // Independent of the exact font: a good part of the canvas must be covered by letters.
        let image = e.shared.snapshot("main");
        let yellow =
            image.map_or(0, |i| i.rgba.as_chunks::<4>().0.iter().filter(|p| **p == [255, 255, 0, 255]).count());
        if (1000..32_000).contains(&yellow) {
            break;
        }
        assert!(Instant::now() < end, "{yellow} yellow pixels");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn opens_output_window() {
    let e = Running::start("output");
    e.run("display.configure", json!({ "id": "main", "output": "window" }));
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let s = e.shared.execute("engine.status", json!({})).unwrap();
        if s["displays"]["main"]["output"] == "window" && s["error"].is_null() {
            break;
        }
        assert!(Instant::now() < end, "{s:#}");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Resizing the canvas recreates the target while the window is open.
    e.run("display.configure", json!({ "id": "main", "width": 400, "output": "window" }));
    e.expect(390, 100, [0x20, 0x40, 0x60]);
}

#[test]
fn answers_on_the_pipe() {
    let e = Running::start("pipe");
    pipe::serve(e.shared.clone()).unwrap();
    if !wine() {
        // Wine ignores FILE_FLAG_FIRST_PIPE_INSTANCE.
        assert!(pipe::serve(e.shared.clone()).is_err(), "a second instance must not take over the pipe");
    }
    for i in 0..20 {
        let r = pipe::request("scene.create", json!({ "name": format!("S{i}") })).unwrap();
        assert_eq!(r["scene_id"], format!("s{i}"));
    }
    assert!(pipe::request("nope", json!({})).unwrap_err().to_string().contains("unknown command"));
    assert_eq!(e.shared.config().scenes.len(), 21);
}

/// A window that is hidden from captures must not show up when its monitor is captured.
#[test]
fn hides_a_window_from_monitor_capture() {
    use vscene_win::windows::core::w;
    use vscene_win::windows::Graphics::Capture::GraphicsCaptureSession;
    use vscene_win::windows::Win32::UI::WindowsAndMessaging::*;
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        eprintln!("SKIPPED: Windows Graphics Capture is not supported here");
        return;
    }
    let subject = Running::start("hidden-subject");
    subject.run("scene.update", json!({ "id": "default", "background": "#FF00FF" }));
    subject.run("display.configure", json!({ "id": "main", "name": "capture me", "output": "window" }));

    let viewer = Running::start("hidden-viewer");
    let monitor = json!({ "source": "monitor", "monitor_selector": "primary", "cursor": false });
    viewer.run("layer.add", area("m", monitor, [0, 0, 320, 200]));
    let wait_for = |visible: bool| {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let pixels = viewer.shared.snapshot("main").map_or(0, |i| {
                i.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 240 && p[1] < 15 && p[2] > 240).count()
            });
            if (pixels > 100) == visible {
                return;
            }
            assert!(Instant::now() < end, "expected visible = {visible}, got {pixels} pixels");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let end = Instant::now() + Duration::from_secs(15);
    let hwnd = loop {
        match unsafe { FindWindowW(None, w!("capture me - vscene")) } {
            Ok(h) => break h,
            Err(e) => assert!(Instant::now() < end, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }.unwrap();
    wait_for(true);
    desktop::set_hidden_from_capture(hwnd, true).unwrap();
    wait_for(false);
    desktop::set_hidden_from_capture(hwnd, false).unwrap();
    wait_for(true);
}

/// Minimising the output must not freeze the picture that other programs capture.
#[test]
fn minimized_output_keeps_running() {
    use vscene_win::capture::{Capture, Subject};
    use vscene_win::gpu::Gpu;
    use vscene_win::windows::core::w;
    use vscene_win::windows::Graphics::Capture::GraphicsCaptureSession;
    use vscene_win::windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
    use vscene_win::windows::Win32::UI::WindowsAndMessaging::*;
    let e = Running::start("minimize");
    e.run("display.configure", json!({ "id": "main", "name": "minimize me", "output": "window" }));
    let until = |what: &str, check: &mut dyn FnMut() -> bool| {
        let end = Instant::now() + Duration::from_secs(15);
        while !check() {
            assert!(Instant::now() < end, "timeout: {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let find = || unsafe { FindWindowW(None, w!("minimize me - vscene")) };
    until("window opens", &mut || find().is_ok());
    let hwnd = find().unwrap();
    let rect = || {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
        r
    };
    let right_edge = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let parked = || rect().left >= right_edge && !unsafe { IsIconic(hwnd) }.as_bool();
    let home = rect();

    // Once with the minimise button, once by another program such as "Show desktop".
    for minimize in [
        &(|| unsafe { PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)) }.unwrap())
            as &dyn Fn(),
        &|| {
            let _ = unsafe { ShowWindowAsync(hwnd, SW_SHOWMINNOACTIVE) };
        },
    ]
    .into_iter()
    // Wine lets the X11 window manager activate the window again.
    .take(if wine() { 1 } else { 2 })
    {
        minimize();
        until("window is parked", &mut || parked());
        if GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            let gpu = Gpu::new().unwrap();
            let mut capture = Capture::start(&gpu, Subject::Window(hwnd.0 as isize), false).unwrap();
            for (color, rgb) in [("#C81E5A", [200, 30, 90]), ("#1EC85A", [30, 200, 90])] {
                e.run("scene.update", json!({ "id": "default", "background": color }));
                until("captured picture changes", &mut || {
                    capture.update(&gpu).unwrap();
                    capture.texture.as_ref().is_some_and(|t| {
                        let i = (t.height / 2 * t.width + t.width / 2) as usize * 4;
                        gpu.read(t).unwrap()[i..i + 3] == rgb
                    })
                });
            }
        } else {
            eprintln!("SKIPPED: capturing the parked window");
        }
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_ACTIVATE, WPARAM(WA_ACTIVE as usize), LPARAM(0));
        }
        until("window returns", &mut || rect() == home);
    }
}

/// Installs a real driver, so it only runs where that was asked for.
#[test]
fn own_screen_comes_and_goes() {
    use vscene_win::own_screen;
    use vscene_win::windows::Win32::Foundation::POINT;
    use vscene_win::windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};
    if std::env::var_os("VSCENE_TEST_DRIVER").is_none() {
        eprintln!("SKIPPED: set VSCENE_TEST_DRIVER to install the display driver");
        return;
    }
    let own = || desktop::monitors().into_iter().find(|m| m.is_own());
    let until = |what: &str, check: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !check() {
            assert!(Instant::now() < end, "timeout: {what}; {:#?}", desktop::monitors());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    own_screen::install((1280, 720)).unwrap();
    eprintln!("sizes {:?}, monitors {:#?}", own_screen::sizes(), desktop::monitors());
    assert!(!own_screen::needs_setup((1920, 1080)));
    assert!(own_screen::needs_setup((1000, 700)));

    let e = Running::start("own-screen");
    let show = |w: u32, h: u32| {
        e.run("display.configure", json!({ "id": "main", "width": w, "height": h, "output": own_screen::OUTPUT }));
        until("screen has the size of the canvas", &|| own().is_some_and(|m| (m.width, m.height) == (w, h)));
    };
    for (w, h) in [(1280, 720), (1920, 1080)] {
        show(w, h);
        let m = own().unwrap();
        assert!(!m.primary);
        for o in desktop::monitors().iter().filter(|o| !o.is_own()) {
            let (a, b) = (m.rect(), o.rect());
            let (dx, dy) = (a.2.min(b.2) - a.0.max(b.0), a.3.min(b.3) - a.1.max(b.1));
            assert!(dx < 0 || dy < 0 || (dx, dy) == (0, 0), "shares an edge: {a:?} {b:?}");
        }
    }

    // The scene is visible to a program that captures the screen.
    let viewer = Running::start("own-screen-viewer");
    let monitor = json!({ "source": "monitor", "monitor_selector": "virtual", "cursor": false });
    viewer.run("layer.add", area("m", monitor, [0, 0, 320, 200]));
    e.run("scene.update", json!({ "id": "default", "background": "#C81E5A" }));
    viewer.expect(160, 100, [200, 30, 90]);
    drop(viewer);

    let m = own().unwrap();
    let inside = || {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.unwrap();
        let (l, t, r, b) = m.rect();
        (l..r).contains(&p.x) && (t..b).contains(&p.y)
    };
    unsafe { SetCursorPos(m.x + 200, m.y + 200) }.unwrap();
    until("mouse is put back", &|| !inside());

    e.run("display.configure", json!({ "id": "main", "output": "off" }));
    until("screen is switched off", &|| own().is_none());
    own_screen::install((1000, 700)).unwrap();
    show(1000, 700);
    drop(e);
    until("screen is switched off when vscene quits", &|| own().is_none());
    assert!(!desktop::monitors().is_empty());

    own_screen::uninstall().unwrap();
    until("driver is gone", &|| !own_screen::installed());
}

/// Captures a real window through Windows Graphics Capture. Skipped where Windows has none (Wine).
#[test]
fn captures_a_window() {
    use vscene_win::windows::Graphics::Capture::GraphicsCaptureSession;
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        eprintln!("SKIPPED: Windows Graphics Capture is not supported here");
        return;
    }
    // Windows of the own process are not offered, so PowerShell opens one.
    let script = "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; \
        $f.Text = 'vscene capture test'; $f.BackColor = [Drawing.Color]::FromArgb(200, 30, 90); \
        $f.FormBorderStyle = 'None'; $f.StartPosition = 'Manual'; $f.Width = 320; $f.Height = 200; \
        $f.ShowDialog()";
    let mut child = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).spawn().unwrap();
    let result = std::panic::catch_unwind(|| {
        let e = Running::start("capture");
        let source = json!({ "source": "window", "window_selector": "vscene capture test" });
        e.run("layer.add", area("w", source, [0, 0, 320, 200]));
        // PowerShell needs a moment on a busy machine.
        std::thread::sleep(Duration::from_secs(5));
        e.expect(160, 100, [200, 30, 90]);
    });
    let _ = child.kill();
    let _ = child.wait();
    result.unwrap();
}

/// Presses real keys.
#[test]
fn hotkeys_act_unless_new_ones_are_recorded() {
    use vscene_core::hotkey::Action;
    use vscene_win::windows::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_F23,
    };
    if wine() {
        eprintln!("SKIPPED: needs a desktop");
        return;
    }
    let press = || unsafe {
        keybd_event(VK_F23.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        std::thread::sleep(Duration::from_millis(50));
        keybd_event(VK_F23.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        std::thread::sleep(Duration::from_millis(700));
    };
    let e = Running::start("hotkeys");
    e.run("layer.add", area("cover", json!({ "source": "color", "color": "#C81E5A" }), [0, 0, 320, 200]));
    e.expect(160, 100, [200, 30, 90]);
    let mut config = e.shared.config();
    config.set_hotkey(&Action::ToggleLayer { scene: "default".into(), layer: "cover".into() }, "F23");
    e.shared.replace(config).unwrap();
    std::thread::sleep(Duration::from_millis(700));

    let visible = || e.shared.config().scenes["default"].layers[0].visible;
    press();
    assert!(!visible());
    e.expect(160, 100, [32, 64, 96]);
    *lock(&e.shared.recording_until) = Some(Instant::now() + Duration::from_millis(1500));
    std::thread::sleep(Duration::from_millis(300));
    press();
    assert!(!visible(), "the keys belong to the editor now");
    std::thread::sleep(Duration::from_millis(900));
    press();
    assert!(visible(), "hotkeys come back by themselves");
    assert!(lock(&e.shared.status).taken_hotkeys.is_empty());
}
