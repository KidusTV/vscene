//! Loading and saving configurations and profiles.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};

use crate::{valid_id, Config};

pub fn parse(text: &str) -> Result<Config> {
    let mut config: Config = toml::from_str(text)?;
    config.normalize()?;
    Ok(config)
}

pub fn load(path: &Path) -> Result<Config> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text).with_context(|| format!("loading {}", path.display()))
}

/// Writes to a temporary file first so a crash never leaves a half-written configuration.
pub fn save(path: &Path, config: &Config) -> Result<()> {
    let text = toml::to_string_pretty(config)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))
}

/// Files below `%APPDATA%\vscene`.
#[derive(Clone, Debug)]
pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.toml")
    }

    /// Loads the configuration. A broken file is kept as `config.broken.toml` and reported.
    pub fn load_or_default(&self) -> (Config, Option<String>) {
        let path = self.config_path();
        if !path.exists() {
            return (Config::default(), None);
        }
        match load(&path) {
            Ok(c) => (c, None),
            Err(e) => {
                let backup = self.dir.join("config.broken.toml");
                let kept = match fs::copy(&path, &backup) {
                    Ok(_) => format!("kept as {}", backup.display()),
                    Err(e) => format!("backup failed: {e}"),
                };
                (Config::default(), Some(format!("{e:#} ({kept})")))
            }
        }
    }

    fn profile_path(&self, name: &str) -> Result<PathBuf> {
        ensure!(valid_id(name), "invalid profile name {name:?}: use letters, digits, '-' and '_'");
        Ok(self.dir.join("profiles").join(format!("{name}.toml")))
    }

    pub fn save_profile(&self, name: &str, config: &Config) -> Result<()> {
        save(&self.profile_path(name)?, config)
    }

    pub fn load_profile(&self, name: &str) -> Result<Config> {
        load(&self.profile_path(name)?)
    }

    pub fn profiles(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.dir.join("profiles"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
            .collect();
        names.sort();
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn shipped_configs_load_and_roundtrip() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs");
        let mut n = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let config = load(&entry.unwrap().path()).unwrap();
            let text = toml::to_string_pretty(&config).unwrap();
            assert_eq!(parse(&text).unwrap(), config, "{text}");
            n += 1;
        }
        assert_eq!(n, 3);
    }

    #[test]
    fn readme_example_is_valid() {
        let readme = include_str!("../../../README.md").replace('\r', "");
        let example = readme.split("```toml\n").nth(1).unwrap().split("```").next().unwrap();
        assert_eq!(parse(example).unwrap().displays["main"].active_scene.as_deref(), Some("coop"));
    }

    #[test]
    fn every_source_roundtrips() {
        let mut c = Config::default();
        let s = c.scenes.get_mut("default").unwrap();
        let sources = [
            Source::Window { window_selector: "a".into(), process: "b.exe".into(), cursor: true },
            Source::Monitor { monitor_selector: "primary".into(), cursor: false },
            Source::Image { path: r"C:\x\ü.png".into() },
            Source::Text {
                text: "Hi\n\"{time}\"".into(),
                font: "Arial".into(),
                size: 12.5,
                color: "#FFFFFF80".into(),
                bold: true,
                align: Align::Right,
            },
            Source::Color { color: "#123456".into() },
            Source::Redact { mode: Effect::Blur },
        ];
        for (i, src) in sources.into_iter().enumerate() {
            let mut l = Layer::new(format!("l{i}"), src, 1.0, 2.5, 30.0, 40.0);
            l.crop = Some(Crop { x: 0.0, y: 0.0, width: 5.0, height: 5.0 });
            l.effect = Some(Effect::Pixelate);
            s.layers.push(l);
        }
        c.normalize().unwrap();
        assert_eq!(parse(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
    }

    #[test]
    fn profile_files() {
        let dir = std::env::temp_dir().join(format!("vscene-test-{}", std::process::id()));
        let store = Store { dir: dir.clone() };
        store.save_profile("coop", &Config::default()).unwrap();
        store.save_profile("coop", &Config::default()).unwrap();
        assert_eq!(store.profiles(), ["coop"]);
        assert_eq!(store.load_profile("coop").unwrap(), Config::default());
        assert!(store.save_profile("../evil", &Config::default()).is_err());
        fs::write(store.config_path(), "version = 1\n[displays.a]\nwidth = 0").unwrap();
        let (c, err) = store.load_or_default();
        assert_eq!(c, Config::default());
        assert!(err.is_some() && dir.join("config.broken.toml").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
