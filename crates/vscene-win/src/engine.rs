//! The engine thread: keeps captures and outputs in line with the configuration and renders.
//!
//! Every error that invalidates the GPU ends [`run`], and [`spawn`] starts it again from
//! scratch. That is the whole recovery strategy for driver resets and updates.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use vscene_core::geometry::{place, Rect};
use vscene_core::hotkey::parse_optional;
use vscene_core::{parse_color, Align, Config, Display, Effect, Layer, Output, Source};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::capture::{Capture, Subject};
use crate::desktop::{self, MonitorInfo, WindowInfo};
use crate::gpu::{Gpu, Mode, Quad, Target, Texture};
use crate::output::OutputWindow;
use crate::own_screen::{self, OwnScreen};
use crate::shared::{lock, DisplayStatus, EngineRequest, Image, Shared};
use crate::text::{Style, TextRenderer};

pub fn spawn(shared: Arc<Shared>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("vscene-engine".into())
        .spawn(move || {
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            while !shared.quit.load(Ordering::Acquire) {
                let result = catch_unwind(AssertUnwindSafe(|| run(&shared)))
                    .unwrap_or_else(|_| Err(anyhow!("internal error in the engine")));
                *lock(&shared.preview) = Default::default();
                if let Err(e) = result {
                    let mut status = lock(&shared.status);
                    status.displays.clear();
                    status.error = Some(format!("{e:#}, restarting"));
                    drop(status);
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        })
        .expect("spawning a thread")
}

/// Identifies a source, so layers that show the same thing share one capture.
type Key = String;

fn key(layer: &Layer) -> Key {
    match &layer.source {
        Source::Text { .. } => format!("{:?} {}x{}", layer.source, layer.width, layer.height),
        s => format!("{s:?}"),
    }
}

enum Content {
    Capture(Option<Capture>),
    Image(Texture),
    Text {
        shown: String,
        texture: Texture,
    },
    /// Drawn without a texture, or not available (see `error`).
    None,
}

struct Slot {
    content: Content,
    error: Option<String>,
    changed: bool,
    retry: Instant,
}

struct Screen {
    config: Display,
    target: Target,
    backdrop: Target,
    window: Option<OutputWindow>,
    output_note: String,
    output_failed: bool,
    next_output_check: Instant,
    due: Instant,
    dirty: bool,
    frames: u32,
    busy: Duration,
    fps: f32,
    frame_ms: f32,
}

struct Timer(HANDLE);

impl Timer {
    fn new() -> Result<Self> {
        unsafe {
            let access = TIMER_ALL_ACCESS.0;
            let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, access)
                .or_else(|_| CreateWaitableTimerExW(None, None, 0, access))?;
            Ok(Self(timer))
        }
    }

    /// Sleeps until `deadline` or until a window message arrives.
    fn wait(&self, deadline: Instant) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        // Negative means relative, in units of 100 ns.
        let ticks = -((left.as_nanos() / 100).max(1) as i64);
        unsafe {
            if SetWaitableTimer(self.0, &ticks, 0, None, None, false).is_ok() {
                MsgWaitForMultipleObjects(Some(&[self.0]), false, 1000, QS_ALLINPUT);
            } else {
                std::thread::sleep(left);
            }
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[derive(Default)]
struct Hotkeys {
    registered: Vec<(String, Action)>,
    pub errors: Vec<String>,
}

#[derive(Clone, PartialEq)]
enum Action {
    Privacy,
    Scene(String),
}

impl Hotkeys {
    fn update(&mut self, config: &Config) {
        let mut wanted = vec![(config.hotkeys.privacy.clone(), Action::Privacy)];
        wanted.extend(config.scenes.iter().map(|(id, s)| (s.hotkey.clone(), Action::Scene(id.clone()))));
        wanted.retain(|(k, _)| !k.trim().is_empty());
        if wanted == self.registered {
            return;
        }
        self.clear();
        self.errors.clear();
        for (i, (text, _)) in wanted.iter().enumerate() {
            let Ok(Some(h)) = parse_optional(text) else { continue };
            let modifiers = HOT_KEY_MODIFIERS(h.modifiers) | MOD_NOREPEAT;
            if unsafe { RegisterHotKey(None, i as i32, modifiers, h.key) }.is_err() {
                self.errors.push(format!("hotkey {text} is used twice or by another program"));
            }
        }
        self.registered = wanted;
    }

    fn clear(&mut self) {
        for i in 0..self.registered.len() {
            let _ = unsafe { UnregisterHotKey(None, i as i32) };
        }
        self.registered.clear();
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.clear();
    }
}

struct Engine<'a> {
    shared: &'a Shared,
    gpu: Arc<Gpu>,
    text: TextRenderer,
    config: Config,
    screens: BTreeMap<String, Screen>,
    slots: HashMap<Key, Slot>,
    monitors: Vec<MonitorInfo>,
    windows: Vec<WindowInfo>,
    privacy: bool,
    own_screen: OwnScreen,
}

fn run(shared: &Shared) -> Result<()> {
    let gpu = Arc::new(Gpu::new()?);
    let mut e = Engine {
        shared,
        text: TextRenderer::new()?,
        config: Config { displays: BTreeMap::new(), scenes: BTreeMap::new(), ..Config::default() },
        screens: BTreeMap::new(),
        slots: HashMap::new(),
        monitors: Vec::new(),
        windows: Vec::new(),
        privacy: false,
        own_screen: OwnScreen::new(&shared.store.dir),
        gpu: gpu.clone(),
    };
    {
        let mut status = lock(&shared.status);
        status.gpu = if gpu.software { "software (WARP)" } else { "hardware" }.into();
        status.error = None;
    }
    lock(&shared.preview).gpu = Some(gpu);

    let timer = Timer::new()?;
    let mut hotkeys = Hotkeys::default();
    let mut revision = 0;
    let mut next_scan = Instant::now();
    let mut next_stats = Instant::now() + STATS_INTERVAL;
    while !shared.quit.load(Ordering::Acquire) {
        e.pump(&hotkeys);
        let now = Instant::now();

        // Finding windows and monitors is comparatively slow, so it is not done every frame.
        if now >= next_scan {
            e.monitors = desktop::monitors();
            e.windows = desktop::windows();
            next_scan = now + Duration::from_secs(1);
            e.gpu.check()?;
        }
        let current = shared.revision();
        if current != revision {
            revision = current;
            e.configure(shared.config())?;
            hotkeys.update(&e.config);
        }
        let privacy = shared.privacy.load(Ordering::Relaxed);
        if privacy != e.privacy {
            e.privacy = privacy;
            e.screens.values_mut().for_each(|s| s.dirty = true);
        }
        e.update_sources(now)?;
        e.update_own_screen(now);
        e.update_outputs(now);
        e.render(now)?;
        e.answer_requests();
        if now >= next_stats {
            e.publish(&hotkeys.errors);
            next_stats = now + STATS_INTERVAL;
        }
        let idle = now + Duration::from_millis(100);
        timer.wait(e.screens.values().map(|s| s.due).min().unwrap_or(idle).min(idle));
    }
    // Not after an error: the engine starts again then, and a stream should survive that.
    e.screens.clear();
    e.own_screen.update(None, &e.monitors, Instant::now());
    Ok(())
}

const STATS_INTERVAL: Duration = Duration::from_millis(500);

impl Engine<'_> {
    fn pump(&mut self, hotkeys: &Hotkeys) {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_HOTKEY {
                match hotkeys.registered.get(msg.wParam.0).map(|h| h.1.clone()) {
                    Some(Action::Privacy) => {
                        self.shared.set_privacy(!self.shared.privacy.load(Ordering::Relaxed));
                    }
                    Some(Action::Scene(id)) => {
                        let _ = self.shared.execute("scene.activate", serde_json::json!({ "id": id }));
                    }
                    None => {}
                }
                continue;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// Brings screens and sources in line with a new configuration.
    fn configure(&mut self, config: Config) -> Result<()> {
        self.config = config;
        let displays: BTreeMap<_, _> =
            self.config.displays.iter().filter(|(_, d)| d.enabled).map(|(k, d)| (k.clone(), d.clone())).collect();
        self.screens
            .retain(|id, s| displays.get(id).is_some_and(|d| (d.width, d.height) == (s.config.width, s.config.height)));
        let now = Instant::now();
        for (id, d) in displays {
            match self.screens.get_mut(&id) {
                Some(s) => {
                    if s.config.output != d.output || s.config.name != d.name {
                        s.window = None;
                        s.next_output_check = now;
                    }
                    s.config = d;
                    s.dirty = true;
                }
                None => {
                    let screen = Screen {
                        target: self.gpu.target(d.width, d.height)?,
                        backdrop: self.gpu.target(d.width, d.height)?,
                        config: d,
                        window: None,
                        output_note: String::new(),
                        output_failed: false,
                        next_output_check: now,
                        due: now,
                        dirty: true,
                        frames: 0,
                        busy: Duration::ZERO,
                        fps: 0.0,
                        frame_ms: 0.0,
                    };
                    self.screens.insert(id, screen);
                }
            }
        }
        lock(&self.shared.preview).frames =
            self.screens.iter().map(|(k, s)| (k.clone(), s.target.texture.clone())).collect();

        let mut used = BTreeSet::new();
        for s in self.screens.values() {
            for l in active_layers(&self.config, &s.config) {
                used.insert(key(l));
            }
        }
        self.slots.retain(|k, _| used.contains(k));
        Ok(())
    }

    fn update_sources(&mut self, now: Instant) -> Result<()> {
        self.slots.values_mut().for_each(|s| s.changed = false);
        let mut seen = BTreeSet::new();
        for screen in self.screens.values() {
            for layer in active_layers(&self.config, &screen.config) {
                let k = key(layer);
                if !seen.insert(k.clone()) {
                    continue;
                }
                let slot = self.slots.entry(k).or_insert_with(|| Slot {
                    content: Content::None,
                    error: None,
                    changed: true,
                    retry: now,
                });
                let result = refresh(
                    slot,
                    layer,
                    screen,
                    &self.config,
                    &self.gpu,
                    &self.text,
                    &self.windows,
                    &self.monitors,
                    now,
                );
                if let Err(e) = result {
                    self.gpu.check()?;
                    slot.content = Content::None;
                    slot.changed |= slot.error.is_none();
                    slot.error = Some(format!("{e:#}"));
                    slot.retry = now + Duration::from_secs(1);
                }
            }
        }
        Ok(())
    }

    fn update_own_screen(&mut self, now: Instant) {
        let user = self.screens.values().find(|s| s.config.output == own_screen::OUTPUT);
        let wanted = user.map(|s| (s.config.width, s.config.height));
        if self.own_screen.update(wanted, &self.monitors, now) {
            self.monitors = desktop::monitors();
            self.screens.values_mut().for_each(|s| s.next_output_check = now);
        }
        self.own_screen.guard_mouse(&self.monitors);
    }

    fn update_outputs(&mut self, now: Instant) {
        for (id, s) in &mut self.screens {
            if s.window.as_ref().is_some_and(|w| w.close_requested()) {
                s.window = None;
                s.next_output_check = now + Duration::from_secs(1);
                let off = serde_json::json!({ "id": id, "output": "off" });
                let _ = self.shared.execute("display.configure", off);
                continue;
            }
            if now < s.next_output_check {
                continue;
            }
            s.next_output_check = now + Duration::from_secs(1);
            let size = (s.config.width, s.config.height);
            let title = format!("{} - vscene", s.config.name);
            let result = match s.config.output() {
                Err(e) => Err(e),
                Ok(Output::Off) => {
                    s.window = None;
                    Ok("off".into())
                }
                Ok(Output::Window) => match &s.window {
                    Some(_) => Ok("window".into()),
                    None => OutputWindow::open(&title, size, None).map(|w| {
                        s.window = Some(w);
                        s.dirty = true;
                        "window".into()
                    }),
                },
                Ok(Output::Monitor(selector)) => match desktop::find_monitor(&self.monitors, &selector) {
                    None => {
                        s.window = None;
                        match &self.own_screen.error {
                            Some(e) if selector == "virtual" => Err(anyhow!("{e}")),
                            _ => Err(anyhow!("waiting for monitor {selector:?}")),
                        }
                    }
                    // It would cover the desktop, including the editor, without a way back.
                    Some(m) if m.primary => {
                        s.window = None;
                        Err(anyhow!("refusing to cover the primary monitor"))
                    }
                    Some(m) => {
                        let place = Some((m.x, m.y, m.width, m.height));
                        if s.window.as_ref().is_some_and(|w| w.monitor == place) {
                            Ok(m.label())
                        } else {
                            s.window = None;
                            OutputWindow::open(&title, size, Some(m)).map(|w| {
                                s.window = Some(w);
                                s.dirty = true;
                                m.label()
                            })
                        }
                    }
                },
            };
            s.output_failed = result.is_err();
            s.output_note = result.unwrap_or_else(|e| format!("{e:#}"));
        }
    }

    fn render(&mut self, now: Instant) -> Result<()> {
        for s in self.screens.values_mut() {
            let layers = active_layers(&self.config, &s.config);
            s.dirty |= layers.iter().any(|l| self.slots.get(&key(l)).is_some_and(|slot| slot.changed));
            if now < s.due {
                continue;
            }
            // Keep a steady rhythm, but do not try to catch up after a stall.
            let interval = Duration::from_secs_f64(1.0 / s.config.refresh_hz());
            s.due = (s.due + interval).max(now);
            let repaint = s.window.as_ref().is_some_and(|w| w.needs_paint());
            if !s.dirty && !repaint {
                continue;
            }
            let start = Instant::now();
            if s.dirty {
                s.dirty = false;
                if self.privacy {
                    draw_privacy(&self.gpu, &self.text, s)?;
                } else {
                    draw_scene(&self.gpu, &self.config, s, &layers, &self.slots)?;
                }
            }
            if let Some(w) = &mut s.window {
                w.present(&self.gpu, &s.target)?;
            }
            s.frames += 1;
            s.busy += start.elapsed();
        }
        Ok(())
    }

    fn answer_requests(&self) {
        while let Ok(EngineRequest::Snapshot { display, reply }) = lock(&self.shared.requests).try_recv() {
            let result = self
                .screens
                .get(&display)
                .ok_or_else(|| anyhow!("display {display:?} does not exist or is disabled"))
                .and_then(|s| {
                    let t = &s.target.texture;
                    Ok(Image { width: t.width, height: t.height, rgba: self.gpu.read(t)? })
                });
            let _ = reply.send(result);
        }
    }

    fn publish(&mut self, hotkey_errors: &[String]) {
        let mut displays = BTreeMap::new();
        let mut layers = BTreeMap::new();
        for (id, s) in &mut self.screens {
            s.fps = s.frames as f32 / STATS_INTERVAL.as_secs_f32();
            if s.frames > 0 {
                s.frame_ms = s.busy.as_secs_f32() * 1000.0 / s.frames as f32;
            }
            s.frames = 0;
            s.busy = Duration::ZERO;
            displays.insert(
                id.clone(),
                DisplayStatus {
                    scene: s.config.active_scene.clone(),
                    fps: s.fps,
                    frame_ms: s.frame_ms,
                    output: s.output_note.clone(),
                    output_failed: s.output_failed,
                },
            );
            for l in active_layers(&self.config, &s.config) {
                if let Some(e) = self.slots.get(&key(l)).and_then(|slot| slot.error.as_ref()) {
                    let scene = s.config.active_scene.as_deref().unwrap_or_default();
                    layers.insert(format!("{scene}/{}", l.id), e.clone());
                }
            }
        }
        let mut status = lock(&self.shared.status);
        status.displays = displays;
        status.layers = layers;
        status.error = hotkey_errors.first().cloned();
        drop(status);
    }
}

fn active_layers<'a>(config: &'a Config, display: &Display) -> Vec<&'a Layer> {
    display
        .active_scene
        .as_ref()
        .and_then(|id| config.scenes.get(id))
        .map(|s| s.layers.iter().filter(|l| l.visible).collect())
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn refresh(
    slot: &mut Slot,
    layer: &Layer,
    screen: &Screen,
    config: &Config,
    gpu: &Gpu,
    text: &TextRenderer,
    windows: &[WindowInfo],
    monitors: &[MonitorInfo],
    now: Instant,
) -> Result<()> {
    let closed = matches!(&slot.content, Content::Capture(Some(c)) if c.closed());
    if closed {
        slot.content = Content::None;
        slot.changed = true;
        slot.retry = now;
    }
    let missing = matches!(slot.content, Content::None) && now >= slot.retry;
    match &layer.source {
        Source::Window { window_selector, process, cursor } if missing => {
            let w = desktop::find_window(windows, window_selector, process).with_context(|| {
                format!("waiting for window {:?}", if window_selector.is_empty() { process } else { window_selector })
            })?;
            slot.content = Content::Capture(Some(Capture::start(gpu, Subject::Window(w.hwnd), *cursor)?));
            slot.error = None;
        }
        Source::Monitor { monitor_selector, cursor } if missing => {
            let m = desktop::find_monitor(monitors, monitor_selector)
                .with_context(|| format!("waiting for monitor {monitor_selector:?}"))?;
            slot.content = Content::Capture(Some(Capture::start(gpu, Subject::Monitor(m.handle), *cursor)?));
            slot.error = None;
        }
        Source::Image { path } if missing => {
            slot.content = Content::Image(load_image(gpu, path)?);
            slot.error = None;
            slot.changed = true;
        }
        Source::Text { text: template, font, size, color, bold, align } => {
            let expanded = expand(template, screen, config);
            let stale = !matches!(&slot.content, Content::Text { shown, .. } if *shown == expanded);
            if stale && (slot.error.is_none() || now >= slot.retry) {
                let style = Style { font, size: *size, color, bold: *bold, align: *align };
                let (w, h) = ((layer.width as u32).clamp(1, 7680), (layer.height as u32).clamp(1, 7680));
                let texture = text.render(gpu, &expanded, &style, w, h)?;
                slot.content = Content::Text { shown: expanded, texture };
                slot.error = None;
                slot.changed = true;
            }
        }
        _ => {}
    }
    if let Content::Capture(Some(c)) = &mut slot.content {
        slot.changed |= c.update(gpu)?;
    }
    Ok(())
}

fn load_image(gpu: &Gpu, path: &str) -> Result<Texture> {
    let img = image::ImageReader::open(path)
        .with_context(|| format!("opening {path}"))?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("decoding {path}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let mut data = img.into_raw();
    for px in data.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        let mul = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        let (r, g, b) = (mul(px[0]), mul(px[1]), mul(px[2]));
        (px[0], px[1], px[2]) = (b, g, r);
    }
    gpu.texture(w, h, false, Some(&data))
}

fn expand(template: &str, screen: &Screen, config: &Config) -> String {
    if !template.contains('{') {
        return template.into();
    }
    let t = unsafe { GetLocalTime() };
    let scene = screen.config.active_scene.as_ref().and_then(|s| config.scenes.get(s));
    template
        .replace("{time}", &format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond))
        .replace("{date}", &format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay))
        .replace("{fps}", &format!("{:.0}", screen.fps))
        .replace("{frametime}", &format!("{:.1} ms", screen.frame_ms))
        .replace("{scene}", scene.map_or("", |s| &s.name))
}

fn draw_scene(gpu: &Gpu, config: &Config, s: &Screen, layers: &[&Layer], slots: &HashMap<Key, Slot>) -> Result<()> {
    let canvas = (s.config.width, s.config.height);
    let background = s.config.active_scene.as_ref().and_then(|id| config.scenes.get(id)).map(|s| &s.background);
    let mut clear = background.map(|b| parse_color(b)).transpose()?.unwrap_or_default();
    clear[3] = 1.0;
    let ctx = gpu.context();
    gpu.begin(&ctx, &s.target.rtv, canvas.0, canvas.1, clear);
    for layer in layers {
        let full = Rect { x: layer.x, y: layer.y, w: layer.width, h: layer.height };
        let mut quad = Quad::new(full);
        quad.rotation_deg = layer.rotation_deg;
        quad.opacity = layer.opacity;
        match &layer.source {
            Source::Color { color } => {
                quad.mode = Mode::Color;
                quad.color = parse_color(color)?;
                gpu.draw(&ctx, canvas, None, &quad);
            }
            Source::Redact { mode } => {
                // Always opaque: a see-through redaction would defeat its purpose.
                quad.opacity = 1.0;
                set_effect(&mut quad, *mode);
                if *mode == Effect::Blackout {
                    gpu.draw(&ctx, canvas, None, &quad);
                } else {
                    quad.backdrop = true;
                    unsafe { ctx.CopyResource(&s.backdrop.texture.raw, &s.target.texture.raw) };
                    gpu.draw(&ctx, canvas, Some(&s.backdrop.texture), &quad);
                }
            }
            _ => {
                let texture = match slots.get(&key(layer)).map(|s| &s.content) {
                    Some(Content::Capture(Some(c))) => c.texture.as_ref(),
                    Some(Content::Image(t) | Content::Text { texture: t, .. }) => Some(t),
                    _ => None,
                };
                let Some(texture) = texture else { continue };
                let Some(p) = place(layer, texture.width as f32, texture.height as f32) else { continue };
                quad.dst = p.dst;
                quad.uv = p.uv;
                if let Some(e) = layer.effect {
                    set_effect(&mut quad, e);
                }
                // The layer rotates around its own centre, which is also the centre of `dst`.
                gpu.draw(&ctx, canvas, Some(texture), &quad);
            }
        }
    }
    unsafe { ctx.ClearState() };
    Ok(())
}

fn set_effect(quad: &mut Quad, effect: Effect) {
    match effect {
        Effect::Blackout => {
            quad.mode = Mode::Color;
            quad.color = [0.0, 0.0, 0.0, 1.0];
        }
        Effect::Blur => quad.mode = Mode::Blur,
        Effect::Pixelate => quad.mode = Mode::Pixelate,
    }
}

fn draw_privacy(gpu: &Gpu, text: &TextRenderer, s: &Screen) -> Result<()> {
    let canvas = (s.config.width, s.config.height);
    let style =
        Style { font: "Segoe UI", size: canvas.1 as f32 / 16.0, color: "#8A8F98", bold: false, align: Align::Center };
    let label = text.render(gpu, "Paused", &style, canvas.0, canvas.1)?;
    let ctx = gpu.context();
    gpu.begin(&ctx, &s.target.rtv, canvas.0, canvas.1, [0.06, 0.06, 0.07, 1.0]);
    let full = Rect { x: 0.0, y: 0.0, w: canvas.0 as f32, h: canvas.1 as f32 };
    gpu.draw(&ctx, canvas, Some(&label), &Quad::new(full));
    unsafe { ctx.ClearState() };
    Ok(())
}
