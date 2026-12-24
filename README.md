vscene

Virtual Displays. Unlimited Scenes. One Windows Desktop.

vscene is a lightweight, GPU-accelerated virtual display and scene compositing application for Windows 10 and Windows 11, built with Rust and native Windows graphics technologies.

Create virtual monitors, combine windows, displays and custom visual elements into flexible scenes, and share the result as a real Windows display — for example, through Discord screen sharing.

Designed around performance, low latency and minimal resource consumption, vscene aims to keep the entire graphics pipeline GPU-resident wherever technically possible.

Features
🖥️ Virtual Displays

Create and manage multiple virtual monitors directly within Windows.

Dynamically create and remove virtual displays.
Configure resolution and refresh rate.
Support display rotation and DPI scaling.
Planned HDR and 10-bit color support.
Native Windows display integration through Indirect Display Driver (IddCx).
Make virtual displays available to applications such as Discord.
🎨 Scene Compositing

Combine multiple visual sources into a single virtual display.

Capture entire physical monitors.
Capture individual application windows.
Select and crop specific screen regions.
Arrange multiple sources in customizable layouts.
Add text, images, overlays, badges and statistics.
Control position, size, rotation, opacity and layer order.
Create reusable scenes and profiles.
⚡ GPU-Accelerated Rendering

Performance is a core design principle.

Native Direct3D 11 rendering.
GPU-based composition.
Shared GPU resources and NT handles.
Explicit GPU synchronization using fences where supported.
Avoid unnecessary CPU readbacks.
Bounded frame queues and resource pools.
Adaptive frame pacing and backpressure handling.

The goal is lossless internal GPU processing wherever the selected formats and operations permit it.

Important: Lossless internal rendering does not guarantee lossless streaming. External applications such as Discord control their own encoding, compression, chroma subsampling and transmission.

🎥 Capture Backends

vscene uses native Windows capture technologies.

Technology	Purpose
Windows Graphics Capture	Window and monitor capture
DXGI Desktop Duplication	Alternative monitor capture and fallback
Direct3D 11	GPU resource management and composition
IddCx	Virtual display output
🔊 Audio Routing

Audio is handled independently from the virtual display pipeline.

WASAPI loopback capture.
Application-specific audio capture.
Independent audio buses per scene or virtual display.
Per-source volume and mute controls.
Audio mixing and routing.
Optional integration with virtual audio endpoints.

Note: Discord does not automatically capture audio from a virtual monitor. Audio routing must be configured separately.

🔒 Privacy & Redaction

Keep sensitive information out of shared scenes.

Blackout zones.
Blur and pixelation effects.
Custom privacy masks.
Notification protection.
Configurable safe zones for overlays and webcams.
🎛️ Profiles & Automation
Save and restore scene configurations.
Switch between presets.
Global hotkeys.
Automatic restoration after reboot.
Sleep/resume recovery.
Headless operation through CLI.
JSON-based Named Pipe control API.
🛡️ Reliability
Separate UI, engine and driver processes.
Automatic recovery from GPU device resets.
Capture source reconnection.
Monitor hotplug handling.
Bounded GPU resource allocation.
Watchdog and health monitoring.
Architecture

vscene is built as a Rust Cargo workspace with a minimal native Windows driver component.

text
                    VSCENE
                       |
          +------------+------------+
          |                         |
       UI / CLI                IPC Control
          |                         |
          +------------+------------+
                       |
                  Core Engine
                       |
          +------------+------------+
          |            |            |
       Capture      Compositor     Audio
          |            |            |
         WGC         D3D11         WASAPI
         DXGI          |
                       |
                Shared GPU Resources
                       |
                  IddCx Bridge
                       |
                UMDF2 Display Driver
                       |
                       v
                Windows Virtual
                    Monitor
                       |
                       v
                 Discord / Apps

Technology Stack
Component	Technology
Core application	Rust
Virtual display	Windows IddCx
Driver framework	UMDF 2
Primary graphics API	Direct3D 11
Graphics interop	DXGI / Shared NT Handles
Window capture	Windows Graphics Capture
Monitor capture	DXGI Desktop Duplication
Audio	WASAPI
IPC	Windows Named Pipes
Configuration	TOML / JSON
User interface	Lightweight Windows Tray UI
Workspace Structure
text
vscene/
|
+-- Cargo.toml
+-- Cargo.lock
+-- README.md
|
+-- crates/
|   +-- core-engine/
|   +-- compositor-d3d/
|   +-- idd-bridge/
|   +-- capture-win/
|   +-- audio-wasapi/
|   +-- ipc-control/
|   +-- shared-protocol/
|   +-- config-store/
|   +-- diagnostics/
|   +-- ui-tray/
|   +-- cli/
|
+-- driver/
|   +-- idd/
|
+-- configs/
|   +-- default.toml
|   +-- discord-coop.toml
|   +-- coding-chat.toml
|
+-- docs/
|   +-- ARCHITECTURE_PLAN.md
|   +-- DRIVER_SETUP.md
|   +-- IPC_PROTOCOL.md
|   +-- PERFORMANCE.md
|   +-- SECURITY.md
|   +-- TESTING.md
|
+-- tools/
|   +-- build-driver.ps1
|   +-- build-release.ps1
|   +-- install-dev.ps1
|   +-- uninstall-dev.ps1
|
+-- tests/
    +-- integration/
    +-- benchmarks/

Requirements
Operating System
Windows 10 x64 (version 2004 / build 19041 or newer).
Windows 11 x64.

Linux and macOS are explicitly out of scope.

Development Environment
Rust stable toolchain.
Visual Studio 2022 with C++ development tools.
Windows SDK.
Windows Driver Kit (WDK).
Git.
PowerShell.
Hardware
Direct3D 11-compatible GPU.
Updated GPU drivers.
Sufficient GPU memory for the configured number of displays and capture sources.

A dedicated GPU is not mandatory, but performance depends on the available hardware.

Getting Started

vscene is being developed incrementally. The initial development workflow focuses on getting a real virtual display working before implementing the complete scene editor.

1. Clone the Repository
powershell
git clone <repository-url>
cd vscene

2. Install Rust

Install Rust through rustup:

https://rustup.rs/

Verify:

powershell
rustc --version
cargo --version

3. Build the Rust Workspace
powershell
cargo build --workspace

4. Build the Display Driver

The IddCx driver is built separately using Visual Studio and the Windows Driver Kit.

See:

docs/DRIVER_SETUP.md
tools/build-driver.ps1
5. Install the Development Driver

Development driver installation requires an appropriately configured Windows test environment.

powershell
.\tools\install-dev.ps1


Warning: Test-signing and driver installation affect Windows security settings. Use an isolated development machine or VM. Never install an untrusted display driver on your primary system.

Development Roadmap

vscene follows a milestone-based development strategy.

Milestone	Scope	Status
M0	IddCx driver and first virtual display	Planned
M1	Rust engine and GPU frame pipeline	Planned
M2	WGC, DXGI and scene compositing	Planned
M3	Multi-display, profiles and UI	Planned
M4	WASAPI, recovery and resilience	Planned
M5	Optimization, signing and release	Planned
M0 – First Virtual Display

The first milestone establishes the Windows display infrastructure.

Minimal IddCx driver.
Virtual monitor enumeration.
Display mode configuration.
Initial swapchain implementation.
Static test output.
M1 – GPU Pipeline

The Rust engine starts producing frames.

D3D11 device management.
Shared GPU textures.
NT Handle transfer.
GPU synchronization.
IPC communication.
Dynamic 1080p60 output.
M2 – Capture & Compositing
WGC integration.
DXGI fallback.
Window and monitor capture.
Scene and layer system.
Basic overlays.
Discord compatibility testing.
M3 – Full Scene Management
Multiple virtual displays.
Profiles and presets.
Smart snapping.
Privacy masks.
Tray interface.
Global hotkeys.
M4 – Audio & Recovery
WASAPI loopback.
Application audio capture.
Independent audio buses.
Device-loss recovery.
Sleep/resume handling.
M5 – Production Release
Driver signing.
Installer and uninstaller.
Performance optimization.
Long-running stability tests.
Documentation.
Release packaging.
Performance Goals

Performance targets for the initial reference configuration:

Metric	Target
Output resolution	1920 × 1080
Refresh rate	60 Hz
Compositor p99	Under 4 ms
Compositor CPU idle	Under 1%
GPU idle	Near zero when inactive
Output buffering	Three frames
Normal frame path	No CPU pixel readbacks
Queue growth	Strictly bounded

These are engineering targets, not guaranteed performance specifications.

Actual results depend on GPU, driver, capture sources, display configuration and scene complexity.

Configuration Example

Example configs/default.toml:

toml
version = 1

[application]
start_minimized = true
restore_after_boot = true
performance_guard = true

[displays.main]
name = "vscene Virtual Display"
width = 1920
height = 1080
refresh_num = 60
refresh_den = 1
dpi = 100
rotation = 0
color_space = "srgb"
enabled = true

[scenes.default]
name = "Default Scene"
target_display = "main"
background = "#101010"


Configuration files use TOML for readability and JSON for programmatic control.

Command-Line Interface

The planned CLI supports headless operation.

Examples:

powershell
vscene status

powershell
vscene display list

powershell
vscene display create --name "Discord Output" --width 1920 --height 1080 --refresh 60

powershell
vscene scene list

powershell
vscene scene activate discord-coop

powershell
vscene profile save discord-coop


These commands describe the intended interface and may not all be available in the current development build.

Security & Driver Signing

vscene uses a native Windows display driver.

Driver installation and distribution therefore require particular care.

Development builds use an isolated test-signing environment.
Production builds require the applicable Microsoft driver-signing process.
Administrative privileges are reserved for driver installation and system-level operations.
The main application should run with standard user privileges wherever possible.
Named Pipe communication uses explicit access-control rules.
GPU resource handles have defined ownership and lifecycle rules.

The application must never require disabling Windows security features as a normal runtime requirement.

Documentation
Document	Description
docs/ARCHITECTURE_PLAN.md	Complete system architecture and implementation roadmap
docs/DRIVER_SETUP.md	WDK setup and driver development
docs/IPC_PROTOCOL.md	Engine and driver communication
docs/PERFORMANCE.md	GPU, CPU and memory optimization
docs/SECURITY.md	Permissions and driver security
docs/TESTING.md	Integration tests and benchmarking
Project Principles

vscene follows a few fundamental engineering principles:

Lightweight first: Avoid unnecessary services, abstractions and background work.
GPU-first: Keep pixels on the GPU whenever technically possible.
Native Windows integration: Use the Windows graphics stack instead of reinventing it.
Crash isolation: A UI crash must not automatically take down the display infrastructure.
Explicit resource ownership: Every GPU resource and shared handle has a defined lifecycle.
Bounded resource usage: No unbounded queues or uncontrolled allocations.
Modular architecture: Capture, rendering, audio and display management remain independently replaceable.
Incremental development: A working virtual display comes before advanced features.
Contributing

Contributions are welcome once the development workflow and repository conventions are established.

Before submitting changes:

Keep Windows-specific code isolated in the appropriate crates.
Avoid unnecessary dependencies.
Document unsafe Rust and FFI boundaries.
Include tests for resource lifecycle changes.
Avoid introducing CPU readbacks into the rendering path.
Preserve the separation between engine and driver.
Run formatting and tests.
powershell
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets

License

The project license has not yet been finalized.

Vision

vscene turns your Windows desktop into a flexible virtual workspace.

Whether you want to combine a game and chat window, create a custom Discord streaming layout, build multiple virtual monitors or automate complex desktop scenes, vscene aims to provide a lightweight native solution without the overhead of a full streaming studio.

One desktop. Multiple displays. Unlimited possibilities.
