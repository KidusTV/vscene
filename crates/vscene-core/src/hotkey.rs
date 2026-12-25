//! Hotkeys such as `Ctrl+Alt+P`: how they are written, and what they do.

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

use crate::Config;

/// `MOD_ALT`, `MOD_CONTROL`, `MOD_SHIFT` and `MOD_WIN`, in the order they are written.
pub const MODIFIERS: [(&str, u32); 4] = [("Ctrl", 2), ("Alt", 1), ("Shift", 4), ("Win", 8)];

/// Keys with a name of their own, and their virtual key codes.
const NAMED: [(&str, u32); 25] = [
    ("Pause", 0x13),
    ("ScrollLock", 0x91),
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("NumMultiply", 0x6A),
    ("NumPlus", 0x6B),
    ("NumMinus", 0x6D),
    ("NumDecimal", 0x6E),
    ("NumDivide", 0x6F),
    ("Plus", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    /// `MOD_ALT` = 1, `MOD_CONTROL` = 2, `MOD_SHIFT` = 4, `MOD_WIN` = 8.
    pub modifiers: u32,
    pub key: u32,
}

/// What a hotkey does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// Pauses or resumes all outputs.
    TogglePause,
    /// Never resumes by accident.
    Pause,
    Resume,
    ShowEditor,
    Scene {
        scene: String,
    },
    NextScene {
        display: String,
    },
    PreviousScene {
        display: String,
    },
    ToggleLayer {
        scene: String,
        layer: String,
    },
    ToggleDisplay {
        display: String,
    },
}

/// A hotkey for one of the actions that have no setting of their own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub keys: String,
    #[serde(flatten)]
    pub action: Action,
}

impl Action {
    /// Whether everything it refers to still exists.
    pub fn exists(&self, config: &Config) -> bool {
        match self {
            Action::Scene { scene } => config.scenes.contains_key(scene),
            Action::NextScene { display } | Action::PreviousScene { display } | Action::ToggleDisplay { display } => {
                config.displays.contains_key(display)
            }
            Action::ToggleLayer { scene, layer } => {
                config.scenes.get(scene).is_some_and(|s| s.layer_index(layer).is_some())
            }
            _ => true,
        }
    }

    pub fn label(&self, config: &Config) -> String {
        let scene = |id: &String| config.scenes.get(id).map_or(id.clone(), |s| s.name.clone());
        let on = |id: &String| match config.displays.get(id) {
            Some(d) if config.displays.len() > 1 => format!(" on {}", d.name),
            _ => String::new(),
        };
        match self {
            Action::TogglePause => "Pause or resume".into(),
            Action::Pause => "Pause".into(),
            Action::Resume => "Resume".into(),
            Action::ShowEditor => "Open the editor".into(),
            Action::Scene { scene: id } => format!("Show “{}”", scene(id)),
            Action::NextScene { display } => format!("Next scene{}", on(display)),
            Action::PreviousScene { display } => format!("Previous scene{}", on(display)),
            Action::ToggleLayer { scene: id, layer } => format!("Show or hide “{layer}” in “{}”", scene(id)),
            Action::ToggleDisplay { display } => match config.displays.get(display) {
                Some(d) => format!("Switch “{}” on or off", d.name),
                None => display.clone(),
            },
        }
    }

    /// Carries out an action that changes the configuration. Returns false for all others.
    pub fn apply(&self, config: &mut Config) -> bool {
        match self {
            Action::TogglePause | Action::Pause | Action::Resume | Action::ShowEditor => return false,
            Action::Scene { scene } => {
                let display = config.scenes.get(scene).map(|s| s.target_display.clone());
                if let Some(d) = display.and_then(|d| config.displays.get_mut(&d)) {
                    d.active_scene = Some(scene.clone());
                }
            }
            Action::NextScene { display } => config.step_scene(display, 1),
            Action::PreviousScene { display } => config.step_scene(display, -1),
            Action::ToggleLayer { scene, layer } => {
                if let Some(s) = config.scenes.get_mut(scene) {
                    if let Some(i) = s.layer_index(layer) {
                        s.layers[i].visible = !s.layers[i].visible;
                    }
                }
            }
            Action::ToggleDisplay { display } => {
                if let Some(d) = config.displays.get_mut(display) {
                    d.enabled = !d.enabled;
                }
            }
        }
        true
    }
}

impl Config {
    fn step_scene(&mut self, display: &str, step: isize) {
        let ids: Vec<_> =
            self.scenes.iter().filter(|(_, s)| s.target_display == display).map(|(id, _)| id.clone()).collect();
        let Some(d) = self.displays.get_mut(display) else { return };
        let now = ids.iter().position(|id| Some(id) == d.active_scene.as_ref());
        if let Some(now) = now {
            d.active_scene = Some(ids[(now as isize + step).rem_euclid(ids.len() as isize) as usize].clone());
        }
    }

    /// All hotkeys that are set.
    pub fn bindings(&self) -> Vec<Binding> {
        let mut all = vec![Binding { keys: self.hotkeys.privacy.clone(), action: Action::TogglePause }];
        let scene = |(id, s): (&String, &crate::Scene)| Binding {
            keys: s.hotkey.clone(),
            action: Action::Scene { scene: id.clone() },
        };
        all.extend(self.scenes.iter().map(scene));
        all.extend(self.hotkeys.custom.iter().cloned());
        all.retain(|b| !b.keys.trim().is_empty());
        all
    }

    /// The keys for an action, or an empty text.
    pub fn hotkey(&self, action: &Action) -> String {
        self.bindings().into_iter().find(|b| b.action == *action).map(|b| b.keys.trim().into()).unwrap_or_default()
    }

    /// Sets the keys for an action and takes them away from any other. Empty keys remove the hotkey.
    pub fn set_hotkey(&mut self, action: &Action, keys: &str) {
        while let Some(other) = self.uses_hotkey(keys, action) {
            self.put_hotkey(&other, "");
        }
        self.put_hotkey(action, keys);
    }

    /// Another action that already has these keys.
    pub fn uses_hotkey(&self, keys: &str, except: &Action) -> Option<Action> {
        let wanted = parse(keys).ok()?;
        self.bindings()
            .into_iter()
            .find(|b| b.action != *except && parse(&b.keys).ok() == Some(wanted))
            .map(|b| b.action)
    }

    fn put_hotkey(&mut self, action: &Action, keys: &str) {
        match action {
            Action::TogglePause => self.hotkeys.privacy = keys.into(),
            Action::Scene { scene } => {
                if let Some(s) = self.scenes.get_mut(scene) {
                    s.hotkey = keys.into();
                }
            }
            _ => {
                let custom = &mut self.hotkeys.custom;
                match custom.iter_mut().find(|b| b.action == *action) {
                    Some(b) => b.keys = keys.into(),
                    None => custom.push(Binding { keys: keys.into(), action: action.clone() }),
                }
                custom.retain(|b| !b.keys.is_empty());
            }
        }
    }

    pub(crate) fn check_hotkeys(&mut self) -> Result<()> {
        // A hotkey goes with the scene, layer or display it was for.
        let custom = std::mem::take(&mut self.hotkeys.custom);
        self.hotkeys.custom = custom.into_iter().filter(|b| b.action.exists(self)).collect();
        for b in self.bindings() {
            parse(&b.keys).with_context(|| format!("hotkey for {}", b.action.label(self)))?;
        }
        Ok(())
    }
}

/// Writes a hotkey with its modifiers in the usual order.
pub fn write(modifiers: u32, key: &str) -> String {
    let names = MODIFIERS.iter().filter(|m| modifiers & m.1 != 0).map(|m| m.0);
    names.chain((!key.is_empty()).then_some(key)).collect::<Vec<_>>().join("+")
}

fn key_code(name: &str) -> Option<u32> {
    if let Some(named) = NAMED.iter().find(|n| n.0.eq_ignore_ascii_case(name)) {
        return Some(named.1);
    }
    let name = name.to_ascii_uppercase();
    let number = |prefix: &str| name.strip_prefix(prefix)?.parse::<u32>().ok();
    match name.as_bytes() {
        [c @ (b'A'..=b'Z' | b'0'..=b'9')] => Some(u32::from(*c)),
        _ => match (number("F"), number("NUM")) {
            (Some(n @ 1..=24), _) => Some(0x6F + n),
            (_, Some(n @ 0..=9)) => Some(0x60 + n),
            _ => None,
        },
    }
}

/// Keys that nobody types text with work alone. All others would be lost to every program.
pub fn works_alone(key: u32) -> bool {
    (0x70..=0x87).contains(&key) || matches!(key, 0x13 | 0x91)
}

pub fn parse(s: &str) -> Result<Hotkey> {
    let mut modifiers = 0;
    let mut key = None;
    for part in s.split('+').map(str::trim) {
        match part.to_uppercase().as_str() {
            "ALT" => modifiers |= 1,
            "CTRL" | "STRG" | "CONTROL" => modifiers |= 2,
            "SHIFT" => modifiers |= 4,
            "WIN" => modifiers |= 8,
            _ => {
                ensure!(key.is_none(), "hotkey {s:?} has more than one key");
                let Some(code) = key_code(part) else { bail!("unknown key {part:?} in hotkey {s:?}") };
                key = Some(code);
            }
        }
    }
    let Some(key) = key else { bail!("hotkey {s:?} has no key") };
    ensure!(modifiers != 0 || works_alone(key), "hotkey {s:?} needs a modifier such as Ctrl or Alt");
    Ok(Hotkey { modifiers, key })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Layer, Scene, Source};

    #[test]
    fn parses() {
        let key = |s: &str| parse(s).map(|h| (h.modifiers, h.key)).unwrap();
        assert_eq!(key("Ctrl+Alt+P"), (3, 0x50));
        assert_eq!(key("strg + f12"), (2, 0x7B));
        assert_eq!(key("F1"), (0, 0x70));
        assert_eq!(key("Pause"), (0, 0x13));
        assert_eq!(key("alt+num7"), (1, 0x67));
        assert_eq!(key("Win+Shift+PageUp"), (12, 0x21));
        for bad in ["", "A", "Num5", "Left", "Ctrl", "Ctrl+A+B", "Ctrl+F25", "Ctrl+Num10", "Ctrl+Ä", "Ctrl++"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert_eq!(write(15, "P"), "Ctrl+Alt+Shift+Win+P");
        assert_eq!(write(1, ""), "Alt");
        assert!(NAMED.iter().all(|n| parse(&write(2, n.0)).is_ok_and(|h| h.key == n.1)));
    }

    fn config() -> Config {
        let mut c = Config::default();
        let color = Source::Color { color: "#000000".into() };
        c.scenes.get_mut("default").unwrap().layers.push(Layer::new("cam".into(), color, 0.0, 0.0, 10.0, 10.0));
        c.scenes.insert("second".into(), Scene::default());
        c.normalize().unwrap();
        c
    }

    #[test]
    fn keys_belong_to_one_action() {
        let mut c = config();
        let layer = Action::ToggleLayer { scene: "default".into(), layer: "cam".into() };
        let scene = Action::Scene { scene: "second".into() };
        c.set_hotkey(&layer, "Ctrl+Alt+P");
        assert_eq!((c.hotkey(&layer).as_str(), c.hotkeys.privacy.as_str()), ("Ctrl+Alt+P", ""));
        assert_eq!(c.uses_hotkey("alt+ctrl+p", &scene), Some(layer.clone()));
        c.set_hotkey(&scene, "Alt+Ctrl+P");
        assert!(c.hotkeys.custom.is_empty());
        c.set_hotkey(&scene, "");
        assert!(c.bindings().is_empty());
        c.normalize().unwrap();
    }

    #[test]
    fn survives_saving_and_goes_with_its_target() {
        let mut c = config();
        let layer = Action::ToggleLayer { scene: "default".into(), layer: "cam".into() };
        c.set_hotkey(&layer, "Ctrl+Num1");
        c.set_hotkey(&Action::Pause, "F9");
        c.set_hotkey(&Action::NextScene { display: "main".into() }, "Ctrl+Right");
        c.normalize().unwrap();
        let saved = crate::store::parse(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(saved, c);
        c.scenes.get_mut("default").unwrap().layers.clear();
        c.normalize().unwrap();
        assert_eq!((c.hotkey(&layer).as_str(), c.hotkeys.custom.len()), ("", 2));
    }

    #[test]
    fn changes_the_configuration() {
        let mut c = config();
        let next = Action::NextScene { display: "main".into() };
        let active = |c: &Config| c.displays["main"].active_scene.clone().unwrap();
        assert!(next.apply(&mut c));
        assert_eq!(active(&c), "second");
        next.apply(&mut c);
        assert_eq!(active(&c), "default");
        Action::PreviousScene { display: "main".into() }.apply(&mut c);
        assert_eq!(active(&c), "second");
        Action::Scene { scene: "default".into() }.apply(&mut c);
        assert_eq!(active(&c), "default");
        Action::ToggleLayer { scene: "default".into(), layer: "cam".into() }.apply(&mut c);
        assert!(!c.scenes["default"].layers[0].visible);
        Action::ToggleDisplay { display: "main".into() }.apply(&mut c);
        assert!(!c.displays["main"].enabled);
        assert!(!Action::Pause.apply(&mut c));
        // Targets that are gone do nothing.
        Action::Scene { scene: "x".into() }.apply(&mut c);
        Action::NextScene { display: "x".into() }.apply(&mut c);
        c.normalize().unwrap();
    }
}
