# Control API

vscene listens on the named pipe `\\.\pipe\vscene-<SID of the user>`. Only the same Windows user can
connect, and only from the same computer. Each request and each response is one line of JSON.

```json
{"version": 1, "request_id": "42", "command": "scene.activate", "payload": {"id": "coop"}}
```

```json
{"version": 1, "request_id": "42", "status": "ok", "result": {"scene_id": "coop", "display_id": "main"}}
```

```json
{"version": 1, "request_id": "42", "status": "error", "error": "unknown scene \"coop\""}
```

A command that fails changes nothing. A request may be up to 1 MiB long.

The quickest way to try a command is `vscene call`. In PowerShell 7:

```powershell
vscene call layer.update '{"scene": "default", "id": "text", "text": "Hello", "x": 100}'
```

## Commands

| Command | Payload |
| --- | --- |
| `engine.status`, `engine.stop` | |
| `ui.show` | |
| `config.get` | |
| `source.list` | |
| `privacy.set` | `enabled` |
| `display.list` | |
| `display.create` | `name`, optional `id` and any display setting |
| `display.configure` | `id` and the settings to change |
| `display.remove` | `id`. Fails while scenes use the display |
| `display.snapshot` | `id`, `path` of the PNG file to write |
| `scene.list` | |
| `scene.get`, `scene.activate`, `scene.delete` | `id` |
| `scene.create` | `name`, optional `id` and any scene setting |
| `scene.update` | `id` and the settings to change |
| `layer.add` | `scene`, `source`, `width`, `height`, optional `id` and any layer setting |
| `layer.update` | `scene`, `id` and the settings to change |
| `layer.remove` | `scene`, `id` |
| `profile.list` | |
| `profile.save`, `profile.load` | `name` |

The settings are described in [CONFIGURATION.md](CONFIGURATION.md). In an update, `null` resets a setting
to its default.
