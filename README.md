# vscene

**Combine windows, monitors, images and text into one live picture, and share it from Windows.**

[![Build](https://github.com/KidusTV/vscene/actions/workflows/build.yml/badge.svg)](https://github.com/KidusTV/vscene/actions/workflows/build.yml)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4)
![Rust](https://img.shields.io/badge/Rust-stable-B7410E)

vscene is a small scene compositor for Windows 10 and 11, written in Rust. You arrange sources on a
canvas, and vscene shows the result on a screen of its own, in a window or on a second monitor. From there
you can share it with Discord or any other program that captures windows or screens.

![The vscene editor with a game, a chat and a pixelated message](docs/editor.png)

## Contents

- [Features](#features)
- [Installation](#installation)
- [First steps](#first-steps)
- [Sharing in Discord](#sharing-in-discord)
- [Command line](#command-line)
- [Configuration](#configuration)
- [Limitations](#limitations)
- [Building from source](#building-from-source)
- [Architecture](#architecture)
- [Roadmap](#roadmap)

## Features

| Area | What it does |
| --- | --- |
| **Sources** | Windows, monitors, images, text with live placeholders, color areas |
| **Layout** | Move, resize, rotate, crop, opacity, layer order, snapping to edges and centers |
| **Privacy** | Black out, pixelate or blur any area; hotkeys pause all outputs or hide single layers; the editor can hide itself from streams |
| **Scenes** | Several scenes per display, switched by click, global hotkey or command line |
| **Displays** | Up to 8 independent canvases, each with its own size, frame rate and output |
| **Profiles** | Save and load complete setups as TOML files |
| **Automation** | `vscene` command and a JSON [control API](docs/CONTROL_API.md) over a named pipe |
| **Performance** | Frames stay on the GPU and are only drawn when something changes |
| **Recovery** | Reconnects to windows that were closed and reopened, restarts after a GPU reset |

## Installation

**Requirements:** Windows 10 version 2004 or newer, or Windows 11, 64-bit, with a GPU that supports
Direct3D 11.

1. Download `vscene-windows-x64` from the latest successful run on the
   [Actions page](https://github.com/KidusTV/vscene/actions/workflows/build.yml) (you need to be signed
   in to GitHub), or from [Releases](https://github.com/KidusTV/vscene/releases) once there is one.
2. Unpack it into a folder of your choice.
3. Start `vscene-app.exe`.

There is no installer and vscene needs no administrator rights. The programs are not code-signed, so
Windows SmartScreen may show a warning on the first start.

## First steps

1. Click **Window** or **Monitor** in the empty scene, or one of the symbols under *Layers* later.
2. Drag the layer to move it, or drag a corner to resize it. Its properties appear below the list.
3. Click **Choose an output** at the top: *Own screen*, *Window*, or *Full screen on* a second monitor.
4. Add more scenes with **+** at the bottom, and click a scene to show it. Its **...** button leads to its
   name, background and hotkey.
5. If you like, choose your own hotkeys under *Settings* (the gear), *Hotkeys*: press the keys, and they work in every
   program. They can pause, switch scenes, show or hide a layer, and switch a display on or off.

The top of the editor always says whether you are live. While the output is paused, the whole window
turns amber.

If you close the editor while an output is running, vscene asks whether to keep the output running.
To get the editor back, start vscene again or double-click its icon next to the clock.
Without a running output, closing the editor quits vscene.

| Input in the editor | Effect |
| --- | --- |
| Drag with <kbd>Alt</kbd> | No snapping |
| Drag the middle of a side | Change only the width or height; pictures are cut off, not distorted |
| Drag a corner with <kbd>Shift</kbd> | Switch between free and fixed aspect ratio |
| Arrow keys, with <kbd>Shift</kbd> | Move by 1 pixel, by 10 pixels |
| Drag in the *Layers* list, or the arrows below it | Change which layer covers which |
| Eye and lock in the *Layers* list | Hide a layer, or protect it from changes with the mouse |
| <kbd>F11</kbd>, or the arrows at the top right | See the picture in full screen, <kbd>Esc</kbd> to leave |
| Right-click a layer or scene, then *Hotkey…* | Choose the keys that show or hide it |
| Right-click on almost anything | Everything you can do with it |
| <kbd>Delete</kbd> | Remove the selected layer |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>P</kbd> | Pause or resume all outputs (works everywhere, can be changed) |

## Sharing in Discord

### As vscene's own screen

This is the best choice if viewers should also hear sound. On the first start, vscene offers to set up a
screen of its own. You can also do that later by choosing **Own screen** as output. Windows asks for
permission and whether to trust the driver; this is only needed once.

In Discord, share the new entry under *Screens* and turn on sound. Viewers then hear everything your
computer plays, not only the programs in the scene.

- The screen only exists while vscene uses it as output. It disappears when you quit vscene.
- It has the size of the vscene display. For an unusual size, vscene asks for permission once more.
- The mouse cannot get lost in it, because vscene puts it back.
- To remove it completely, choose **vscene > Remove vscene's screen**.

The screen is provided by the open-source
[Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver), which is part of vscene.

### As a window

Set the output to **Window** and pick *vscene Output - vscene* under *Applications* in Discord. Discord
shares no sound this way, because vscene does not play any.

The picture is shared at the size of the window. **Double-click** the output window to make it full
screen, then switch back to your other programs. You can also minimize it: vscene keeps the picture
running, and a click on the taskbar button brings the window back.

### On a second monitor

Choose **Full screen on ...** as output, and share that screen in Discord.

> [!NOTE]
> The primary monitor is not offered as output, because vscene would cover your whole desktop.

### Hiding vscene itself

If you share a whole screen, turn on **Settings > Hide this editor from streams and screenshots**. You still
see the editor, but viewers see what is behind it. The output window stays visible to them, because it is
what you share. File dialogs and the tray menu are not hidden.

## Command line

`vscene.exe` controls the running app:

```powershell
vscene start                                    # start in the tray
vscene status                                   # frame rates and problems
vscene sources                                  # windows and monitors
vscene scene list
vscene scene activate coop
vscene display create --name "Second" --width 1280 --height 720 --refresh 30
vscene display set main --output monitor:virtual
vscene display snapshot main picture.png
vscene profile save streaming
vscene privacy on
```

`vscene --help` lists all commands, and `--json` prints machine-readable output.

## Configuration

Everything you do in the editor is saved in `%APPDATA%\vscene\config.toml`. Profiles are stored next to
it in `profiles\`. To use one of the examples from [`configs`](configs), copy it to `profiles\` and load
it under *Settings*.

```toml
version = 1

[displays.main]
name = "vscene Output"
width = 1920
height = 1080
refresh_num = 60
output = "window"

[scenes.coop]
name = "Co-Op"
target_display = "main"
hotkey = "Ctrl+Alt+1"

[[scenes.coop.layers]]
id = "game"
source = "window"
window_selector = "Minecraft"
x = 0
y = 0
width = 1920
height = 1080
```

All settings are described in [docs/CONFIGURATION.md](docs/CONFIGURATION.md).

## Limitations

- **No audio of its own.** Sound comes from Discord, see [Sharing in Discord](#as-vscenes-own-screen).
- **No HDR.** Output is 8-bit SDR.
- **Protected content** such as many streaming services stays black. Windows enforces this.
- **Quality after sharing** depends on Discord, which compresses the picture itself.

> [!WARNING]
> Use *Blackout* for passwords and other sensitive data. Blurred or pixelated text can sometimes be
> reconstructed.

## Building from source

You need [Rust](https://rustup.rs/) and the Visual Studio Build Tools with the C++ workload.

```powershell
git clone https://github.com/KidusTV/vscene.git
cd vscene
cargo build --release
.\target\release\vscene-app.exe
```

Checks that also run for every push:

```powershell
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Pushing a tag such as `v0.1.0` builds and publishes a release.

<details>
<summary>Cross-compiling from Linux</summary>

```bash
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

</details>

## Architecture

```mermaid
flowchart LR
    cli[vscene CLI] -- named pipe --> state
    editor[Editor and tray] --> state[Shared configuration]
    state --> engine[Engine thread]
    wgc[Windows Graphics Capture] --> engine
    engine --> d3d[Direct3D 11 compositor]
    d3d --> window[Output window]
    d3d --> monitor[Second or virtual monitor]
    d3d -- same texture --> editor
```

| Crate | Responsibility |
| --- | --- |
| [`vscene-core`](crates/vscene-core) | Scene model, validation, geometry, commands. Runs on any OS |
| [`vscene-win`](crates/vscene-win) | Capture, compositor, output windows, control pipe |
| [`vscene-app`](crates/vscene-app) | Editor and tray icon, hosts the engine |
| [`vscene-cli`](crates/vscene-cli) | The `vscene` command |

The original, more extensive design is in [architecture_plan.md](architecture_plan.md) (German). The
current code is a simplified version of it.

## Roadmap

- [x] Direct3D 11 compositor with scenes, layers and privacy effects
- [x] Window and monitor capture
- [x] Editor, tray icon, hotkeys, profiles and command line
- [x] Own screen that exists only while it is used
- [ ] Audio capture and mixing per application
- [ ] Installer and signed programs
- [ ] HDR and 10-bit color

## License

No license has been chosen yet. The bundled Virtual Display Driver is under the
[MIT license](crates/vscene-win/driver/LICENSE).
