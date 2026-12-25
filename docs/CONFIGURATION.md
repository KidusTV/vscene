# Configuration

vscene reads `%APPDATA%\vscene\config.toml` at startup and writes it after every change, so only edit
the file while vscene is not running. Comments are not preserved. If the file is invalid, vscene starts
with the default setup, shows the reason, and keeps the file as `config.broken.toml`.

Set the environment variable `VSCENE_DATA_DIR` to use another folder.

## General

| Setting | Default | Meaning |
| --- | --- | --- |
| `version` | required | Always `1` |
| `application.start_minimized` | `false` | Start in the tray |
| `application.restore_after_boot` | `false` | Start when you sign in |
| `application.hide_editor_from_capture` | `false` | Keep the editor out of streams, recordings and screenshots |
| `application.when_closed` | `"ask"` | What closing the editor does while an output is running: `ask`, `background` or `quit` |
| `hotkeys.privacy` | `"Ctrl+Alt+P"` | Pauses or resumes all outputs. Empty for none |

### Hotkeys

Hotkeys consist of `Ctrl`, `Alt`, `Shift` or `Win` and one key:

- a letter, a digit, or `F1` to `F24`
- `Num0` to `Num9`, `NumPlus`, `NumMinus`, `NumMultiply`, `NumDivide`, `NumDecimal`
- `Left`, `Right`, `Up`, `Down`, `Home`, `End`, `PageUp`, `PageDown`, `Insert`, `Delete`
- `Space`, `Tab`, `Enter`, `Backspace`, `Plus`, `Minus`, `Comma`, `Period`, `Pause`, `ScrollLock`

`F1` to `F24`, `Pause` and `ScrollLock` also work alone. Scenes have their own setting, see below. All
other hotkeys are entries of `[[hotkeys.custom]]`:

```toml
[[hotkeys.custom]]
keys = "Ctrl+Alt+M"
action = "toggle_layer"
scene = "game"
layer = "chat"
```

| `action` | Also needs | Effect |
| --- | --- | --- |
| `pause`, `resume` | | Pauses or resumes all outputs, without the other direction |
| `show_editor` | | Opens the editor |
| `next_scene`, `previous_scene` | `display` | Switches to the next or previous scene |
| `toggle_layer` | `scene`, `layer` | Shows or hides a layer |
| `toggle_display` | `display` | Switches a display on or off |

## `[displays.<id>]`

| Setting | Default | Meaning |
| --- | --- | --- |
| `name` | `"vscene Display"` | Also the title of the output window |
| `width`, `height` | `1920`, `1080` | Canvas size in pixels, 64 to 7680 |
| `refresh_num`, `refresh_den` | `60`, `1` | Highest frame rate as a fraction, 1 to 240 |
| `enabled` | `true` | Disabled displays are not rendered |
| `output` | `"off"` | `off`, `window` or `monitor:<name>` |
| `active_scene` | first scene | Id of the scene that is shown |

A monitor is selected by `primary` (only as a source), `virtual`, its device such as `DISPLAY2`, its id
from `vscene sources --json`, or part of its name. As output, `monitor:virtual` is vscene's own screen, which
is switched on while a display uses it. Without it, the first other virtual monitor is used.

## `[scenes.<id>]`

| Setting | Default | Meaning |
| --- | --- | --- |
| `name` | `"Scene"` | |
| `target_display` | `"main"` | Id of the display |
| `background` | `"#101010"` | `#RRGGBB` |
| `hotkey` | none | Activates the scene |

## `[[scenes.<id>.layers]]`

| Setting | Default | Meaning |
| --- | --- | --- |
| `id` | required | Unique within the scene |
| `source` | required | See below |
| `x`, `y` | `0` | Position of the top-left corner on the canvas |
| `width`, `height` | required | Size on the canvas |
| `rotation_deg` | `0` | Clockwise around the center |
| `opacity` | `1.0` | 0 to 1 |
| `visible`, `locked` | `true`, `false` | |
| `z_index` | `0` | Higher layers cover lower ones |
| `fit` | `"contain"` | `contain`, `cover` or `stretch` |
| `crop` | none | `{ x, y, width, height }` in pixels of the source |
| `effect` | none | `blackout`, `pixelate` or `blur` |

### Sources

| `source` | Settings |
| --- | --- |
| `window` | `window_selector`: part of the title. `process`: program such as `game.exe`. At least one is needed. `cursor`: default `false` |
| `monitor` | `monitor_selector`, `cursor`: default `true` |
| `image` | `path` to a PNG, JPEG, WebP, BMP or GIF file (first frame) |
| `text` | `text`, `font`, `size`, `color`, `bold`, `align`: `left`, `center` or `right` |
| `color` | `color`: `#RRGGBB` or `#RRGGBBAA` |
| `redact` | `mode`: `blackout`, `pixelate` or `blur`. Hides everything below it |

Text can contain `{time}`, `{date}`, `{fps}`, `{frametime}` and `{scene}`.
