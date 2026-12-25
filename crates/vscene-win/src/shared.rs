//! State shared by the engine thread, the editor and the control pipe.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use vscene_core::hotkey::Action;
use vscene_core::store::{self, Store};
use vscene_core::{command, Config};

use crate::gpu::{Gpu, Texture};
use crate::{autostart, desktop};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub gpu: String,
    /// Problem that affects everything, such as a lost GPU that is being recovered.
    pub error: Option<String>,
    pub displays: BTreeMap<String, DisplayStatus>,
    /// `scene/layer` to the reason why it is not shown.
    pub layers: BTreeMap<String, String>,
    /// Hotkeys that another program already uses.
    pub taken_hotkeys: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DisplayStatus {
    pub scene: Option<String>,
    pub fps: f32,
    /// CPU time spent on composing and presenting a frame.
    pub frame_ms: f32,
    pub output: String,
    /// Whether `output` describes a problem.
    pub output_failed: bool,
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub enum EngineRequest {
    Snapshot { display: String, reply: Sender<Result<Image>> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiEvent {
    Show,
    Quit,
}

/// What the editor needs to draw the live picture.
#[derive(Clone, Default)]
pub struct Preview {
    pub gpu: Option<Arc<Gpu>>,
    pub frames: BTreeMap<String, Texture>,
}

pub struct Shared {
    config: Mutex<Config>,
    revision: AtomicU64,
    pub store: Store,
    pub status: Mutex<Status>,
    pub preview: Mutex<Preview>,
    pub privacy: AtomicBool,
    /// Hotkeys do nothing until then. The editor extends this while it records a new one, so they
    /// come back by themselves whatever happens to it.
    pub recording_until: Mutex<Option<Instant>>,
    pub quit: AtomicBool,
    pub requests: Mutex<Receiver<EngineRequest>>,
    sender: Mutex<Sender<EngineRequest>>,
    notify: OnceLock<Box<dyn Fn(UiEvent) + Send + Sync>>,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn new(store: Store, config: Config) -> Arc<Self> {
        let (sender, requests) = channel();
        Arc::new(Self {
            config: Mutex::new(config),
            revision: AtomicU64::new(1),
            store,
            status: Mutex::default(),
            preview: Mutex::default(),
            privacy: AtomicBool::new(false),
            recording_until: Mutex::default(),
            quit: AtomicBool::new(false),
            requests: Mutex::new(requests),
            sender: Mutex::new(sender),
            notify: OnceLock::new(),
        })
    }

    pub fn on_event(&self, f: impl Fn(UiEvent) + Send + Sync + 'static) {
        let _ = self.notify.set(Box::new(f));
    }

    pub fn emit(&self, event: UiEvent) {
        if let Some(f) = self.notify.get() {
            f(event);
        }
    }

    pub fn config(&self) -> Config {
        lock(&self.config).clone()
    }

    /// The configuration together with its revision.
    pub fn versioned(&self) -> (u64, Config) {
        let c = lock(&self.config);
        (self.revision(), c.clone())
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Validates and applies a complete configuration.
    pub fn replace(&self, mut config: Config) -> Result<()> {
        config.normalize()?;
        let mut current = lock(&self.config);
        self.commit(&mut current, config);
        Ok(())
    }

    /// Like [`Shared::replace`], but drops the change if someone else was faster.
    pub fn replace_from(&self, base: u64, mut config: Config) -> Result<()> {
        config.normalize()?;
        let mut current = lock(&self.config);
        if self.revision() == base {
            self.commit(&mut current, config);
        }
        Ok(())
    }

    fn commit(&self, current: &mut Config, new: Config) {
        if *current != new {
            *current = new;
            self.revision.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn execute(&self, command: &str, payload: Value) -> Result<Value> {
        {
            let mut current = lock(&self.config);
            let mut next = current.clone();
            if let Some(result) = command::execute(&mut next, command, &payload)? {
                self.commit(&mut current, next);
                return Ok(result);
            }
        }
        let field =
            |key: &str| payload.get(key).and_then(Value::as_str).ok_or_else(|| anyhow!("missing text field {key:?}"));
        Ok(match command {
            "engine.status" => {
                let mut v = serde_json::to_value(&*lock(&self.status))?;
                v["version"] = json!(env!("CARGO_PKG_VERSION"));
                v["privacy"] = json!(self.privacy.load(Ordering::Relaxed));
                v
            }
            "engine.stop" => {
                self.emit(UiEvent::Quit);
                json!({})
            }
            "ui.show" => {
                self.emit(UiEvent::Show);
                json!({})
            }
            "source.list" => json!({ "windows": desktop::windows(), "monitors": desktop::monitors() }),
            "privacy.set" => {
                let on = payload.get("enabled").and_then(Value::as_bool).context("missing field \"enabled\"")?;
                self.set_privacy(on);
                json!({ "privacy": on })
            }
            "profile.list" => json!(self.store.profiles()),
            "profile.save" => {
                self.store.save_profile(field("name")?, &self.config())?;
                json!({})
            }
            "profile.load" => {
                self.replace(self.store.load_profile(field("name")?)?)?;
                json!({})
            }
            "display.snapshot" => {
                let path = Path::new(field("path")?);
                let image = self.snapshot(field("id")?)?;
                image::save_buffer_with_format(
                    path,
                    &image.rgba,
                    image.width,
                    image.height,
                    image::ColorType::Rgba8,
                    image::ImageFormat::Png,
                )
                .with_context(|| format!("writing {}", path.display()))?;
                json!({ "width": image.width, "height": image.height })
            }
            other => anyhow::bail!("unknown command {other:?}"),
        })
    }

    /// Does what a hotkey stands for.
    pub fn perform(&self, action: &Action) {
        match action {
            Action::TogglePause => self.set_privacy(!self.privacy.load(Ordering::Relaxed)),
            Action::Pause => self.set_privacy(true),
            Action::Resume => self.set_privacy(false),
            Action::ShowEditor => self.emit(UiEvent::Show),
            _ => {
                let mut current = lock(&self.config);
                let mut next = current.clone();
                if action.apply(&mut next) && next.normalize().is_ok() {
                    self.commit(&mut current, next);
                }
            }
        }
    }

    pub fn set_privacy(&self, on: bool) {
        self.privacy.store(on, Ordering::Relaxed);
    }

    /// Reads back the current picture of a display.
    pub fn snapshot(&self, display: &str) -> Result<Image> {
        let (reply, answer) = channel();
        lock(&self.sender).send(EngineRequest::Snapshot { display: display.into(), reply })?;
        answer.recv_timeout(Duration::from_secs(5)).context("the engine did not answer")?
    }

    /// Saves the configuration shortly after each change, so dragging does not hammer the disk.
    pub fn spawn_saver(self: &Arc<Self>) -> std::thread::JoinHandle<()> {
        let shared = self.clone();
        std::thread::spawn(move || {
            let mut saved = shared.revision();
            let mut autostart = None;
            loop {
                let quit = shared.quit.load(Ordering::Acquire);
                let revision = shared.revision();
                let config = shared.config();
                if revision != saved {
                    match store::save(&shared.store.config_path(), &config) {
                        Ok(()) => saved = revision,
                        Err(e) => lock(&shared.status).error = Some(format!("saving failed: {e:#}")),
                    }
                }
                let wanted = config.application.restore_after_boot;
                if autostart.replace(wanted) != Some(wanted) {
                    if let Err(e) = autostart::set(wanted) {
                        lock(&shared.status).error = Some(format!("autostart: {e:#}"));
                    }
                }
                if quit {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        })
    }
}
