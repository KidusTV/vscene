//! Control commands that only change the configuration.
//!
//! Commands work on a copy that replaces the live configuration only if it validates, so a
//! rejected command never leaves a half-applied state behind.

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

use crate::{free_id, valid_id, Config, Display, Layer, Scene};

fn text<'a>(p: &'a Value, key: &str) -> Result<&'a str> {
    p.get(key).and_then(Value::as_str).ok_or_else(|| anyhow!("missing text field {key:?}"))
}

/// Applies the fields of `patch` (except those in `skip`) to `target`.
fn patched<T: serde::Serialize + DeserializeOwned>(target: &T, patch: &Value, skip: &[&str]) -> Result<T> {
    let mut value = serde_json::to_value(target)?;
    let fields = value.as_object_mut().expect("config structs are objects");
    for (k, v) in patch.as_object().context("payload must be an object")? {
        if skip.contains(&k.as_str()) {
            continue;
        }
        if v.is_null() {
            fields.remove(k);
        } else {
            fields.insert(k.clone(), v.clone());
        }
    }
    Ok(serde_json::from_value(value)?)
}

fn to_list<T: serde::Serialize>(items: impl Iterator<Item = (String, T)>) -> Result<Value> {
    items
        .map(|(id, item)| {
            let mut m = Map::from_iter([("id".to_string(), json!(id))]);
            if let Value::Object(fields) = serde_json::to_value(item)? {
                m.extend(fields);
            }
            Ok(Value::Object(m))
        })
        .collect()
}

/// Runs a command. Returns `Ok(None)` if the command is not handled here.
pub fn execute(config: &mut Config, command: &str, p: &Value) -> Result<Option<Value>> {
    let mut next = config.clone();
    let Some(result) = apply(&mut next, command, p)? else {
        return Ok(None);
    };
    next.normalize()?;
    *config = next;
    Ok(Some(result))
}

fn scene<'a>(c: &'a mut Config, id: &str) -> Result<&'a mut Scene> {
    c.scenes.get_mut(id).ok_or_else(|| anyhow!("unknown scene {id:?}"))
}

fn new_id(p: &Value, used: impl Fn(&str) -> bool) -> Result<String> {
    if let Some(id) = p.get("id").and_then(Value::as_str) {
        ensure!(valid_id(id), "invalid id {id:?}");
        ensure!(!used(id), "{id:?} already exists");
        return Ok(id.into());
    }
    Ok(free_id(text(p, "name")?, used))
}

fn apply(c: &mut Config, command: &str, p: &Value) -> Result<Option<Value>> {
    Ok(Some(match command {
        "config.get" => serde_json::to_value(&*c)?,

        "display.list" => to_list(c.displays.clone().into_iter())?,
        "display.create" => {
            let id = new_id(p, |id| c.displays.contains_key(id))?;
            let display = patched(&Display::default(), p, &["id"])?;
            c.displays.insert(id.clone(), display);
            json!({ "display_id": id })
        }
        "display.configure" => {
            let id = text(p, "id")?;
            let d = c.displays.get_mut(id).ok_or_else(|| anyhow!("unknown display {id:?}"))?;
            *d = patched(d, p, &["id"])?;
            json!({ "display_id": id })
        }
        "display.remove" => {
            let id = text(p, "id")?;
            ensure!(c.displays.remove(id).is_some(), "unknown display {id:?}");
            let used: Vec<_> =
                c.scenes.iter().filter(|(_, s)| s.target_display == id).map(|(k, _)| k.as_str()).collect();
            ensure!(used.is_empty(), "display {id:?} is still used by: {}", used.join(", "));
            json!({})
        }

        "scene.list" => to_list(c.scenes.iter().map(|(id, s)| {
            let active = c.displays.get(&s.target_display).and_then(|d| d.active_scene.as_ref()) == Some(id);
            let info = json!({
                "name": s.name, "target_display": s.target_display,
                "layers": s.layers.len(), "hotkey": s.hotkey, "active": active,
            });
            (id.clone(), info)
        }))?,
        "scene.get" => serde_json::to_value(scene(c, text(p, "id")?)?)?,
        "scene.create" => {
            let id = new_id(p, |id| c.scenes.contains_key(id))?;
            let mut base = Scene::default();
            if let Some(first) = c.displays.keys().next() {
                base.target_display = first.clone();
            }
            c.scenes.insert(id.clone(), patched(&base, p, &["id"])?);
            json!({ "scene_id": id })
        }
        "scene.update" => {
            let id = text(p, "id")?;
            let s = scene(c, id)?;
            *s = patched(s, p, &["id"])?;
            json!({ "scene_id": id })
        }
        "scene.activate" => {
            let id = text(p, "id")?;
            let target = scene(c, id)?.target_display.clone();
            if let Some(d) = c.displays.get_mut(&target) {
                d.active_scene = Some(id.into());
            }
            json!({ "scene_id": id, "display_id": target })
        }
        "scene.delete" => {
            let id = text(p, "id")?;
            ensure!(c.scenes.remove(id).is_some(), "unknown scene {id:?}");
            json!({})
        }

        "layer.add" => {
            let s = scene(c, text(p, "scene")?)?;
            let mut fields = p.as_object().cloned().unwrap_or_default();
            fields.remove("scene");
            if !fields.contains_key("id") {
                let base = p.get("source").and_then(Value::as_str).unwrap_or("layer");
                fields.insert("id".into(), json!(s.free_layer_id(base)));
            }
            let mut layer: Layer = serde_json::from_value(fields.into())?;
            if p.get("z_index").is_none() {
                layer.z_index = s.layers.len() as i32;
            }
            let id = layer.id.clone();
            s.layers.push(layer);
            json!({ "layer_id": id })
        }
        "layer.update" | "layer.remove" => {
            let id = text(p, "id")?;
            let s = scene(c, text(p, "scene")?)?;
            let i = s.layer_index(id).ok_or_else(|| anyhow!("unknown layer {id:?}"))?;
            if command == "layer.remove" {
                s.layers.remove(i);
            } else {
                s.layers[i] = patched(&s.layers[i], p, &["scene", "id"])?;
            }
            json!({ "layer_id": id })
        }

        "" => bail!("empty command"),
        _ => return Ok(None),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Config, cmd: &str, p: Value) -> Result<Value> {
        execute(c, cmd, &p).map(|v| v.expect("known command"))
    }

    #[test]
    fn scene_and_layer_lifecycle() {
        let mut c = Config::default();
        let r = run(&mut c, "scene.create", json!({ "name": "Discord Co-Op" })).unwrap();
        assert_eq!(r["scene_id"], "discord-co-op");
        run(&mut c, "scene.activate", json!({ "id": "discord-co-op" })).unwrap();
        assert_eq!(c.displays["main"].active_scene.as_deref(), Some("discord-co-op"));

        let layer = json!({ "scene": "discord-co-op", "source": "text", "text": "hi", "width": 100, "height": 50 });
        assert_eq!(run(&mut c, "layer.add", layer.clone()).unwrap()["layer_id"], "text");
        assert_eq!(run(&mut c, "layer.add", layer).unwrap()["layer_id"], "text-2");
        run(&mut c, "layer.update", json!({ "scene": "discord-co-op", "id": "text", "x": 7, "z_index": 9 })).unwrap();
        let layers = &c.scenes["discord-co-op"].layers;
        assert_eq!((layers[1].id.as_str(), layers[1].x), ("text", 7.0));
        run(&mut c, "layer.remove", json!({ "scene": "discord-co-op", "id": "text" })).unwrap();

        run(&mut c, "scene.delete", json!({ "id": "discord-co-op" })).unwrap();
        assert_eq!(c.displays["main"].active_scene.as_deref(), Some("default"));
    }

    #[test]
    fn rejected_commands_change_nothing() {
        let mut c = Config::default();
        let before = c.clone();
        for (cmd, p) in [
            ("display.configure", json!({ "id": "main", "width": 1 })),
            ("display.remove", json!({ "id": "main" })),
            ("scene.update", json!({ "id": "default", "target_display": "nope" })),
            ("scene.create", json!({ "id": "default", "name": "x" })),
            ("scene.activate", json!({ "id": "nope" })),
            ("scene.activate", json!(null)),
            ("layer.add", json!({ "scene": "default", "source": "window", "width": 5, "height": 5 })),
        ] {
            assert!(run(&mut c, cmd, p).is_err(), "{cmd}");
            assert_eq!(c, before);
        }
        assert!(execute(&mut c, "engine.status", &json!({})).unwrap().is_none());
    }

    #[test]
    fn displays() {
        let mut c = Config::default();
        run(&mut c, "display.create", json!({ "name": "Second", "width": 1280, "height": 720 })).unwrap();
        assert_eq!(run(&mut c, "display.list", json!({})).unwrap().as_array().unwrap().len(), 2);
        run(&mut c, "display.configure", json!({ "id": "second", "output": "monitor:DISPLAY2" })).unwrap();
        assert_eq!(c.displays["second"].output, "monitor:DISPLAY2");
        run(&mut c, "display.remove", json!({ "id": "second" })).unwrap();
    }
}
