# Oberfläche des Editors

Status: umgesetzt. Betrifft vor allem `crates/vscene-app`; Konfiguration und Kommandozeile sind
unverändert, die Oberfläche bleibt bei egui.

## Ziele

1. Auf einen Blick sehen, ob und wohin gerade übertragen wird.
2. Szenen schnell wechseln.
3. Wichtige Funktionen sehen, statt sie in Menüs zu suchen.
4. Ein eigener Look statt der egui-Standardoptik.

## Idee

Das Bild ist das Größte im Fenster und beleuchtet alles darum herum. Bedienelemente sind weiß und
grau. Farbe kommt vom Bild oder hat eine Bedeutung: Grün für live, Bernstein für pausiert, Gelb für
Probleme, Rot für Löschen.

```
+--------------------------------------------------------------------+
| Display v     ( [ o Live | Paused ]  Ctrl+Alt+P | Own screen v )  Settings |
+-----------------------------------------------------+--------------+
|                                                     | Ebenen       |
|                                                     |  Hinzufügen  |
|                      Leinwand                       |  Liste       |
|                                                     |  Eigenschaften
|                                                     |  der Auswahl |
+-----------------------------------------------------+--------------+
| [Szene] [Szene] [Szene] [+]                        1920 x 1080  60 fps |
+--------------------------------------------------------------------+
```

## Wo was steht

| Datei | Inhalt |
| --- | --- |
| `theme.rs`, `icons.rs`, `fields.rs` | Farben, Schrift (Geist), Symbole, Eingabefelder |
| `toggle.rs` | Schalter zwischen live und pausiert, bewegt durch eine Feder |
| `menu.rs` | Alle Menüs, per Schaltfläche und per Rechtsklick |
| `editor.rs` | Aufteilung des Fensters, Hintergrundlicht, Kopfleiste, Hinweiszeile |
| `editor/layers.rs` | Box mit den Ebenen, darunter die Box mit den Eigenschaften der ausgewählten Ebene |
| `editor/fullscreen.rs` | Bild der Szene über den ganzen Bildschirm |
| `editor/scenes.rs` | Szenen als Kacheln, Einstellungen der Szene |
| `editor/hotkeys.rs`, `keys.rs` | Liste der Hotkeys, Dialog zum Drücken der Tasten, Tastennamen |
| `editor/settings.rs` | Einstellungen, Profile, Display |
| `canvas.rs` | Leinwand mit Auswahl, Ziehen und Einrasten |
| `painter.rs` | Direct3D: Oberfläche, Hintergrundlicht, kleine Szenenbilder |

## Regeln

- Text mindestens 4,5:1 Kontrast. Alles, was per Ziehen geht, geht auch per Schaltfläche.
- Muss bei der kleinsten Fenstergröße (800 x 500) passen.
- Texte der App bleiben Englisch.
- Pausiert und Problem nie nur über Farbe zeigen, immer auch mit Text.
- Ein Schalter bleibt stehen, nur sein Griff bewegt sich. Nichts daneben verschiebt sich.
- Abstände zwischen den Bereichen kommen aus `theme::Space`, Tooltips aus `theme::Hint`.
- Schaltflächen mit eindeutigem Symbol haben keinen Text, aber einen Tooltip.
- Jedes Element hat ein Rechtsklick-Menü aus `menu.rs`. Freie Flächen haben das Menü ihres Bereichs.
- Bildläufe über `theme::scroll`: Der Griff liegt im Rand neben dem Inhalt.
