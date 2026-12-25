//! Process set-up, event loop and tray icon.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use egui::{Event, TextureId, ViewportId};
use serde_json::json;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};
use vscene_core::store::Store;
use vscene_win::shared::{lock, UiEvent};
use vscene_win::windows::core::{w, HSTRING};
use vscene_win::windows::Win32::Foundation::HWND;
use vscene_win::windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
use vscene_win::{desktop, engine, pipe, Shared};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

use crate::close::{CloseDialog, Decision};
use crate::editor::Editor;
use crate::fields::pending_input;
use crate::keys;
use crate::painter::{Live, Painter, TextureStore};
use crate::theme;

pub const PREVIEW: TextureId = TextureId::User(1);
const PREVIEW_INTERVAL: Duration = Duration::from_millis(33);
const ANIMATION_INTERVAL: Duration = Duration::from_millis(8);

pub fn message_box(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("vscene"), MB_ICONERROR);
    }
}

fn data_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("VSCENE_DATA_DIR").filter(|d| !d.is_empty()) {
        return Ok(dir.into());
    }
    Ok(PathBuf::from(std::env::var_os("APPDATA").context("%APPDATA% is not set")?).join("vscene"))
}

pub fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let minimized = args.iter().any(|a| a == "--minimized");
    if let Some(result) = crate::screen::elevated(&args) {
        return result;
    }
    // A second start only brings the running editor to the front.
    if pipe::request("ui.show", json!({})).is_ok() {
        return Ok(());
    }
    let store = Store { dir: data_dir()? };
    let first_start = !store.config_path().exists();
    let (config, problem) = store.load_or_default();
    if first_start {
        // Otherwise the next start would count as the first one, too, if nothing is changed now.
        let _ = vscene_core::store::save(&store.config_path(), &config);
    }
    let hidden = minimized || config.application.start_minimized;
    let shared = Shared::new(store, config);

    let events = EventLoop::<UiEvent>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let p = proxy.clone();
    shared.on_event(move |e| {
        let _ = p.send_event(e);
    });
    pipe::serve(shared.clone())?;
    let saver = shared.spawn_saver();
    let engine = engine::spawn(shared.clone());

    let mut app = App {
        editor: Editor::new(shared.clone(), problem),
        close: CloseDialog::default(),
        decision: None,
        shared: shared.clone(),
        proxy,
        hidden,
        window: None,
        tray: None,
        egui: egui::Context::default(),
        textures: TextureStore::default(),
        next_frame: None,
        modifiers: ModifiersState::default(),
    };
    if first_start {
        app.editor.offer_own_screen();
    }
    let result = events.run_app(&mut app);
    shared.quit.store(true, Ordering::Release);
    drop(app);
    let _ = engine.join();
    let _ = saver.join();
    Ok(result?)
}

struct EditorWindow {
    // Dropped before the window it draws to.
    painter: Option<Painter>,
    input: egui_winit::State,
    window: Arc<Window>,
    /// Last capture visibility that was requested from Windows.
    hidden_from_capture: bool,
}

impl EditorWindow {
    fn hwnd(&self) -> Result<HWND> {
        match self.window.window_handle()?.as_raw() {
            RawWindowHandle::Win32(h) => Ok(HWND(h.hwnd.get() as *mut _)),
            _ => anyhow::bail!("not a Win32 window"),
        }
    }

    fn hide_from_capture(&mut self, hidden: bool) -> Result<()> {
        if self.hidden_from_capture == hidden {
            return Ok(());
        }
        // Remembered even if it fails, so that the error is reported once and not every frame.
        self.hidden_from_capture = hidden;
        desktop::set_hidden_from_capture(self.hwnd()?, hidden)
    }
}

struct App {
    shared: Arc<Shared>,
    proxy: EventLoopProxy<UiEvent>,
    editor: Editor,
    close: CloseDialog,
    decision: Option<Decision>,
    hidden: bool,
    window: Option<EditorWindow>,
    tray: Option<TrayIcon>,
    egui: egui::Context,
    textures: TextureStore,
    next_frame: Option<Instant>,
    modifiers: ModifiersState,
}

/// Two overlapping screens, drawn in code so no binary asset is needed.
fn icon_pixels() -> (Vec<u8>, u32) {
    const N: i32 = 32;
    let inside = |x: i32, y: i32, l: i32, t: i32, r: i32, b: i32| x >= l && x < r && y >= t && y < b;
    let mut px = Vec::new();
    for y in 0..N {
        for x in 0..N {
            px.extend(if inside(x, y, 12, 13, 30, 27) {
                if inside(x, y, 14, 15, 28, 25) {
                    [94, 129, 244, 255]
                } else {
                    [240, 243, 255, 255]
                }
            } else if inside(x, y, 2, 5, 22, 20) {
                if inside(x, y, 4, 7, 20, 18) {
                    [38, 44, 66, 255]
                } else {
                    [150, 160, 190, 255]
                }
            } else {
                [0, 0, 0, 0]
            });
        }
    }
    (px, N as u32)
}

impl App {
    fn create_tray(&mut self) -> Result<()> {
        let menu = Menu::new();
        let open = MenuItem::new("Open editor", true, None);
        let pause = MenuItem::new("Pause / resume output", true, None);
        let quit = MenuItem::new("Quit vscene", true, None);
        menu.append_items(&[&open, &pause, &quit])?;
        let (open, pause, quit) = (open.id().clone(), pause.id().clone(), quit.id().clone());
        let (proxy, shared) = (self.proxy.clone(), self.shared.clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == open {
                let _ = proxy.send_event(UiEvent::Show);
            } else if e.id == pause {
                shared.set_privacy(!shared.privacy.load(Ordering::Relaxed));
            } else if e.id == quit {
                let _ = proxy.send_event(UiEvent::Quit);
            }
        }));
        let proxy = self.proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e {
                let _ = proxy.send_event(UiEvent::Show);
            }
        }));
        let (rgba, n) = icon_pixels();
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("vscene")
            .with_icon(Icon::from_rgba(rgba, n, n)?)
            .build()?;
        self.tray = Some(tray);
        Ok(())
    }

    fn show(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if let Some(w) = &self.window {
            w.window.set_minimized(false);
            w.window.focus_window();
            return Ok(());
        }
        let (rgba, n) = icon_pixels();
        let attributes = Window::default_attributes()
            .with_title("vscene")
            // Shown once it is certain whether captures may see it.
            .with_visible(false)
            .with_window_icon(Some(winit::window::Icon::from_rgba(rgba, n, n)?))
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(800.0, 500.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        theme::apply(&self.egui);
        let input = egui_winit::State::new(
            self.egui.clone(),
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(8192),
        );
        let mut editor = EditorWindow { painter: None, input, window, hidden_from_capture: false };
        if let Err(e) = editor.hide_from_capture(self.shared.config().application.hide_editor_from_capture) {
            self.editor.problem = Some(format!("{e:#}"));
        }
        let [r, g, b, _] = theme::GROUND.to_array();
        desktop::set_title_bar_color(editor.hwnd()?, [r, g, b]);
        editor.window.set_visible(true);
        self.window = Some(editor);
        self.next_frame = Some(Instant::now());
        Ok(())
    }

    fn frame(&mut self) -> Result<()> {
        let Some(w) = &mut self.window else { return Ok(()) };
        self.next_frame = Some(Instant::now() + PREVIEW_INTERVAL);
        let size = w.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let hide = self.shared.config().application.hide_editor_from_capture;
        if let Err(e) = w.hide_from_capture(hide) {
            self.editor.problem = Some(format!("{e:#}"));
        }
        let preview = lock(&self.shared.preview).clone();
        let mut input = w.input.take_egui_input(&w.window);
        if self.editor.recording() {
            // The keys are meant for the hotkey, not for the button that has the focus.
            let escape = |e: &Event| matches!(e, Event::Key { key: egui::Key::Escape, .. });
            input.events.retain(|e| escape(e) || !matches!(e, Event::Key { .. } | Event::Text(_)));
        }
        input.events.extend(pending_input(&self.egui, || w.input.clipboard_text()));
        let (editor, close) = (&mut self.editor, &mut self.close);
        let mut answer = None;
        let out = self.egui.run(input, |ctx| {
            editor.ui(ctx);
            answer = answer.or(close.ui(ctx));
        });
        if let Some((decision, remember)) = answer {
            self.decision = Some(decision);
            if let Some(action) = remember {
                let (revision, mut config) = self.shared.versioned();
                config.application.when_closed = action;
                self.shared.replace_from(revision, config)?;
            }
        }
        // The picture needs no more, but a moving switch looks rough at that rate.
        let longest =
            self.editor.frame_interval().unwrap_or(PREVIEW_INTERVAL).clamp(ANIMATION_INTERVAL, PREVIEW_INTERVAL);
        let wait = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(longest, |v| v.repaint_delay);
        self.next_frame = Some(Instant::now() + wait.clamp(ANIMATION_INTERVAL, longest));
        if w.window.fullscreen().is_some() != self.editor.fullscreen() {
            let mode = self.editor.fullscreen().then_some(winit::window::Fullscreen::Borderless(None));
            w.window.set_fullscreen(mode);
        }
        w.input.handle_platform_output(&w.window, out.platform_output);
        self.textures.update(&out.textures_delta.set);

        // The engine replaces its device after a GPU reset; follow it.
        if let Some(gpu) = &preview.gpu {
            if !w.painter.as_ref().is_some_and(|p| Arc::ptr_eq(&p.gpu, gpu)) {
                w.painter = None;
                w.painter = Some(Painter::new(gpu.clone(), w.hwnd()?)?);
                self.textures.invalidate();
            }
        } else {
            w.painter = None;
        }
        self.editor.ready.clear();
        if let Some(p) = &mut w.painter {
            let primitives = self.egui.tessellate(out.shapes, out.pixels_per_point);
            let picture = self.editor.display_texture(&preview).map(|t| (PREVIEW, t));
            let live = Live { picture, remember: self.editor.remember(), thumbs: &self.editor.thumbs() };
            p.paint((size.width, size.height), out.pixels_per_point, &primitives, &mut self.textures, live)?;
            self.editor.ready = p.thumbs();
        }
        self.textures.free(&out.textures_delta.free);
        Ok(())
    }
}

impl ApplicationHandler<UiEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.tray.is_some() {
            return;
        }
        let tray = self.create_tray();
        // Without a tray icon a hidden editor could not be opened again.
        if !self.hidden || tray.is_err() {
            if let Err(e) = self.show(event_loop) {
                message_box(&format!("Opening the editor failed: {e:#}"));
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UiEvent) {
        match event {
            UiEvent::Show => {
                if let Err(e) = self.show(event_loop) {
                    message_box(&format!("Opening the editor failed: {e:#}"));
                }
            }
            UiEvent::Quit => event_loop.exit(),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(w) = &mut self.window else { return };
        let response = w.input.on_window_event(&w.window, &event);
        match &event {
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                self.editor.hold(keys::modifiers(self.modifiers));
            }
            WindowEvent::Focused(false) => self.editor.stop_recording(),
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state.is_pressed() && !key.repeat && !keys::is_modifier(key.physical_key) =>
            {
                let name = keys::name(&key.key_without_modifiers(), key.physical_key);
                self.editor.press(keys::modifiers(self.modifiers), name.as_deref());
            }
            WindowEvent::KeyboardInput { event: key, .. }
                if !key.state.is_pressed() && !keys::is_modifier(key.physical_key) =>
            {
                self.editor.release();
            }
            _ => {}
        }
        match event {
            WindowEvent::CloseRequested => {
                self.decision = self.close.request(&self.shared.config());
                w.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.frame() {
                    // Usually a lost device: start over once the engine has a new one.
                    self.editor.problem = Some(format!("{e:#}"));
                    if let Some(w) = &mut self.window {
                        w.painter = None;
                    }
                }
            }
            _ if response.repaint => w.window.request_redraw(),
            _ => {}
        }
        match self.decision.take() {
            Some(Decision::Background) => {
                self.editor.leave_fullscreen();
                self.window = None;
                self.next_frame = None;
            }
            Some(Decision::Quit) => event_loop.exit(),
            None => {}
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(w)) = (cause, &self.window) {
            w.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(match self.next_frame {
            Some(t) if self.window.is_some() => {
                // Continue even if a redraw request got lost.
                ControlFlow::WaitUntil(t.max(Instant::now() + Duration::from_millis(1)))
            }
            _ => ControlFlow::Wait,
        });
    }
}
