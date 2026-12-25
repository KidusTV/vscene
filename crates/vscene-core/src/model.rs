//! Configuration schema and semantic validation.

use std::collections::BTreeMap;

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

use crate::hotkey::Binding;

pub const CONFIG_VERSION: u32 = 1;
pub const MAX_DISPLAYS: usize = 8;
pub const MAX_LAYERS: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub application: Application,
    #[serde(default)]
    pub hotkeys: Hotkeys,
    #[serde(default)]
    pub displays: BTreeMap<String, Display>,
    #[serde(default)]
    pub scenes: BTreeMap<String, Scene>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Application {
    /// Start in the tray without opening the editor.
    pub start_minimized: bool,
    /// Start vscene when the user signs in.
    pub restore_after_boot: bool,
    /// Keep the editor out of streams, recordings and screenshots.
    pub hide_editor_from_capture: bool,
    /// What closing the editor does while an output is running.
    pub when_closed: CloseAction,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    #[default]
    Ask,
    Background,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    /// Toggles the privacy screen. An empty string disables the hotkey.
    pub privacy: String,
    /// Hotkeys for everything else, except those of scenes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<Binding>,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self { privacy: "Ctrl+Alt+P".into(), custom: Vec::new() }
    }
}

/// A canvas that scenes are rendered to, and where that canvas is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub refresh_den: u32,
    pub enabled: bool,
    /// `off`, `window`, or `monitor:<selector>`.
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_scene: Option<String>,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            name: "vscene Display".into(),
            width: 1920,
            height: 1080,
            refresh_num: 60,
            refresh_den: 1,
            enabled: true,
            output: "off".into(),
            active_scene: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Off,
    Window,
    Monitor(String),
}

impl Display {
    pub fn output(&self) -> Result<Output> {
        Ok(match self.output.as_str() {
            "off" | "" => Output::Off,
            "window" => Output::Window,
            other => match other.strip_prefix("monitor:") {
                Some(sel) if !sel.trim().is_empty() => Output::Monitor(sel.trim().into()),
                _ => bail!("output must be \"off\", \"window\" or \"monitor:<name>\", got {other:?}"),
            },
        })
    }

    pub fn refresh_hz(&self) -> f64 {
        f64::from(self.refresh_num) / f64::from(self.refresh_den.max(1))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub name: String,
    pub target_display: String,
    pub background: String,
    /// Global hotkey that activates this scene. Empty means none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hotkey: String,
    /// Bottom to top once normalised.
    pub layers: Vec<Layer>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            name: "Scene".into(),
            target_display: "main".into(),
            background: "#101010".into(),
            hotkey: String::new(),
            layers: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: String,
    #[serde(flatten)]
    pub source: Source,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub fit: Fit,
    /// Part of the source to show, in source pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
}

fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}
fn white() -> String {
    "#FFFFFF".into()
}
fn font() -> String {
    "Segoe UI".into()
}
fn font_size() -> f32 {
    48.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase")]
pub enum Source {
    /// The first window whose title contains `window_selector`, optionally limited to a process.
    Window {
        #[serde(default)]
        window_selector: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        process: String,
        #[serde(default)]
        cursor: bool,
    },
    Monitor {
        monitor_selector: String,
        #[serde(default = "yes")]
        cursor: bool,
    },
    Image {
        path: String,
    },
    /// Text may contain `{time}`, `{date}`, `{fps}`, `{frametime}` and `{scene}`.
    Text {
        text: String,
        #[serde(default = "font")]
        font: String,
        #[serde(default = "font_size")]
        size: f32,
        #[serde(default = "white")]
        color: String,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        align: Align,
    },
    Color {
        color: String,
    },
    /// Obscures everything already drawn below it.
    Redact {
        #[serde(default)]
        mode: Effect,
    },
}

impl Source {
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Window { .. } => "Window",
            Source::Monitor { .. } => "Monitor",
            Source::Image { .. } => "Image",
            Source::Text { .. } => "Text",
            Source::Color { .. } => "Color",
            Source::Redact { .. } => "Redact",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Keep the aspect ratio, show the whole source.
    #[default]
    Contain,
    /// Keep the aspect ratio, fill the layer, cut off the rest.
    Cover,
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    #[default]
    Blackout,
    Blur,
    Pixelate,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Default for Config {
    fn default() -> Self {
        let display =
            Display { name: "vscene Output".into(), active_scene: Some("default".into()), ..Default::default() };
        let scene = Scene { name: "Default Scene".into(), ..Default::default() };
        Self {
            version: CONFIG_VERSION,
            application: Application::default(),
            hotkeys: Hotkeys::default(),
            displays: [("main".to_string(), display)].into(),
            scenes: [("default".to_string(), scene)].into(),
        }
    }
}

impl Layer {
    pub fn new(id: String, source: Source, x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            id,
            source,
            x,
            y,
            width,
            height,
            rotation_deg: 0.0,
            opacity: 1.0,
            visible: true,
            locked: false,
            z_index: 0,
            fit: Fit::default(),
            crop: None,
            effect: None,
        }
    }
}

impl Scene {
    pub fn layer_index(&self, id: &str) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    /// An id of the form `<base>`, `<base>-2`, ... that is not used in this scene.
    pub fn free_layer_id(&self, base: &str) -> String {
        free_id(base, |id| self.layer_index(id).is_some())
    }

    /// Moves a layer into the gap below the layer that is currently at `slot`; `slot == len` means
    /// on top of everything.
    pub fn move_layer(&mut self, from: usize, slot: usize) {
        if from < self.layers.len() && slot <= self.layers.len() {
            let layer = self.layers.remove(from);
            self.layers.insert(if slot > from { slot - 1 } else { slot }, layer);
        }
    }

    /// Makes `z_index` match the vector order after layers were moved.
    pub fn renumber(&mut self) {
        for (i, layer) in self.layers.iter_mut().enumerate() {
            layer.z_index = i as i32;
        }
    }
}

/// Turns arbitrary text into an unused identifier.
pub fn free_id(base: &str, used: impl Fn(&str) -> bool) -> String {
    let mut slug = String::new();
    for c in base.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(40);
    let slug = match slug.trim_matches('-') {
        "" => "item",
        s => s,
    };
    if !used(slug) {
        return slug.into();
    }
    (2..).map(|n| format!("{slug}-{n}")).find(|id| !used(id)).expect("unbounded range")
}

/// Parses `#RRGGBB` or `#RRGGBBAA` into straight-alpha RGBA in `0..=1`.
pub fn parse_color(s: &str) -> Result<[f32; 4]> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    ensure!(
        matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid color {s:?}, expected #RRGGBB or #RRGGBBAA"
    );
    let mut out = [1.0; 4];
    for (i, v) in out.iter_mut().take(hex.len() / 2).enumerate() {
        *v = f32::from(u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)?) / 255.0;
    }
    Ok(out)
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

impl Config {
    /// Sorts layers, assigns missing active scenes and checks every constraint the engine relies on.
    pub fn normalize(&mut self) -> Result<()> {
        ensure!(
            self.version == CONFIG_VERSION,
            "unsupported config version {} (this build supports {CONFIG_VERSION})",
            self.version
        );
        ensure!(self.displays.len() <= MAX_DISPLAYS, "at most {MAX_DISPLAYS} displays are supported");
        for scene in self.scenes.values_mut() {
            scene.layers.sort_by_key(|l| l.z_index);
            scene.renumber();
        }
        for (id, display) in &mut self.displays {
            let valid =
                display.active_scene.as_ref().and_then(|s| self.scenes.get(s)).is_some_and(|s| &s.target_display == id);
            if !valid {
                display.active_scene =
                    self.scenes.iter().find(|(_, s)| &s.target_display == id).map(|(k, _)| k.clone());
            }
        }
        self.check_hotkeys()?;
        self.validate()
    }

    fn validate(&self) -> Result<()> {
        for (id, d) in &self.displays {
            d.validate(id).with_context(|| format!("display {id:?}"))?;
        }
        for (id, s) in &self.scenes {
            ensure!(valid_id(id), "invalid scene id {id:?}");
            ensure!(
                self.displays.contains_key(&s.target_display),
                "scene {id:?} targets unknown display {:?}",
                s.target_display
            );
            s.validate().with_context(|| format!("scene {id:?}"))?;
        }
        Ok(())
    }
}

impl Display {
    fn validate(&self, id: &str) -> Result<()> {
        ensure!(valid_id(id), "invalid id");
        ensure!(
            (64..=7680).contains(&self.width) && (64..=7680).contains(&self.height),
            "size {}x{} is outside 64..=7680",
            self.width,
            self.height
        );
        ensure!(self.refresh_den > 0, "refresh_den must not be 0");
        ensure!((1.0..=240.0).contains(&self.refresh_hz()), "refresh rate must be 1-240 Hz");
        self.output()?;
        Ok(())
    }
}

impl Scene {
    fn validate(&self) -> Result<()> {
        parse_color(&self.background)?;
        ensure!(self.layers.len() <= MAX_LAYERS, "at most {MAX_LAYERS} layers are supported");
        for (i, l) in self.layers.iter().enumerate() {
            ensure!(self.layer_index(&l.id) == Some(i), "duplicate layer id {:?}", l.id);
            l.validate().with_context(|| format!("layer {:?}", l.id))?;
        }
        Ok(())
    }
}

impl Layer {
    fn validate(&self) -> Result<()> {
        ensure!(valid_id(&self.id), "invalid id");
        let coord = |v: f32| v.is_finite() && v.abs() <= 100_000.0;
        ensure!([self.x, self.y, self.rotation_deg].into_iter().all(coord), "position is not a sane number");
        ensure!([self.width, self.height].into_iter().all(|v| coord(v) && v >= 1.0), "size must be at least 1x1");
        ensure!((0.0..=1.0).contains(&self.opacity), "opacity must be 0-1");
        if let Some(c) = self.crop {
            ensure!(
                [c.x, c.y].into_iter().all(|v| coord(v) && v >= 0.0)
                    && [c.width, c.height].into_iter().all(|v| coord(v) && v >= 1.0),
                "crop needs x/y >= 0 and a size of at least 1x1"
            );
        }
        match &self.source {
            Source::Window { window_selector, process, .. } => ensure!(
                !window_selector.trim().is_empty() || !process.trim().is_empty(),
                "window layers need a window_selector or process"
            ),
            Source::Text { size, color, .. } => {
                ensure!((4.0..=1000.0).contains(size), "font size must be 4-1000");
                parse_color(color)?;
            }
            Source::Color { color } => {
                parse_color(color)?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid() {
        let mut c = Config::default();
        let before = c.clone();
        c.normalize().unwrap();
        assert_eq!(c, before);
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#FF0000").unwrap(), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(parse_color("#00000000").unwrap(), [0.0; 4]);
        for bad in ["", "#FFF", "#GG0000", "#ÄÄÄ", "#+1+1+1"] {
            assert!(parse_color(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ids() {
        assert_eq!(free_id("  My Game! ", |_| false), "my-game");
        assert_eq!(free_id("!!!", |_| false), "item");
        assert_eq!(free_id("a", |s| s == "a" || s == "a-2"), "a-3");
    }

    #[test]
    fn moves_layers() {
        let order = |from, slot| {
            let mut s = Scene::default();
            for id in ["a", "b", "c"] {
                let color = Source::Color { color: "#000000".into() };
                s.layers.push(Layer::new(id.into(), color, 0.0, 0.0, 10.0, 10.0));
            }
            s.move_layer(from, slot);
            s.layers.iter().map(|l| l.id.as_str()).collect::<String>()
        };
        assert_eq!(order(0, 3), "bca");
        assert_eq!(order(0, 2), "bac");
        assert_eq!(order(2, 0), "cab");
        // The gaps next to a layer leave it where it is.
        assert_eq!(order(1, 1), "abc");
        assert_eq!(order(1, 2), "abc");
        assert_eq!(order(3, 0), "abc");
        assert_eq!(order(0, 4), "abc");
    }

    #[test]
    fn rejects_bad_values() {
        let break_with = |f: &dyn Fn(&mut Config)| {
            let mut c = Config::default();
            let layer = Layer::new("a".into(), Source::Color { color: "#000000".into() }, 0.0, 0.0, 10.0, 10.0);
            c.scenes.get_mut("default").unwrap().layers.push(layer);
            assert!(c.clone().normalize().is_ok());
            f(&mut c);
            assert!(c.normalize().is_err());
        };
        break_with(&|c| c.version = 2);
        break_with(&|c| c.displays.get_mut("main").unwrap().width = 0);
        break_with(&|c| c.displays.get_mut("main").unwrap().refresh_den = 0);
        break_with(&|c| c.displays.get_mut("main").unwrap().output = "monitor:".into());
        break_with(&|c| c.scenes.get_mut("default").unwrap().target_display = "x".into());
        break_with(&|c| c.scenes.get_mut("default").unwrap().layers[0].x = f32::NAN);
        break_with(&|c| {
            let l = &mut c.scenes.get_mut("default").unwrap().layers;
            let dup = l[0].clone();
            l.push(dup);
        });
    }

    #[test]
    fn stale_active_scene_is_replaced() {
        let mut c = Config::default();
        c.displays.get_mut("main").unwrap().active_scene = Some("gone".into());
        c.normalize().unwrap();
        assert_eq!(c.displays["main"].active_scene.as_deref(), Some("default"));
    }
}
