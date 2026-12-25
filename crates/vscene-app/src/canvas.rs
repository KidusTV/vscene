//! The live preview with selection, moving, resizing and snapping.

use egui::{pos2, vec2, Color32, CursorIcon, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use vscene_core::geometry::{corners, hit, resize, snap, snap_targets};
use vscene_core::{Display, Layer, Scene, Source};

use crate::app::PREVIEW;

const ACCENT: Color32 = Color32::from_rgb(110, 150, 255);
const HANDLE: f32 = 9.0;
const SNAP: f32 = 7.0;

pub struct Drag {
    layer: String,
    start: Pos2,
    original: Layer,
    corner: Option<usize>,
}

#[derive(Default)]
pub struct Canvas {
    drag: Option<Drag>,
}

impl Canvas {
    pub fn ui(&mut self, ui: &mut Ui, display: &Display, scene: &mut Scene, selected: &mut Option<String>) {
        let (w, h) = (display.width as f32, display.height as f32);
        let area = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        let inner = area.shrink(16.0);
        let zoom = (inner.width() / w).min(inner.height() / h).max(0.01);
        let view = Rect::from_center_size(inner.center(), vec2(w, h) * zoom);
        let to_screen = |(x, y): (f32, f32)| view.min + vec2(x, y) * zoom;
        let to_canvas = |p: Pos2| ((p - view.min) / zoom).to_pos2();
        let painter = ui.painter_at(area);

        painter.rect_filled(view, 0.0, Color32::BLACK);
        painter.image(PREVIEW, view, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        let border = Stroke::new(1.0_f32, Color32::from_gray(80));
        painter.rect_stroke(view, 0.0, border, egui::StrokeKind::Outside);

        let pointer = response.interact_pointer_pos().or(response.hover_pos());
        let corner_at = |scene: &Scene, id: &Option<String>, p: Pos2| {
            let l = &scene.layers[scene.layer_index(id.as_ref()?)?];
            if l.locked {
                return None;
            }
            corners(l).iter().position(|c| to_screen(*c).distance(p) <= HANDLE)
        };
        let layer_at = |scene: &Scene, p: Pos2| {
            let p = to_canvas(p);
            scene.layers.iter().rev().find(|l| l.visible && !l.locked && hit(l, p.x, p.y)).map(|l| l.id.clone())
        };

        // The press position matters, not where the pointer is once egui recognises a drag.
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = press {
                let corner = corner_at(scene, selected, p);
                if corner.is_none() {
                    let on_selected = selected
                        .as_ref()
                        .and_then(|id| scene.layer_index(id))
                        .map(|i| &scene.layers[i])
                        .is_some_and(|l| l.visible && !l.locked && hit(l, to_canvas(p).x, to_canvas(p).y));
                    if !on_selected {
                        *selected = layer_at(scene, p);
                    }
                }
                self.drag = selected.as_ref().and_then(|id| scene.layer_index(id)).and_then(|i| {
                    let original = scene.layers[i].clone();
                    (!original.locked).then(|| Drag { layer: original.id.clone(), start: p, original, corner })
                });
            }
        } else if response.clicked() {
            *selected = pointer.and_then(|p| layer_at(scene, p));
        }
        if !response.dragged() && !response.drag_started() {
            self.drag = None;
        }

        let mut guides = (None, None);
        if let (Some(drag), Some(p)) = (&self.drag, pointer) {
            if let Some(i) = scene.layer_index(&drag.layer) {
                let modifiers = ui.input(|i| i.modifiers);
                let threshold = if modifiers.alt { 0.0 } else { SNAP / zoom };
                guides = apply_drag(drag, scene, i, (p - drag.start) / zoom, (w, h), threshold, modifiers.shift);
            }
        }
        if let Some(x) = guides.0 {
            painter.line_segment([to_screen((x, 0.0)), to_screen((x, h))], Stroke::new(1.0_f32, ACCENT));
        }
        if let Some(y) = guides.1 {
            painter.line_segment([to_screen((0.0, y)), to_screen((w, y))], Stroke::new(1.0_f32, ACCENT));
        }

        if let Some(p) = response.hover_pos() {
            if corner_at(scene, selected, p).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            } else if layer_at(scene, p).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Move);
            }
        }

        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if let Some(i) = selected.as_ref().and_then(|id| scene.layer_index(id)) {
            if !typing && self.drag.is_none() {
                if ui.input(|i| i.key_pressed(Key::Delete)) {
                    scene.layers.remove(i);
                    *selected = None;
                    return;
                }
                nudge(ui, &mut scene.layers[i]);
            }
            let l = &scene.layers[i];
            let c = corners(l).map(to_screen);
            let color = if l.locked { Color32::from_gray(150) } else { ACCENT };
            for k in 0..4 {
                painter.line_segment([c[k], c[(k + 1) % 4]], Stroke::new(1.5_f32, color));
            }
            if !l.locked {
                for p in c {
                    let r = Rect::from_center_size(p, Vec2::splat(HANDLE));
                    painter.rect_filled(r, 2.0, Color32::WHITE);
                    painter.rect_stroke(r, 2.0, Stroke::new(1.5_f32, color), egui::StrokeKind::Inside);
                }
            }
        }
        if scene.layers.is_empty() {
            painter.text(
                view.center(),
                egui::Align2::CENTER_CENTER,
                "This scene is empty. Use \"+ Add\" to show a window, monitor, image or text.",
                egui::FontId::proportional(16.0),
                Color32::from_gray(170),
            );
        }
    }
}

fn nudge(ui: &Ui, l: &mut Layer) {
    if l.locked {
        return;
    }
    let step = if ui.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
    ui.input(|i| {
        for (key, dx, dy) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            if i.key_pressed(key) {
                l.x += dx * step;
                l.y += dy * step;
            }
        }
    });
}

/// Returns the snap lines that were hit, in canvas coordinates.
fn apply_drag(
    drag: &Drag,
    scene: &mut Scene,
    i: usize,
    delta: Vec2,
    canvas: (f32, f32),
    threshold: f32,
    shift: bool,
) -> (Option<f32>, Option<f32>) {
    let o = &drag.original;
    let mut l = o.clone();
    let (xs, ys) = snap_targets(&scene.layers, i, canvas.0, canvas.1);
    let upright = o.rotation_deg == 0.0;
    let mut guides = (None, None);
    match drag.corner {
        None => {
            l.x += delta.x;
            l.y += delta.y;
            if upright && threshold > 0.0 {
                if let Some((d, t)) = snap(&[l.x, l.x + l.width / 2.0, l.x + l.width], &xs, threshold) {
                    l.x += d;
                    guides.0 = Some(t);
                }
                if let Some((d, t)) = snap(&[l.y, l.y + l.height / 2.0, l.y + l.height], &ys, threshold) {
                    l.y += d;
                    guides.1 = Some(t);
                }
            }
            (l.x, l.y) = (l.x.round(), l.y.round());
        }
        Some(corner) => {
            let (mut dx, mut dy) = (delta.x, delta.y);
            // Pictures keep their shape unless Shift is held, plain areas the other way round.
            let picture = matches!(o.source, Source::Window { .. } | Source::Monitor { .. } | Source::Image { .. });
            let keep = picture != shift;
            if upright && threshold > 0.0 && !keep {
                let (cx, cy) = corners(o)[corner];
                if let Some((d, t)) = snap(&[cx + dx], &xs, threshold) {
                    dx += d;
                    guides.0 = Some(t);
                }
                if let Some((d, t)) = snap(&[cy + dy], &ys, threshold) {
                    dy += d;
                    guides.1 = Some(t);
                }
            }
            resize(&mut l, corner, dx, dy, keep);
        }
    }
    scene.layers[i] = l;
    guides
}
