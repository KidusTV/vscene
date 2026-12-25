# Plan: Neue Oberfläche für den Editor

Status: geplant, noch nicht begonnen. Betrifft nur `crates/vscene-app`. Engine, Konfiguration und
Kommandozeile bleiben unverändert, die Oberfläche bleibt bei egui.

## Ziele

1. Auf einen Blick sehen, ob und wohin gerade übertragen wird.
2. Szenen schnell wechseln.
3. Wichtige Funktionen sehen, statt sie in Menüs zu suchen.
4. Ein eigener Look statt der egui-Standardoptik.

## Aufbau

```
+--------------------------------------------------------------------+
| Display v   Ausgabe: Own screen, läuft       [Pause  Ctrl+Alt+P]  = |
+-------------+-----------------------------------------+------------+
| Szenen      |                                         | Ebene      |
|  Spiel   ^1 |                                         |  Quelle    |
|  Pause   ^2 |               Leinwand                  |  Lage      |
|  + Szene    |                                         |  Aussehen  |
+-------------+                                         |            |
| Ebenen   +  |                                         |            |
|  ...        |                                         |            |
+-------------+-----------------------------------------+------------+
| Status und Probleme                                                |
+--------------------------------------------------------------------+
```

## Schritte

Jeder Schritt ist für sich nutzbar und kann einzeln gemergt werden.

| Nr. | Schritt | Dateien | Umfang |
| --- | --- | --- | --- |
| 0 | Entwurf als Bild, dann Freigabe | keine | klein |
| 1 | Look: Schrift, Farben, Abstände, Ecken, Schaltflächen | `theme.rs`, `app.rs` | klein |
| 2 | Kopfleiste: Ausgabe mit Zustand (aus, läuft, pausiert, Problem) und Pause | `editor.rs` | mittel |
| 3 | Szenen als größere Einträge mit Hotkey; Aktionen im Kontextmenü | `editor.rs` | mittel |
| 4 | Eigenschaften in Gruppen: Quelle, Lage, Aussehen. Display-Einstellungen in ein eigenes Fenster | `editor.rs` | mittel |
| 5 | Einstellungsfenster statt Menü: Start, Schließen, Hotkey, "Hide this editor", "Own screen" | `editor.rs`, `close.rs`, `screen.rs` | mittel |
| 6 | Leere Szene: Schaltflächen für Fenster, Monitor, Bild und Text direkt auf der Leinwand | `canvas.rs` | klein |

Bei wenig Zeit zuerst 1 und 2: Sie verändern den Eindruck am stärksten.

`editor.rs` hat schon über 700 Zeilen. Beim Umbau in Kopfleiste, Listen und Eigenschaften aufteilen.

## Regeln

- Text mindestens 4,5:1 Kontrast. Alles, was per Ziehen geht, geht auch per Schaltfläche.
- Muss bei der kleinsten Fenstergröße (800 x 500) passen.
- Texte der App bleiben Englisch.
- Pausiert und Problem nie nur über Farbe zeigen, immer auch mit Text.

## Offene Fragen

- Dunkel lassen oder zusätzlich ein helles Design?
- Welche Programme gefallen dir optisch, zum Beispiel Discord oder OBS?
