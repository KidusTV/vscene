Windows Virtual Display & Scene Compositor
Architektur- und Implementierungsplan

Dokument: docs/ARCHITECTURE_PLAN.md
Projektname (Arbeitstitel): VScene
Plattform: Windows 10 / Windows 11 x64
Implementierung: Rust + minimale C++/WDK-Treiberschicht
Rendering: Direct3D 11 (primär), Direct3D 12 (optional)
Display-Technologie: Windows Indirect Display Driver Class Extension (IddCx)
Capture: Windows Graphics Capture (WGC), DXGI Desktop Duplication
Audio: WASAPI / Application Loopback
Lizenzstrategie: Noch festzulegen; bevorzugt permissive Lizenzen für die Rust-Komponenten.

1. Executive Summary & Non-Goals
1.1 Produktziel

VScene ist eine ressourcenschonende Windows-Anwendung zur Erstellung, Verwaltung und Nutzung von einem oder mehreren virtuellen Monitoren.

Das Produkt besteht aus:

Einem virtuellen Display-Subsystem auf Basis von IddCx.
Einer Rust-basierten GPU-Compositing-Engine.
Einer Capture-Schicht für physische Displays, Fenster und Bildregionen.
Einer Scene-Engine für frei kombinierbare Layouts.
Einer Audio-Engine für unabhängiges Audio-Capture und Routing.
Einer lokalen IPC-Control-API.
Einer schlanken Tray-Oberfläche und CLI.

Der Benutzer kann beispielsweise:

Einen virtuellen Monitor mit 1920 × 1080 und 60 Hz erstellen.
Ein physisches Display als Layer verwenden.
Ein einzelnes Fenster darüber positionieren.
Eine Region eines anderen Monitors hinzufügen.
Text, Statusinformationen, Bilder und Overlays rendern.
Sensible Bereiche schwärzen oder weichzeichnen.
Das resultierende Bild als echten Windows-Monitor bereitstellen.
Den virtuellen Monitor in Discord unter „Bildschirme“ auswählen.
Ein separates Audio-Mix-Bus konfigurieren.
1.2 Windows-only-Scope

Unterstützt werden ausschließlich:

Windows 10 x64, mindestens Version 2004 (Build 19041), als Mindestziel für die geplante Audio- und Capture-Funktionskombination.
Windows 11 x64, alle vom jeweiligen Release unterstützten IddCx-/WDK-Versionen.
Direct3D 11.
DXGI.
Windows Graphics Capture.
DXGI Desktop Duplication.
WASAPI.
IddCx / UMDF 2.

Linux und macOS sind ausdrücklich Out-of-Scope für die erste Produktgeneration.

Die Architektur erhält trotzdem Backend-Traits, damit weitere Plattformen später ergänzt werden können.

Wichtig: Die konkrete Treiber- und SDK-Kompatibilität wird für jede unterstützte Windows-Version gegen die verwendete WDK-Version getestet. Die Mindestversion des Gesamtprodukts ist nicht automatisch die Mindestversion jeder optionalen API.

1.3 Nicht-Ziele

Nicht Bestandteil der ersten Version:

Eigener Video-Streaming-Server.
Eigener Discord-Client oder Discord-Plugin.
Manipulation oder Injektion in Discord.
Eigener Netzwerk-Video-Encoder.
Garantie einer bit-exakten Übertragung über Discord.
Linux/macOS-Unterstützung.
Kernel-Mode-Grafiktreiber.
Allgemeiner Ersatz für OBS.
Virtuelle Audio-Hardware als zwingende Voraussetzung.
Hardware-Video-Encoding als Voraussetzung für die Compositor-Funktion.
1.4 Qualitätsziele
Bereich	Ziel
Virtuelle Displays	1–8 konfigurierbare Displays
Primärer MVP-Modus	1 Display, 1080p60
Erweiterte Auflösung	Bis 4K60, abhängig von GPU und Treiber
Rendering	GPU-resident
CPU-Readbacks	Keine im normalen Frame-Pfad
Capture-Latenz	Möglichst ein bis zwei Frames
Compositor-Frametimes	p99 unter 4 ms bei 1080p60 auf Referenzhardware
Idle-CPU	Unter 1 % auf Referenzsystem
Idle-GPU	Nahezu 0 %, wenn keine Frames erforderlich sind
Konfiguration	TOML und JSON
Control	Named Pipes
Wiederherstellung	Nach Sleep, Display-Wechsel und Engine-Neustart
Isolation	UI, Engine und Treiber getrennt

Diese Werte sind Entwicklungsziele, keine universellen Garantien. Jede Messung muss mit definierter Hardware, Treiberversion und Testszene dokumentiert werden.

2. Systemübersicht & Crate-Graph
2.1 Architekturübersicht

Die Anwendung wird in vier logische Ebenen unterteilt.

Ebene A: Windows Platform
IddCx / UMDF 2
WGC
DXGI Desktop Duplication
Direct3D 11
WASAPI
Windows Audio Endpoint APIs
Windows Display Configuration APIs
Ebene B: Native Bridge

Minimale C++-Komponenten für:

IddCx-Callbacks.
UMDF-Lifecycle.
D3D11-Swapchain-Verarbeitung.
Native Shared-Resource-Verwaltung.
COM-/WinRT-Interoperabilität, soweit erforderlich.

Diese Ebene enthält möglichst wenig Produktlogik.

Ebene C: Rust Core
Scene-Management.
Layer-Management.
Scheduling.
GPU-Compositing.
Audio-Routing.
IPC.
Profilverwaltung.
Fehlerbehandlung.
Monitoring.
Ebene D: User Interface
Tray-App.
CLI.
Optionaler Scene-Editor.
Hotkeys.
Statusanzeigen.
2.2 Datenfluss
text
 PHYSICAL WINDOWS DESKTOP
           |
           +---------------------+
           |                     |
           v                     v
    WGC Capture          DXGI Desktop Duplication
           |                     |
           +----------+----------+
                      |
                      v
              D3D11 GPU Textures
                      |
                      v
              SCENE COMPOSITOR
                      |
          +-----------+-----------+
          |           |           |
          v           v           v
       Monitor     Window      Region
        Layers      Layers     Layers
          |           |           |
          +-----------+-----------+
                      |
                      v
             GPU Scene Render Target
                      |
                      v
             Shared GPU Resource
                      |
                      v
                IPC Broker
                      |
                      v
              IddCx Bridge
                      |
                      v
              IddCx Swapchain
                      |
                      v
              Windows Display
                      |
                      v
              Discord Capture
                      |
                      v
               Video Encoder


Audio läuft unabhängig davon:

text
 WINDOWS AUDIO SOURCES
          |
          +-------------------------+
          |                         |
          v                         v
   WASAPI Loopback          Process Loopback
          |                         |
          +------------+------------+
                       |
                       v
                  AUDIO MIXER
                       |
           +-----------+-----------+
           |                       |
           v                       v
       Monitor A                Monitor B
       Audio Bus                Audio Bus
           |                       |
           +-----------+-----------+
                       |
                       v
                Audio Output
                       |
             Optional Virtual
               Audio Endpoint
                       |
                       v
                    Discord


Ein virtueller Monitor erzeugt nicht automatisch einen eigenen Audio-Endpoint. Audio-Routing muss unabhängig von der Display-Pipeline implementiert werden.

2.3 Cargo-Workspace
text
vscene/
|
+-- Cargo.toml
+-- Cargo.lock
+-- rust-toolchain.toml
+-- README.md
|
+-- crates/
|   |
|   +-- core-engine/
|   +-- compositor-d3d/
|   +-- idd-bridge/
|   +-- capture-win/
|   +-- audio-wasapi/
|   +-- ipc-control/
|   +-- ui-tray/
|   +-- cli/
|   +-- shared-protocol/
|   +-- config-store/
|   +-- diagnostics/
|
+-- driver/
|   |
|   +-- idd/
|       +-- src/
|       +-- include/
|       +-- inf/
|       +-- tests/
|       +-- idd.vcxproj
|
+-- tools/
|   +-- install-dev.ps1
|   +-- uninstall-dev.ps1
|   +-- build-driver.ps1
|   +-- build-release.ps1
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
+-- tests/
|   +-- integration/
|   +-- benchmarks/
|
+-- packaging/
    +-- installer/
    +-- assets/

2.4 Crate-Abhängigkeiten
text
                 cli
                  |
               ipc-control
                  |
              shared-protocol
                  |
       +----------+-----------+
       |                      |
  core-engine              ui-tray
       |
       +-------------------------+
       |            |            |
 compositor-d3d  capture-win  audio-wasapi
       |
   idd-bridge
       |
   Native FFI
       |
   C++ IddCx Driver

crate-Verantwortlichkeiten
Crate	Verantwortung
core-engine	Orchestrierung, Scenes, Lifecycle, Scheduling
compositor-d3d	D3D11-Device, Texturen, Shaders, Rendering
idd-bridge	Rust-Seite der Driver-Kommunikation
capture-win	WGC, DXGI, Window-/Monitor-Capture
audio-wasapi	Audio-Capture, Mixer, Routing
ipc-control	Named-Pipe-Server und Client
shared-protocol	Versionierte Nachrichten und Datentypen
config-store	TOML-/JSON-Serialisierung, Migration
ui-tray	Tray, Hotkeys, Status, Scene-Editor
cli	Headless-Steuerung
diagnostics	ETW, Logging, Performance-Counter

Abhängigkeiten müssen möglichst azyklisch bleiben.

core-engine kennt keine konkreten Win32- oder D3D11-Implementierungen. Es arbeitet ausschließlich über Traits.

3. Windows-Treiber- & API-Architektur
3.1 IddCx-Grundarchitektur

Ein virtueller Monitor muss als echter Windows-Display-Pfad registriert werden.

Dafür wird ein Indirect Display Driver auf Basis von UMDF 2 und IddCx verwendet.

Der Treiber übernimmt:

Geräteinitialisierung.
Adapterinitialisierung.
Monitor-Enumeration.
Monitor-Connect/Disconnect.
Mode-Reporting.
Swapchain-Initialisierung.
Swapchain-Frame-Verarbeitung.
Fehler- und Power-State-Behandlung.

Die Treiberimplementierung wird aus dem offiziellen Microsoft Indirect Display Driver Sample abgeleitet.

Referenz:

https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay

Der Sample-Code ist nur ein Ausgangspunkt. Die Produktionsversion benötigt zusätzliche Behandlung von:

Mehreren Monitoren.
Dynamischen Mode-Wechseln.
Geräteverlust.
Thread-Synchronisierung.
Fehlerhaften oder verspäteten Frames.
Prozessneustarts.
Device-Reset.
Display- und Power-Events.
3.2 Treiberarchitektur

Der Treiber bleibt bewusst klein.

Er enthält keine:

Scene-Engine.
TOML-Konfiguration.
UI-Logik.
Audio-Logik.
Benutzerprofile.
Bildbearbeitungslogik.
Netzwerkkommunikation.
Treiber-Komponenten
text
IddDevice
 |
 +-- AdapterContext
 |
 +-- MonitorManager
 |    |
 |    +-- MonitorContext[0]
 |    +-- MonitorContext[1]
 |    +-- MonitorContext[N]
 |
 +-- SwapChainManager
 |
 +-- D3DDeviceManager
 |
 +-- SharedTextureBridge
 |
 +-- Diagnostics

Monitor-Lifecycle
text
Device Started
     |
     v
Adapter Initialized
     |
     v
Monitor Enumerated
     |
     v
Monitor Connected
     |
     v
Windows Configures Display Mode
     |
     v
Swapchain Arrives
     |
     v
Frame Processing
     |
     v
Swapchain Departure
     |
     v
Monitor Disconnect / Reconfigure


Die konkrete Callback-Reihenfolge wird an die verwendete IddCx-Version und die offiziellen WDK-Samples gebunden.

3.3 Treiber-IPC

Die Rust-Engine und der UMDF-Treiber sind getrennte Prozesse.

Empfohlener Ansatz:

Named Pipe für Steuerbefehle und Metadaten.
Shared NT Handles für GPU-Ressourcen.
Shared GPU Fence, sofern auf der Zielplattform unterstützt.
Keyed Mutex als Kompatibilitätsalternative.
Ereignisbasierte Benachrichtigung.
Keine Pixelübertragung über Named Pipes.
Ressourcenübergabe

Die Engine erzeugt einen D3D11-Shared-Resource-Render-Target.

Eigenschaften:

D3D11_RESOURCE_MISC_SHARED_NTHANDLE
D3D11_RESOURCE_MISC_SHARED
Geeignetes Format und Bind-Flags.
Definierte Texturgröße.
Definierte Adapter-/Device-Kompatibilität.

Der Handle wird kontrolliert über den IPC-Broker an den Treiberprozess übergeben.

Wichtig:

Ein Handle ist nicht automatisch in einem anderen Prozess gültig. Es muss korrekt dupliziert oder über einen unterstützten Handle-Transfer-Mechanismus geöffnet werden.

Der Empfänger öffnet die Ressource über ID3D11Device1::OpenSharedResource1.

Der Treiber darf niemals voraussetzen, dass ein übergebener Handle unbegrenzt gültig bleibt.

Synchronisierung

Primär:

D3D11-Fences über ID3D11Device5 / ID3D11DeviceContext4, soweit unterstützt.
Gemeinsame Fence-Handles.
Monotone Frame-Sequenznummern.

Fallback:

IDXGIKeyedMutex.

Nicht empfohlen:

Unkontrolliertes Polling.
CPU-Busy-Waiting.
Globale Locks über den gesamten Frame-Pfad.
Synchronisierung allein über IPC-Nachrichten.

Ein Frame gilt erst dann als konsumierbar, wenn die GPU-Synchronisierung erfolgreich abgeschlossen ist.

3.4 Mehrere virtuelle Displays

Jeder virtuelle Monitor erhält eine stabile UUID.

Beispiel:

text
Monitor UUID: 4f5c...
Name: VScene Display 1
Resolution: 1920x1080
Refresh: 60 Hz
Rotation: 0
DPI: 100 %
Color: SDR / sRGB


Der MonitorManager verwaltet:

Erstellen.
Entfernen.
Konfigurieren.
Verbinden.
Trennen.
Wiederherstellen.
Mode-Enumeration.

Die Anzahl der Displays wird nicht fest in den Treiber einprogrammiert.

Empfehlung für die erste Version:

Ein bis zwei Displays produktiv unterstützen.
Interne Datenstrukturen für acht Displays auslegen.
Obergrenzen anhand von GPU-Speicher und Windows-Display-Konfiguration validieren.
3.5 Auflösung und Refresh-Rate

Unterstützte Presets:

1280 × 720.
1600 × 900.
1920 × 1080.
2560 × 1440.
3840 × 2160.

Refresh-Rates:

30 Hz.
50 Hz.
60 Hz.
75 Hz.
120 Hz.
144 Hz.

Die tatsächliche Mode-Liste wird dynamisch gemeldet und auf GPU-Leistung sowie Windows-Kompatibilität begrenzt.

Die Mode-Konfiguration darf nicht ausschließlich aus der Engine übernommen werden. Windows muss die tatsächliche aktive Display-Konfiguration bestätigen.

3.6 DPI und Rotation

DPI/Scaling wird als Windows-Display-Konfiguration behandelt.

Die Engine speichert:

Physische Pixelauflösung.
Logische Layoutgröße.
DPI-Skalierung.
Transformationsmatrix.
Rotation.

Rotationen:

0°.
90°.
180°.
270°.

Das Scene-Layout arbeitet mit logischen Koordinaten. Das abschließende Rendering erfolgt in der tatsächlichen Pixelauflösung des virtuellen Displays.

3.7 HDR und Farbräume

Die Architektur unterstützt folgende interne Formate:

Format	Verwendung
B8G8R8A8_UNORM	SDR / Standard
R8G8B8A8_UNORM	Alternative SDR-Textur
R10G10B10A2_UNORM	10-bit-Ausgabe
R16G16B16A16_FLOAT	HDR-/Linear-Light-Processing

Wichtige Unterscheidung:

Ein 10-bit-Render-Target allein bedeutet nicht, dass Windows den virtuellen Monitor als HDR-Display behandelt.

HDR benötigt korrekte Display-Capabilities, Color-Space-Unterstützung, Metadaten und eine abgestimmte Windows-Display-Konfiguration.

Die Implementierung beginnt deshalb mit SDR/sRGB.

HDR wird erst nach einem erfolgreichen SDR-MVP integriert.

3.8 WGC vs. DXGI Desktop Duplication
Windows Graphics Capture

WGC ist der Standard für:

Fenster-Capture.
Monitor-Capture.
Benutzerselektierte Capture-Sources.
Capture mit Windows-Integration.

Vorteile:

Direkte Integration mit D3D11.
Capture von einzelnen Fenstern.
Frame-Pool-Modell.
Keine regelmäßigen CPU-Readbacks erforderlich.
Free-threaded Frame-Pool möglich.

Die Implementierung nutzt bevorzugt:

Direct3D11CaptureFramePool::CreateFreeThreaded

Damit wird die Abhängigkeit von einer DispatcherQueue entfernt und das Frame-Event auf einem internen Worker-Thread ausgelöst.

Microsoft-Referenz:

https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframepool.createfreethreaded

WGC wird für die normale Fenster- und Monitor-Capture-Pipeline priorisiert.

DXGI Desktop Duplication

DXGI Desktop Duplication wird als alternatives Backend verwendet.

Vorteile:

Direkter Zugriff auf Desktop-Frames.
Dirty- und Move-Rectangles.
Geeignet für monitororientiertes Capture.
Alternative bei WGC-Problemen.

Einschränkungen:

Kein gleichwertiger Ersatz für beliebiges Window-Capture.
Desktop-/Adapter-Abhängigkeiten.
Besonderheiten bei Remote Sessions.
Desktopwechsel und Display-Reset müssen behandelt werden.
Entscheidung
Capture-Aufgabe	Backend
Einzelnes Fenster	WGC
Benutzerselektiertes Fenster	WGC
Monitor	WGC
Monitor-Fallback	DXGI Duplication
Dirty-Region-Optimierung	DXGI Duplication
Nicht verfügbare Capture-Quelle	Diagnose + kontrollierter Fallback

Beide Backends liefern GPU-Texturen an denselben Compositor.

3.9 D3D11 vs. D3D12 vs. wgpu
Entscheidung: D3D11 als primärer Backend

Begründung:

WGC unterstützt native D3D11-Devices und Texturen.
DXGI Desktop Duplication ist D3D11-freundlich.
IddCx-Swapchain-Verarbeitung lässt sich direkt mit D3D11 umsetzen.
Shared Resources und NT Handles sind verfügbar.
Die Interoperabilität mit bestehenden Windows-Capture-APIs ist einfacher.
Weniger Synchronisierungs- und Interop-Komplexität als eine gemischte D3D12-Architektur.
Warum nicht D3D12 zuerst?

D3D12 bringt Vorteile bei expliziter Ressourcenverwaltung und komplexen Render-Pipelines.

Für das MVP verursacht es jedoch zusätzlichen Aufwand bei:

Command Queues.
Fence-Synchronisierung.
Ressourcenübergängen.
WGC-Interop.
D3D11On12.
IddCx-Integration.

D3D12 wird als optionales späteres Backend vorgesehen.

Warum nicht wgpu als primäre Rendering-Schicht?

wgpu ist für portable GPU-Programmierung attraktiv.

Die kritische Anforderung ist hier aber die direkte Zusammenarbeit mit nativen Windows-Texturen, Shared Handles und IddCx.

Native D3D11-Ressourcen und deren Synchronisierung sind in dieser Architektur direkter kontrollierbar.

Ein späteres wgpu-Backend kann über einen Adapter ergänzt werden. Es darf jedoch nicht zur Pflichtkomponente der ersten Version werden.

3.10 Realistische Lossless-Analyse
Was intern lossless möglich ist
Unkomprimierte BGRA8-Texturen.
Unkomprimierte RGBA8-Texturen.
Unkomprimierte 10-bit-Texturen.
GPU-seitige Kopien innerhalb kompatibler Formate.
GPU-seitige Shader-Komposition ohne verlustbehaftete Video-Kompression.
Shared Resource Transfer ohne CPU-Readback.
Was nicht automatisch bit-exakt bleibt
Scaling.
Rotation mit Resampling.
Alpha-Blending.
Farbraumkonvertierung.
HDR-Tonemapping.
Chroma-Subsampling.
Discord-Encoding.

Der Compositor soll deshalb einen nativen Pass-through-Pfad anbieten:

Wenn Layer und Ziel denselben Format-/Farbraum besitzen und keine Transformation erforderlich ist, wird ein möglichst direkter GPU-Kopierpfad genutzt.

Discord-Grenze

Discord ist ein externes Video-Streaming-System.

Die Anwendung kann das bereitgestellte Display-Format beeinflussen, aber nicht garantieren:

H.264-/AV1-Encoding-Einstellungen.
Chroma 4:4:4.
10-bit-End-to-End.
Verlustfreie Übertragung.
Exakte Empfängerpixel.

Das Produktversprechen lautet deshalb:

Lossless GPU Compositing innerhalb der eigenen Pipeline, soweit Format und Operationen dies erlauben. Keine verlustfreie Discord-End-to-End-Garantie.

3.11 Audio-Architektur

Audio ist eine separate Subsystem-Pipeline.

WASAPI Loopback

Erfasst Audio, das über ein bestimmtes Windows-Render-Endpoint ausgegeben wird.

Verwendung:

Gesamtsystem-Audio.
Audio eines ausgewählten Ausgabegeräts.
Application Loopback

Erfasst Audio eines bestimmten Prozesses und optional seiner Child-Prozesse.

Implementierung über:

ActivateAudioInterfaceAsync

Mit der Application-Loopback-Aktivierung und den zugehörigen Aktivierungsparametern.

Microsoft-Referenz:

https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-activateaudiointerfaceasync

Application Loopback ist für Windows 10 Version 2004 und neuer vorgesehen.

Microsoft-Beispiel:

https://github.com/microsoft/Windows-classic-samples/tree/main/Samples/ApplicationLoopback

Audio-Bus-Modell

Jeder virtuelle Monitor kann einen eigenen Audio-Bus besitzen.

Beispiel:

text
Virtual Display A
 |
 +-- Discord Audio
 +-- Game Audio
 +-- Microphone
 |
 +-- Audio Bus A

text
Virtual Display B
 |
 +-- Browser Audio
 +-- Music Player
 |
 +-- Audio Bus B

Audio-Mixer

Verantwortlich für:

Float32-interne Verarbeitung.
Sample-Rate-Konvertierung.
Channel-Mapping.
Gain.
Mute.
Limiter.
Audio-Monitoring.
Synchronisierung der Busse.

Interne Audioverarbeitung erfolgt vorzugsweise mit 48 kHz und Float32.

Discord-Audio

Discord greift nicht automatisch auf den Audio-Bus eines virtuellen Monitors zu.

Deshalb gibt es zwei Möglichkeiten:

Audio-Monitoring auf ein vorhandenes Windows-Ausgabegerät.
Optionales virtuelles Audio-Endpoint beziehungsweise eine Virtual-Cable-Lösung.

Ein eigener virtueller Audio-Treiber ist nicht Bestandteil des ersten MVP.

Audio und Video erhalten getrennte Zeitstempel. Ein späterer gemeinsamer Synchronisationsdienst kann beide Zeitbasen koordinieren.

4. Datenmodelle & Config-Schema
4.1 Kernmodelle
VirtualDisplay
rust
pub struct VirtualDisplay {
    pub id: DisplayId,
    pub name: String,
    pub mode: DisplayMode,
    pub dpi: DpiConfig,
    pub rotation: Rotation,
    pub color: ColorConfig,
    pub enabled: bool,
}

DisplayMode
rust
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub refresh_den: u32,
}


Refresh-Rates werden rational gespeichert, damit beispielsweise 60000/1001 korrekt dargestellt werden kann.

Scene
rust
pub struct Scene {
    pub id: SceneId,
    pub name: String,
    pub target_display: DisplayId,
    pub layers: Vec<Layer>,
    pub audio_bus: Option<AudioBusId>,
    pub background: Background,
}

Layer
rust
pub struct Layer {
    pub id: LayerId,
    pub source: LayerSource,
    pub transform: Transform,
    pub opacity: f32,
    pub visible: bool,
    pub z_index: i32,
    pub effects: Vec<LayerEffect>,
}

LayerSource
rust
pub enum LayerSource {
    Monitor(MonitorSource),
    Window(WindowSource),
    Region(RegionSource),
    Image(ImageSource),
    Text(TextSource),
    Overlay(OverlaySource),
    Stats(StatsSource),
}

Transform
rust
pub struct Transform {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation_deg: f32,
    pub aspect_lock: Option<f32>,
}

4.2 Konfigurationsdatei

Dateiformate:

TOML als primäres benutzereditierbares Format.
JSON für IPC und Automatisierung.

Beispiel configs/discord-coop.toml:

toml
version = 1

[application]
start_minimized = true
restore_after_boot = true
performance_guard = true

[displays.coop]
name = "Discord Co-Op"
width = 1920
height = 1080
refresh_num = 60
refresh_den = 1
dpi = 100
rotation = 0
color_space = "srgb"
enabled = true

[scenes.coop]
name = "Discord Co-Op"
target_display = "coop"
background = "#101010"

[[scenes.coop.layers]]
id = "game"
source = "window"
window_selector = "GameWindow"
x = 0
y = 0
width = 1280
height = 1080
z_index = 0

[[scenes.coop.layers]]
id = "chat"
source = "window"
window_selector = "ChatWindow"
x = 1280
y = 0
width = 640
height = 900
z_index = 1

[[scenes.coop.layers]]
id = "status"
source = "text"
text = "CO-OP SESSION"
x = 1280
y = 920
width = 640
height = 80
z_index = 2

[audio.buses.coop]
sample_rate = 48000
channels = 2
format = "float32"
enabled = true

[[audio.buses.coop.sources]]
type = "process"
process_name = "game.exe"
gain = 1.0

[[audio.buses.coop.sources]]
type = "process"
process_name = "discord.exe"
gain = 0.7


Fensterselektoren müssen in der realen Implementierung über PID, Prozessidentität und Fenster-Metadaten aufgelöst werden. Ein Fenstername allein ist keine stabile Identität.

4.3 Config-Migration

Jede Konfiguration erhält eine Versionsnummer.

Beim Laden:

Datei einlesen.
Syntax validieren.
Schema-Version prüfen.
Gegebenenfalls migrieren.
Semantische Validierung.
Ressourcen validieren.
Erst danach auf die aktive Engine anwenden.

Fehlerhafte Konfigurationen dürfen nicht zu einer teilweise zerstörten aktiven Scene führen.

Die neue Konfiguration wird zunächst als temporärer Zustand aufgebaut und anschließend atomar übernommen.

5. Rendering-, Sync- & IPC-Pipeline
5.1 Frame-Pipeline

Der normale Frame-Pfad:

text
Capture Frame
     |
     v
GPU Texture
     |
     v
Resource Validation
     |
     v
Layer Transform
     |
     v
GPU Composition
     |
     v
Output Texture
     |
     v
Shared Resource
     |
     v
Fence Signal
     |
     v
IddCx Consumer
     |
     v
Frame Complete


Es gibt keinen notwendigen CPU-Pixel-Readback.

5.2 D3D11 Device Management

Empfohlen wird ein zentraler D3D11-Device-Manager.

Verantwortung:

Adapter-Auswahl.
Device-Erstellung.
Feature-Level-Prüfung.
Device-Loss-Erkennung.
Shared-Resource-Erstellung.
Fence-Verwaltung.
Debug-Layer in Development-Builds.

Standardmäßig:

Hardware-Adapter bevorzugen.
WARP nur als Diagnose-/Fallback-Modus.
BGRA-Unterstützung aktivieren.
Multithreaded-Probleme durch klare Context-Ownership vermeiden.

Immediate Contexts sollen möglichst einem dedizierten Render-Thread gehören.

5.3 Shared-Texture-Pipeline

Jeder Display-Output besitzt einen eigenen Ringbuffer.

Empfehlung:

Drei GPU-Texturen pro Display.
Eine Produzenten- und eine Konsumentenrolle.
Explizite Frame-Sequenznummer.
Fence-Wert pro Übergabe.
Kontrollierte Freigabe alter Ressourcen.

Drei Buffer sind der Startwert. Die tatsächliche Größe wird durch Latenztests bestimmt.

Der Ringbuffer darf nicht unkontrolliert wachsen.

5.4 Backpressure

Wenn der Treiber oder die GPU langsamer ist als die Engine:

Keine unendliche Frame-Queue.
Älteste noch nicht konsumierte Frames verwerfen, wenn sie durch neuere ersetzt werden können.
Frame-Pacing auf den Display-Refresh abstimmen.
Audio nicht an Video-Drops koppeln.
Queue-Tiefe überwachen.

Für Echtzeit-Compositing ist ein aktueller Frame meist wertvoller als eine vollständige Wiedergabe alter Frames.

5.5 Frame-Pacing

Zielwerte bei 60 Hz:

Metrik	Ziel
Frame-Budget	16,67 ms
Compositor p50	Unter 2 ms
Compositor p99	Unter 4 ms
Queue-Tiefe	0–1 wartende Frames
Dropped Frames	Unter 0,1 % in Referenztests
Pacing-Jitter	Unter 1 ms p95

Diese Werte gelten für die definierte Referenzszene und geeignete Referenzhardware.

5.6 DPI-Scaling

Die Engine unterscheidet:

Pixelkoordinaten.
Logische Layoutkoordinaten.
Source-Koordinaten.
Output-Koordinaten.

Alle Layer werden über Transformationsmatrizen in den Output-Raum überführt.

Die Skalierung soll möglichst erst im finalen Render-Pass erfolgen.

5.7 Smart Snapping

Der Scene-Editor unterstützt:

Kanten-Snapping.
Mittelpunkt-Snapping.
Grid-Snapping.
Aspect-Ratio-Lock.
Safe-Zones.
Gleichmäßige Abstände.
Alignment-Guides.

Die Snapping-Logik ist vollständig unabhängig vom Rendering-Backend.

5.8 Privacy und Redaction

Jeder Layer kann folgende Effekte erhalten:

rust
pub enum LayerEffect {
    Blur { radius: f32 },
    Blackout,
    Pixelate { block_size: u32 },
    Crop { x: u32, y: u32, width: u32, height: u32 },
    ColorMatrix { values: [f32; 20] },
}


Zusätzlich:

Manuelle Redaction-Zonen.
Vordefinierte Safe-Zones.
Notification-Blackout.
Temporäre Privacy-Hotkeys.

Wichtig: Ein nachgelagerter Blur ist kein Ersatz für zuverlässige Quellenausschlüsse. Sensible Bereiche sollen vor dem finalen Compositing explizit maskiert werden.

5.9 IPC-Protokoll

Transport:

Windows Named Pipes.
Versioniertes JSON-Protokoll.
Optional MessagePack für interne Performance-Optimierungen.
Separate GPU-Handle-Übergabe.

Beispiel:

json
{
  "version": 1,
  "request_id": "uuid",
  "command": "display.create",
  "payload": {
    "name": "Discord Output",
    "width": 1920,
    "height": 1080,
    "refresh": 60
  }
}


Antwort:

json
{
  "version": 1,
  "request_id": "uuid",
  "status": "ok",
  "result": {
    "display_id": "uuid"
  }
}

IPC-Kommandos
display.create
display.remove
display.configure
display.list
scene.create
scene.update
scene.activate
scene.delete
capture.start
capture.stop
audio.bus.create
audio.bus.configure
profile.save
profile.load
engine.status
engine.restart

Alle Kommandos müssen idempotent sein, soweit fachlich möglich.

5.10 Audio-/Video-Synchronisierung

Video verwendet GPU-/QPC-basierte Zeitstempel.

Audio verwendet WASAPI-Device-Timing und Sample-Positionen.

Die Engine führt einen gemeinsamen monotonicen Zeitbezug ein.

Es wird nicht vorausgesetzt, dass beide Subsysteme dieselbe Hardware-Uhr besitzen.

Bei Abweichungen:

Audio-Resampling.
Video-Frame-Drops.
Begrenzte Synchronisierungskorrekturen.

Keine abrupten Zeitstempel-Sprünge.

6. Sicherheit, Code-Signing & Windows-Permissions
6.1 Prozessisolation

Empfohlene Prozessstruktur:

text
VScene.UI.exe
       |
       v
VScene.Engine.exe
       |
       v
VScene.DriverBridge.exe
       |
       v
UMDF IddCx Driver Host


Audio und Capture können als Engine-Subsysteme oder später als getrennte Worker laufen.

Der Treiber darf nicht vom Zustand der Tray-App abhängen.

Wenn die UI abstürzt, muss das Display stabil bleiben oder kontrolliert entfernt werden.

6.2 Rechte

Unterscheidung:

Normaler Benutzer
Scenes verwalten.
Capture konfigurieren.
Audio-Busse verwalten.
Layout ändern.
Status anzeigen.
Administrator / Installer
Treiber installieren.
Treiber aktualisieren.
Treiber entfernen.
Systemweite Konfiguration ändern.

Die Engine soll möglichst ohne Administratorrechte laufen.

Keine unnötige dauerhafte Elevation.

6.3 Named-Pipe-Sicherheit

Named Pipes erhalten explizite ACLs.

Regeln:

Nur lokale Clients.
Zugriff auf den vorgesehenen Benutzer oder definierte Administrationsgruppe beschränken.
Keine anonymen Steuerbefehle.
Eingaben validieren.
Nachrichtengrößen begrenzen.
Protokollversion prüfen.
Fehlerhafte Nachrichten ohne Prozessabsturz ablehnen.
6.4 Shared-Handle-Sicherheit

GPU-Handles sind Ressourcenrechte.

Daher:

Keine globalen, unkontrollierten Handles.
Handle-Ownership dokumentieren.
Handles nach Consumer-Ende schließen.
Resource-IDs zusätzlich zu Handles verwalten.
Zugriff über den IPC-Broker autorisieren.
Keine Handles aus untrusted IPC-Payloads direkt verwenden.
6.5 Treiber-Signierung

Für die Entwicklung:

Test-Signing auf isolierten Testsystemen.
Entwicklungszertifikat.
Dokumentierte Test-Signing-Aktivierung.
Keine Empfehlung, Secure Boot auf produktiven Systemen zu deaktivieren.

Für die Distribution:

Microsoft-konformer Treibersignierungsprozess.
Geeigneter Hardware-Dev-Center-Account.
EV-Zertifikat entsprechend den jeweils geltenden Partneranforderungen.
HLK-/WHCP-Prozess, soweit für die Distribution erforderlich.

Die Signierungsregeln ändern sich. Vor jeder Release-Freigabe müssen die aktuellen Microsoft-Vorgaben geprüft werden.

Referenz:

https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-reqs

6.6 Fail-Safe beim Beenden

Beim normalen Beenden:

Neue Capture-Anforderungen stoppen.
Scene-Änderungen sperren.
Letzte gültige Frames kontrolliert abschließen.
Shared Resources freigeben.
Audio-Streams stoppen.
Virtuelle Monitore nach definierter Policy entfernen oder persistent registriert lassen.
IPC schließen.

Bei Engine-Crash:

Treiber darf nicht auf unendliche Frame-Wartezeiten geraten.
Watchdog erkennt fehlende Heartbeats.
Letzter gültiger Frame darf für einen begrenzten Zeitraum gehalten werden.
Anschließend definiertes Fallback-Bild oder kontrollierte Monitorentfernung.
Neustart der Engine darf die Display-Enumeration wiederherstellen.
7. Phasenplan / Milestones M0–M5

Die Priorität lautet: Eine echte virtuelle Anzeige so früh wie möglich zum Laufen bringen.

Nicht zuerst den vollständigen Scene-Editor oder eine komplexe Audio-Engine entwickeln.

M0 – Treiber-Bootstrap und erste virtuelle Anzeige

Ziel:

Ein minimaler IddCx-Treiber meldet einen virtuellen Monitor bei Windows an.

Implementierung:

WDK-Projekt aufsetzen.
Offiziellen Microsoft-Sample-Treiber kompilieren.
INF konfigurieren.
Test-Signing einrichten.
Einen Monitor enumerieren.
Mindestens 1920 × 1080 bei 60 Hz melden.
Swapchain-Lifecycle implementieren.
Statisches Testbild ausgeben.
Monitor über Windows Display Settings sichtbar machen.

Akzeptanzkriterien:

Treiber installiert sich auf einem isolierten Testsystem.
Virtueller Monitor erscheint in Windows.
Auflösung und Refresh-Rate werden korrekt gemeldet.
Display kann aktiviert und deaktiviert werden.
Keine dauerhaften Treiberfehler.
Kein Ressourcenleck bei mindestens 100 Connect-/Disconnect-Zyklen.

Ergebnis: Erste lauffähige virtuelle Anzeige.

M1 – Rust-Engine und GPU-Frame-Pipeline

Ziel:

Rust liefert dynamische Frames an den virtuellen Monitor.

Implementierung:

Cargo-Workspace.
shared-protocol.
idd-bridge.
compositor-d3d.
D3D11-Device.
Shared Textures.
NT Handle Transfer.
Fence-Synchronisierung.
IPC-Control.
Minimaler Testgenerator.

Akzeptanzkriterien:

Rust-Engine kann Treiber erkennen.
Engine kann eine Textur erzeugen.
Textur wird ohne CPU-Readback an den Treiber übergeben.
Virtueller Monitor zeigt den dynamischen Frame.
1080p60 über mindestens 30 Minuten stabil.
Keine unbegrenzte Queue.
Keine steigenden Handle-/VRAM-Zahlen.

Ergebnis: Erste echte GPU-basierte virtuelle Anzeige mit Rust als Frame-Produzent.

M2 – Capture und Scene-Compositing

Ziel:

Bestehende Monitore und Fenster kombinieren.

Implementierung:

WGC.
DXGI-Fallback.
Layer-System.
Window-Selector.
Region-Capture.
Text-/Bild-Overlays.
Basic Transform.
Opacity und Z-Order.
Scene-Konfiguration in TOML.

Akzeptanzkriterien:

Ein Fenster wird als Layer dargestellt.
Zwei unabhängige Quellen werden kombiniert.
Capture und Rendering erfolgen ohne regulären CPU-Readback.
Fenster schließen und erneut öffnen wird behandelt.
Display-Auflösungswechsel wird behandelt.
Discord kann den virtuellen Monitor über seine normale Bildschirmfreigabe auswählen und das Bild anzeigen.
M3 – Produktreife Compositing-Funktionen

Ziel:

Benutzbare Szenenverwaltung.

Implementierung:

Mehrere virtuelle Monitore.
Mehrere Scenes.
Profile und Presets.
Smart Snapping.
Guides.
Safe-Zones.
Rotation.
DPI-Handling.
Privacy-/Redaction-Layer.
Tray-App.
Globale Hotkeys.

Akzeptanzkriterien:

Szenenwechsel ohne Engine-Neustart.
Profilwechsel ohne Treiber-Neuinstallation.
Mehrere Displays gleichzeitig.
Redaction-Zonen werden korrekt gerendert.
UI-Absturz beeinflusst den Compositor nicht dauerhaft.
M4 – Audio und Resilienz

Ziel:

Audio-Routing und automatisierte Wiederherstellung.

Implementierung:

WASAPI Loopback.
Application Loopback.
Audio-Busse.
Prozessselektion.
Gain und Mute.
Optionales Virtual Audio Endpoint.
Sleep-/Resume-Recovery.
TDR-Recovery.
Device-Loss-Recovery.
Watchdog.

Akzeptanzkriterien:

Prozess-Audio kann separat erfasst werden.
Mehrere Quellen können gemischt werden.
Audio-Ausgabe kann unabhängig vom Display konfiguriert werden.
Engine-Neustart stellt das Profil wieder her.
TDR führt nicht zu einem permanent blockierten Frame-Pfad.
M5 – Release und Optimierung

Ziel:

Produktionsreife Version.

Implementierung:

Signierter Treiber.
Installer und Uninstaller.
Update-Mechanismus.
Performance-Guard.
Crash-Dumps.
Diagnostik.
Profilimport/-export.
Dokumentation.
Langzeittests.
Kompatibilitätsmatrix.

Akzeptanzkriterien:

Release-Treiber nach aktuellem Microsoft-Prozess signiert.
Saubere Installation und Deinstallation.
24-Stunden-Stabilitätstest.
Sleep-/Resume-Test.
Mehrfacher Monitor-Hotplug-Test.
Keine systematischen Handle-Leaks.
Keine dauerhaften GPU-Auslastungsspitzen im Idle.
Dokumentierte bekannte Einschränkungen.
8. Test-, Benchmark- & Profiling-Strategie
8.1 Testhardware

Mindestens:

Intel iGPU.
NVIDIA dGPU.
AMD dGPU.
Ein System mit mehreren physischen Monitoren.
Ein System mit nur einem physischen Monitor.
Windows 10 22H2.
Aktuelle unterstützte Windows-11-Version.
8.2 GPU-Profiling

Werkzeuge:

PIX for Windows.
RenderDoc.
GPUView.
Windows Performance Analyzer.
ETW.
DXGI Debug Layer.
D3D11 Debug Layer.

Messungen:

GPU Frame Duration.
Copy Duration.
Shader Duration.
Fence Wait Time.
Queue Depth.
VRAM Usage.
Device-Loss-Ereignisse.
8.3 CPU-Profiling

Messungen:

CPU-Zeit pro Frame.
Scheduling-Jitter.
IPC-Latenz.
Anzahl der Context Switches.
Thread-Wartezeiten.
Audio-Mixer-Auslastung.

Idle und Active werden getrennt gemessen.

8.4 Memory-Budgets

Referenzbudget für einen aktiven 1080p60-Display-Output:

Ressource	Zielbudget
Engine-RAM	60–120 MB
UI-RAM	20–40 MB
Treiber-/Bridge-RAM	20–50 MB
Zusätzlicher VRAM	40–120 MB
Capture-Ringbuffer	3 Frames pro Quelle
Output-Ringbuffer	3 Frames
CPU Idle	Unter 1 %
GPU Idle	Nahe 0 %

Die Budgets sind Zielgrößen und werden pro zusätzlicher Quelle beziehungsweise pro Display separat vermessen.

Speicherberechnung

Ein 1920 × 1080 BGRA8-Frame benötigt:

text
1920 * 1080 * 4
= 8,294,400 Bytes
≈ 7.91 MiB


Drei Output-Buffer benötigen damit ungefähr:

text
3 * 7.91 MiB
≈ 23.73 MiB


Ein 3840 × 2160 BGRA8-Frame benötigt ungefähr 31.64 MiB.

Drei 4K-Output-Buffer benötigen ungefähr 94.92 MiB.

Zusätzliche Capture-Quellen, Zwischenziele und HDR-Texturen müssen im Budget berücksichtigt werden.

8.5 Frametimes

Pro Test werden aufgezeichnet:

p50.
p90.
p95.
p99.
Maximum.
Dropped Frames.
Missed VSync.
Queue Depth.

Durchschnittswerte allein sind nicht ausreichend.

8.6 Motion-to-Photon

Für End-to-End-Latenztests:

Definierter visueller Testimpuls auf einer physischen Quelle.
Capture-Zeitstempel erfassen.
Compositor-Zeitstempel erfassen.
Swapchain-Übergabe erfassen.
Virtuelle Anzeige beziehungsweise Discord-Empfänger messen.

Wenn der Empfänger nicht instrumentiert werden kann, wird die letzte Stufe als externe Messung gekennzeichnet.

Eine interne GPU-Frametime darf nicht als vollständige Motion-to-Photon-Latenz ausgegeben werden.

8.7 Langzeittests
24-Stunden-1080p60-Test.
4K-Test.
1–8 Display-Lasttests.
Fenster-Neustart.
Display-Disconnect.
Sleep/Resume.
GPU-Treiber-Reset.
Engine-Crash.
UI-Crash.
Audio-Endpoint-Wechsel.
Discord-Start und -Stop.
8.8 Leak-Tests

Überwachen:

Process Handles.
Kernel Handles.
D3D11 Resources.
Shared Handles.
Fence Objects.
COM References.
Audio Clients.
WGC Frame Pools.

Nach jedem Lifecycle-Test muss der Ressourcenbestand wieder auf den definierten Grundzustand zurückkehren.

9. Offene Risiken & Mitigations
Risiko	Auswirkung	Mitigation
IddCx-Treiber-Signierung	Release blockiert	Signierungsprozess früh starten
WDK-Inkompatibilität	Treiber lässt sich nicht laden	SDK-/WDK-Matrix festschreiben
Windows-Updates	API-Verhalten verändert sich	Regressionstests
TDR	GPU-Device ungültig	Device-Recreation und Watchdog
HDR	Farbfehler	HDR separat von SDR entwickeln
Discord-Capture	Anzeige nicht auswählbar	IddCx-Display-Enumeration früh testen
Discord-Encoding	Qualitätsverlust	Keine End-to-End-Lossless-Garantie
HDCP/Protected Content	Schwarze Capture-Bereiche	Betriebssystem-/Anwendungsschutz respektieren
WGC-Einschränkungen	Capture-Ausfälle	DXGI-Fallback, soweit möglich
Shared-Handle-Lifetime	Deadlocks oder Ressourcenlecks	Explizite Ownership
Multi-GPU	Inkompatible Shared Resources	Adapter-Matching und GPU-Copy-Fallback
DPI-Mismatch	Versetzte Layer	Einheitlicher Koordinatenraum
Audio-Clock-Drift	A/V-Synchronisationsfehler	Zeitstempel und Resampling
UMDF-Prozessabsturz	Display-Ausfall	Dedizierte Driver-Host-Isolation
Speicherwachstum	Systembelastung	Feste Ringbuffer und Budgets
9.1 Treiber-Signierung als kritischer Pfad

Treiber-Signierung ist ein erhebliches Produkt- und Release-Risiko.

Deshalb:

M0 beginnt mit isolierter Test-Signierung.
M1 validiert den vollständigen Treiber-Lifecycle.
M2 darf keine neuen grundlegenden Treiberarchitekturänderungen mehr erfordern.
Vor M5 wird die Distribution gegen die aktuellen Microsoft-Vorgaben geprüft.
9.2 HDR-Risiko

HDR wird nicht gleichzeitig mit dem ersten Display-Prototyp entwickelt.

Vorgehen:

SDR stabilisieren.
10-bit-Render-Targets ergänzen.
Color-Space-Verarbeitung validieren.
HDR-Metadaten und Windows-Display-Capabilities testen.
Discord-Kompatibilität separat dokumentieren.
9.3 TDR und GPU-Reset

Nach einem GPU-Reset dürfen keine alten D3D11-Ressourcen weiterverwendet werden.

Recovery:

Device-Loss feststellen.
Neue Frame-Produktion stoppen.
Alte Ressourcen freigeben.
D3D11-Device neu erstellen.
Shared Resources neu erstellen.
Capture-Backends neu initialisieren.
Treiber-Bridge neu verbinden.
Letzte gültige Scene erneut rendern.

Jeder Schritt muss abbrechbar und wiederholbar sein.

10. Handoff-Sektion für den Implementierungs-Prompt
10.1 Verbindliche Architekturregeln

Der Implementierungsagent muss folgende Regeln einhalten:

Windows-only.
Rust als Hauptimplementierungssprache.
C++ ausschließlich für notwendige IddCx-/UMDF- und Native-Interop-Komponenten.
D3D11 als primäres Rendering-Backend.
Keine CPU-Readbacks im regulären Frame-Pfad.
Kein pixelbasierter IPC-Transport.
NT Shared Handles für GPU-Ressourcen.
Explizite Synchronisierung mit Fence oder kompatiblem Fallback.
UI, Engine und Treiber getrennt.
Treiber möglichst klein halten.
Alle Konfigurationen versionieren.
Keine unbegrenzten Queues.
Keine unkontrollierte GPU-Ressourcenallokation.
Fehlerbehandlung vor Feature-Erweiterung.
M0 und M1 müssen vor umfangreichen UI- oder Audio-Features funktionieren.
10.2 Erste Dateiliste
text
vscene/
|
+-- Cargo.toml
+-- rust-toolchain.toml
+-- .gitignore
|
+-- crates/
|   |
|   +-- shared-protocol/
|   |   +-- Cargo.toml
|   |   +-- src/lib.rs
|   |   +-- src/messages.rs
|   |   +-- src/display.rs
|   |   +-- src/errors.rs
|   |
|   +-- core-engine/
|   |   +-- Cargo.toml
|   |   +-- src/lib.rs
|   |   +-- src/engine.rs
|   |   +-- src/display.rs
|   |   +-- src/scene.rs
|   |   +-- src/lifecycle.rs
|   |
|   +-- compositor-d3d/
|   |   +-- Cargo.toml
|   |   +-- src/lib.rs
|   |   +-- src/device.rs
|   |   +-- src/texture.rs
|   |   +-- src/fence.rs
|   |   +-- src/renderer.rs
|   |
|   +-- idd-bridge/
|   |   +-- Cargo.toml
|   |   +-- src/lib.rs
|   |   +-- src/client.rs
|   |   +-- src/shared_resource.rs
|   |
|   +-- ipc-control/
|   |   +-- Cargo.toml
|   |   +-- src/lib.rs
|   |   +-- src/server.rs
|   |   +-- src/client.rs
|   |
|   +-- cli/
|       +-- Cargo.toml
|       +-- src/main.rs
|
+-- driver/
|   +-- idd/
|       +-- idd.vcxproj
|       +-- src/Device.cpp
|       +-- src/Adapter.cpp
|       +-- src/Monitor.cpp
|       +-- src/SwapChain.cpp
|       +-- src/SharedResource.cpp
|       +-- include/
|       +-- inf/
|
+-- configs/
|   +-- default.toml
|
+-- docs/
    +-- ARCHITECTURE_PLAN.md

10.3 Trait-Definitionen

Die folgenden Interfaces bilden die stabile Rust-Architektur.

DisplayBackend
rust
pub trait DisplayBackend: Send + Sync {
    fn enumerate(&self)
        -> Result<Vec<DisplayInfo>, DisplayError>;

    fn create(
        &self,
        config: DisplayConfig,
    ) -> Result<DisplayId, DisplayError>;

    fn remove(
        &self,
        id: DisplayId,
    ) -> Result<(), DisplayError>;

    fn configure(
        &self,
        id: DisplayId,
        config: DisplayConfig,
    ) -> Result<(), DisplayError>;

    fn status(
        &self,
        id: DisplayId,
    ) -> Result<DisplayStatus, DisplayError>;
}

CaptureBackend
rust
pub trait CaptureBackend: Send + Sync {
    fn start(
        &mut self,
        source: CaptureSource,
    ) -> Result<CaptureSessionId, CaptureError>;

    fn stop(
        &mut self,
        id: CaptureSessionId,
    ) -> Result<(), CaptureError>;

    fn next_frame(
        &mut self,
        id: CaptureSessionId,
    ) -> Result<Option<CapturedFrame>, CaptureError>;
}


Die tatsächliche Implementierung darf next_frame nicht durch blockierendes Polling realisieren. Ein ereignis- oder kanalbasierter Frame-Transport ist vorzuziehen.

CompositorBackend
rust
pub trait CompositorBackend: Send + Sync {
    fn initialize(
        &mut self,
        config: RendererConfig,
    ) -> Result<(), RenderError>;

    fn create_output(
        &mut self,
        config: OutputConfig,
    ) -> Result<OutputId, RenderError>;

    fn render(
        &mut self,
        scene: &Scene,
        output: OutputId,
    ) -> Result<FrameMetadata, RenderError>;

    fn recreate_device(
        &mut self,
    ) -> Result<(), RenderError>;
}

AudioBackend
rust
pub trait AudioBackend: Send + Sync {
    fn enumerate_sources(
        &self,
    ) -> Result<Vec<AudioSourceInfo>, AudioError>;

    fn start_capture(
        &mut self,
        source: AudioSource,
    ) -> Result<AudioSessionId, AudioError>;

    fn stop_capture(
        &mut self,
        id: AudioSessionId,
    ) -> Result<(), AudioError>;

    fn configure_bus(
        &mut self,
        config: AudioBusConfig,
    ) -> Result<(), AudioError>;
}

IpcTransport
rust
pub trait IpcTransport: Send + Sync {
    fn send(
        &self,
        message: ControlMessage,
    ) -> Result<(), IpcError>;

    fn receive(
        &self,
    ) -> Result<ControlMessage, IpcError>;
}

10.4 Native Driver Interface

Die C++-Seite stellt nur eine kleine native Schnittstelle bereit.

Konzeptionelle Funktionen:

cpp
extern "C" {

    int vscene_driver_connect();

    int vscene_driver_disconnect();

    int vscene_create_display(
        const DisplayConfig* config
    );

    int vscene_remove_display(
        const char* display_id
    );

    int vscene_get_status(
        DriverStatus* status
    );

}


Diese Schnittstelle ist ein konzeptioneller ABI-Vertrag, keine direkte Implementierung der IddCx-Callbacks.

Die tatsächliche IddCx-Integration bleibt innerhalb des UMDF-Treibers. Die Rust-Engine kommuniziert über den separaten Bridge-/IPC-Prozess.

Keine Rust-Panics dürfen über eine FFI-Grenze propagieren.

Alle FFI-Funktionen müssen Fehlercodes und klar definierte Ownership-Regeln verwenden.

10.5 M0+M1: Erste vertikale Scheibe
Implementierungsreihenfolge

Schritt 1: Windows Driver Bootstrap

Microsoft Sample auschecken.
WDK-Umgebung aufsetzen.
INF und Geräteidentität konfigurieren.
Test-Signing aktivieren.
Virtuellen Monitor enumerieren.
Statisches Bild ausgeben.

Schritt 2: Rust Workspace

Cargo Workspace einrichten.
shared-protocol implementieren.
core-engine initialisieren.
ipc-control einrichten.
CLI mit status, display list und display create erstellen.

Schritt 3: D3D11

D3D11-Device erzeugen.
Hardware-Adapter auswählen.
Test-Texture erstellen.
Output-Ringbuffer erstellen.
Shared NT Handle erzeugen.

Schritt 4: IPC-Bridge

Named-Pipe-Verbindung aufbauen.
Resource-Metadaten austauschen.
Shared Handle kontrolliert übertragen.
Ressource im Empfängerprozess öffnen.
Synchronisierung implementieren.

Schritt 5: Live-Rendering

Animierten Test-Frame rendern.
Frame-Sequenznummer vergeben.
GPU-Fence signalisieren.
Treiber konsumiert den Frame.
Display zeigt dynamische Inhalte.

Schritt 6: Stabilität

30-Minuten-Test.
100 Lifecycle-Zyklen.
Engine-Absturz simulieren.
Treiber-Neustart testen.
Handle-Leaks überprüfen.
GPU-Reset simulieren.
M0+M1 Definition of Done

Der Meilenstein gilt erst als abgeschlossen, wenn:

Windows einen echten virtuellen Monitor erkennt.
Die Anzeige ohne angeschlossenen physischen Monitor aktiviert werden kann, soweit die jeweilige Windows-Konfiguration dies unterstützt.
Die Rust-Engine dynamische Frames liefert.
Kein regulärer Pixel-Readback erfolgt.
Shared Resources korrekt geöffnet und freigegeben werden.
Die Anwendung mindestens 30 Minuten stabil läuft.
Ein Fehler der UI den Treiber nicht unmittelbar beendet.
Der virtuelle Monitor in Discords regulärer Bildschirm-Auswahl erscheint und dort testweise freigegeben werden kann.
10.6 Empfohlener Implementierungs-Prompt
Implementiere das Projekt VScene anhand dieser Architektur.

Beginne ausschließlich mit M0 und M1.

Verwende einen Cargo-Workspace mit getrennten Crates für core-engine, compositor-d3d, idd-bridge, ipc-control und shared-protocol.

Der Windows-Display-Treiber wird als minimales C++/UMDF2-Projekt auf Basis des offiziellen Microsoft IddCx-Samples umgesetzt.

Ziel ist ein echter virtueller Windows-Monitor, der von einer Rust-Engine über D3D11 Shared Textures und kontrollierte GPU-Synchronisierung dynamisch gerendert wird.

Priorisiere Stabilität, Ressourcenverwaltung, korrekte Windows-API-Nutzung und Fehlerbehandlung gegenüber Funktionsumfang.

Keine CPU-Readbacks im regulären Frame-Pfad.

Keine Pixelübertragung über Named Pipes.

Keine unnötigen Abstraktionsschichten.

Implementiere zuerst einen vollständig funktionierenden vertikalen End-to-End-Pfad.

Liefere für jeden Schritt:

Vollständige Dateistruktur.
Kompilierbaren Code.
Windows-Build-Anweisungen.
Treiber-Installationsanweisungen für isolierte Testsysteme.
Tests.
Fehlerdiagnose.
Performance-Messungen.

Beginne erst mit M2, wenn M0 und M1 nachweislich funktionieren.

Abschluss und Architektur-Leitlinie

VScene soll kein schwergewichtiger Bildschirmrekorder sein, sondern eine spezialisierte GPU-basierte Virtual-Display- und Scene-Compositing-Engine.

Die drei wichtigsten technischen Entscheidungen sind:

IddCx / UMDF2: Ein echter Windows-Display-Treiber ist notwendig, damit der virtuelle Monitor als normaler Bildschirm im Betriebssystem und in Anwendungen wie Discord erscheint.
Native D3D11-Pipeline: WGC, DXGI und IddCx werden über native GPU-Ressourcen integriert. Das vermeidet unnötige Interop-Schichten und ermöglicht eine GPU-residente Verarbeitung.
Strikte Prozess- und Ressourcenisolation: Die Rust-Engine darf weder vom UI-Prozess noch von einem einzelnen Capture-Backend abhängig sein. Der Treiber bleibt klein, Shared Resources haben definierte Ownership-Regeln und die Engine besitzt eine kontrollierte Recovery-Strategie.

Priorität: Erst ein stabiler virtueller Monitor, dann GPU-IPC, anschließend Capture und Compositing, danach Audio und Komfortfunktionen.

Das ist der kürzeste Weg zu einem technisch belastbaren Produkt.
