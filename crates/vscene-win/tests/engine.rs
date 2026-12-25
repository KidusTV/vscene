//! Runs the real engine and checks the pixels it produces.
#![cfg(windows)]

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use vscene_core::store::Store;
use vscene_core::Config;
use vscene_win::{engine, pipe, Shared};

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
