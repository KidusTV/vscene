//! The switch between live and paused.
//!
//! Both states stay visible and only the thumb moves. It hangs on a spring, so it can be turned
//! around halfway, thrown with the mouse, and also follows the hotkey.

use egui::{pos2, vec2, Align2, Color32, Painter, Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType};

use crate::icons::{self, Icon};
use crate::theme::Hint as _;
use crate::theme::{self, glass, mix, LIVE, ON_PAUSED, PAUSED, SECONDARY, TEXT};

const STIFFNESS: f32 = 460.0;
/// A little less than needed to stop without overshooting.
const DAMPING: f32 = 33.0;
const IDLE: Color32 = Color32::from_rgb(62, 65, 79);

#[derive(Default)]
pub struct Toggle {
    /// 0 is live, 1 is paused.
    position: f32,
    speed: f32,
    /// Where the thumb was grabbed, relative to its position.
    grabbed: Option<f32>,
}

impl Toggle {
    /// How much of the way to "Paused" the thumb is, for colors that follow it.
    pub fn amount(&self) -> f32 {
        self.position.clamp(0.0, 1.0)
    }

    fn advance(&mut self, target: f32, seconds: f32) {
        // Small steps keep the spring stable after a slow frame.
        let steps = (seconds / 0.004).ceil().max(1.0);
        let dt = seconds / steps;
        for _ in 0..steps as u32 {
            self.speed += (STIFFNESS * (target - self.position) - DAMPING * self.speed) * dt;
            self.position += self.speed * dt;
        }
        if (target - self.position).abs() < 0.001 && self.speed.abs() < 0.02 {
            (self.position, self.speed) = (target, 0.0);
        }
    }

    /// Returns the new state if the user changed it.
    pub fn ui(&mut self, ui: &mut Ui, first: &str, live: bool, paused: bool, hotkey: &str) -> Option<bool> {
        let (rect, r) = ui.allocate_exact_size(vec2(214.0, 42.0), Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), paused, "Pause output"));
        let track = rect.shrink(1.0);
        let half = track.width() / 2.0;
        let at = |x: f32| (x - track.left() - half / 2.0) / half;

        let mut wanted = None;
        if r.drag_started_by(egui::PointerButton::Primary) {
            let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(track.center());
            self.grabbed = Some(at(press.x) - self.position);
        }
        let seconds = ui.input(|i| i.stable_dt).min(0.05);
        if let (Some(offset), Some(p)) = (self.grabbed, r.interact_pointer_pos()) {
            let to = (at(p.x) - offset).clamp(0.0, 1.0);
            self.speed = (to - self.position) / seconds.max(0.001);
            self.position = to;
        }
        if self.grabbed.is_some() && !r.dragged() {
            self.grabbed = None;
            // A quick flick is enough, the thumb need not get past the middle.
            self.speed = self.speed.clamp(-14.0, 14.0);
            let to = self.position + self.speed * 0.06 > 0.5;
            wanted = (to != paused).then_some(to);
        } else if r.clicked() {
            // Each side stands for its state, so a second click never resumes by accident.
            let to = r.interact_pointer_pos().map_or(!paused, |p| p.x > track.center().x);
            wanted = (to != paused).then_some(to);
        }
        let target = if wanted.unwrap_or(paused) { 1.0 } else { 0.0 };
        if self.grabbed.is_none() && (self.position != target || self.speed != 0.0) {
            if ui.style().animation_time > 0.0 {
                self.advance(target, seconds);
                ui.ctx().request_repaint();
            } else {
                (self.position, self.speed) = (target, 0.0);
            }
        }
        self.paint(ui, &r, track, first, live);

        let left = r.hover_pos().is_some_and(|p| p.x < track.center().x);
        let hint = match (left, paused) {
            (true, true) => "Show the scene again",
            (true, false) if live => "The scene is visible on your output",
            (true, false) => "Choose an output to go live",
            (false, true) => "All outputs show “Paused”",
            (false, false) => "Show “Paused” instead of the scene on all outputs",
        };
        let hint = if hotkey.is_empty() { hint.to_string() } else { format!("{hint}\n{hotkey}") };
        r.hint(hint);
        wanted
    }

    fn paint(&self, ui: &Ui, r: &Response, track: Rect, first: &str, live: bool) {
        let t = self.amount();
        let half = track.width() / 2.0;
        ui.painter().rect_filled(track, 20.0, mix(glass(18), PAUSED.gamma_multiply(0.16), t));

        // The faster it moves, the longer it gets. At the ends it is squeezed instead of leaving.
        let press = ui.ctx().animate_bool(r.id.with("press"), r.is_pointer_button_down_on());
        let stretch = (self.speed.abs() * 2.2).min(20.0);
        let center = track.left() + half * (0.5 + self.position);
        let left = (center - (half + stretch) / 2.0).clamp(track.left(), track.right() - half * 0.8);
        let right = (center + (half + stretch) / 2.0).clamp(track.left() + half * 0.8, track.right());
        let thumb = Rect::from_min_max(pos2(left, track.top()), pos2(right, track.bottom())).shrink(3.0 + press);
        let color = mix(if live { LIVE } else { IDLE }, PAUSED, t);
        if live || t > 0.0 {
            ui.painter().rect_filled(thumb.expand(3.0), 20.0, color.gamma_multiply(0.18));
        }
        ui.painter().rect_filled(thumb, 18.0, color);

        // The labels change their color exactly where the edge of the thumb crosses them.
        let on_thumb = if live || t > 0.5 { ON_PAUSED } else { TEXT };
        let clip = ui.clip_rect();
        let before = Rect::from_min_max(clip.min, pos2(thumb.left(), clip.bottom()));
        let after = Rect::from_min_max(pos2(thumb.right(), clip.top()), clip.max);
        for (area, color) in [(before, SECONDARY), (after, SECONDARY), (thumb, on_thumb)] {
            let painter = ui.painter().with_clip_rect(area.intersect(clip));
            let side = |k: f32| Rect::from_min_size(track.min + vec2(half * k, 0.0), vec2(half, track.height()));
            label(ui, &painter, side(0.0), first, color, |at| match live {
                true => painter.circle_filled(at.center(), 4.0, color),
                false => painter.circle_stroke(at.center(), 3.6, Stroke::new(1.5_f32, color)),
            });
            label(ui, &painter, side(1.0), "Paused", color, |at| icons::paint(&painter, at, Icon::Pause, color));
        }
        theme::focus_ring(ui, r, 20.0);
    }
}

fn label<R>(ui: &Ui, painter: &Painter, area: Rect, text: &str, color: Color32, symbol: impl FnOnce(Rect) -> R) {
    let galley = theme::line(ui, text, theme::semibold(14.5), area.width());
    let width = 12.0 + 8.0 + galley.size().x;
    let left = area.center().x - width / 2.0;
    symbol(Rect::from_center_size(pos2(left + 6.0, area.center().y), Vec2::splat(12.0)));
    let place = Align2::LEFT_CENTER.anchor_size(pos2(left + 20.0, area.center().y), galley.size());
    painter.galley_with_override_text_color(place.min, galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_quickly_at_any_frame_rate() {
        for fps in [20.0, 60.0, 144.0] {
            let mut t = Toggle::default();
            let mut highest = 0.0f32;
            for _ in 0..(fps * 0.6) as u32 {
                t.advance(1.0, 1.0 / fps);
                highest = highest.max(t.position);
            }
            assert_eq!((t.position, t.speed), (1.0, 0.0), "at {fps} fps");
            assert!(highest < 1.06, "{highest} at {fps} fps");
        }
    }

    #[test]
    fn turns_around_without_a_jump() {
        let mut t = Toggle::default();
        (0..6).for_each(|_| t.advance(1.0, 1.0 / 60.0));
        let before = t.position;
        assert!(before > 0.2 && before < 1.0);
        t.advance(0.0, 1.0 / 60.0);
        assert!((t.position - before).abs() < 0.2);
    }
}
