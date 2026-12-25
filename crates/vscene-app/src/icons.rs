//! Symbols drawn as lines on a 16 x 16 grid, so they stay sharp at every scale.

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use vscene_core::Source;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Window,
    Monitor,
    Image,
    Text,
    Color,
    Redact,
    Visible,
    Hidden,
    Pause,
    Play,
    Plus,
    Settings,
    Down,
    MoveUp,
    MoveDown,
    More,
}

impl From<&Source> for Icon {
    fn from(s: &Source) -> Self {
        match s {
            Source::Window { .. } => Icon::Window,
            Source::Monitor { .. } => Icon::Monitor,
            Source::Image { .. } => Icon::Image,
            Source::Text { .. } => Icon::Text,
            Source::Color { .. } => Icon::Color,
            Source::Redact { .. } => Icon::Redact,
        }
    }
}

pub fn paint(p: &Painter, area: Rect, icon: Icon, color: Color32) {
    let k = area.width() / 16.0;
    let at = |x: f32, y: f32| area.min + vec2(x, y) * k;
    let stroke = Stroke::new(1.3 * k, color);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|(x, y)| at(*x, *y)).collect::<Vec<Pos2>>(), stroke));
    };
    let frame = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_stroke(Rect::from_min_size(at(x, y), vec2(w, h) * k), 2.3 * k, stroke, StrokeKind::Middle);
    };
    let block = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_filled(Rect::from_min_size(at(x, y), vec2(w, h) * k), 0.4 * k, color);
    };
    let eye = |p: &Painter| {
        let lid = |s: f32| -> Vec<Pos2> {
            (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    at(1.0 + 14.0 * t, 8.0 - s * 4.6 * (std::f32::consts::PI * t).sin())
                })
                .collect()
        };
        p.add(Shape::line(lid(1.0), stroke));
        p.add(Shape::line(lid(-1.0), stroke));
    };
    match icon {
        Icon::Window => {
            frame(1.5, 2.5, 13.0, 11.0);
            line(&[(1.5, 6.0), (14.5, 6.0)]);
        }
        Icon::Monitor => {
            frame(1.5, 2.0, 13.0, 9.0);
            line(&[(8.0, 11.0), (8.0, 14.0)]);
            line(&[(5.0, 14.0), (11.0, 14.0)]);
        }
        Icon::Image => {
            frame(1.5, 2.5, 13.0, 11.0);
            line(&[(2.2, 12.0), (6.0, 8.0), (9.0, 11.0), (11.0, 9.0), (14.0, 12.0)]);
        }
        Icon::Text => {
            line(&[(3.0, 4.6), (3.0, 3.0), (13.0, 3.0), (13.0, 4.6)]);
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(6.2, 13.0), (9.8, 13.0)]);
        }
        Icon::Color => {
            p.circle_filled(area.center(), 6.0 * k, color);
        }
        Icon::Redact => {
            for (x, y) in [(2.0, 2.0), (10.0, 2.0), (6.0, 6.0), (2.0, 10.0), (10.0, 10.0)] {
                block(x, y, 4.0, 4.0);
            }
        }
        Icon::Visible => {
            eye(p);
            p.circle_stroke(area.center(), 2.0 * k, stroke);
        }
        Icon::Hidden => {
            eye(p);
            line(&[(3.0, 13.5), (13.0, 2.5)]);
        }
        Icon::Pause => {
            for x in [3.6, 9.6] {
                p.rect_filled(Rect::from_min_size(at(x, 2.5), vec2(2.8, 11.0) * k), 1.2 * k, color);
            }
        }
        Icon::Play => {
            let points = vec![at(4.5, 2.5), at(13.5, 8.0), at(4.5, 13.5)];
            p.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Settings => {
            line(&[(1.5, 4.5), (8.8, 4.5)]);
            line(&[(13.2, 4.5), (14.5, 4.5)]);
            line(&[(1.5, 11.5), (2.8, 11.5)]);
            line(&[(7.2, 11.5), (14.5, 11.5)]);
            p.circle_stroke(at(11.0, 4.5), 2.1 * k, stroke);
            p.circle_stroke(at(5.0, 11.5), 2.1 * k, stroke);
        }
        Icon::Down => line(&[(4.3, 6.3), (8.0, 10.0), (11.7, 6.3)]),
        Icon::MoveUp => {
            line(&[(8.0, 13.0), (8.0, 3.4)]);
            line(&[(4.0, 7.2), (8.0, 3.2), (12.0, 7.2)]);
        }
        Icon::MoveDown => {
            line(&[(8.0, 3.0), (8.0, 12.6)]);
            line(&[(4.0, 8.8), (8.0, 12.8), (12.0, 8.8)]);
        }
        Icon::More => {
            for x in [3.0, 8.0, 13.0] {
                p.circle_filled(pos2(at(x, 0.0).x, area.center().y), 1.4 * k, color);
            }
        }
    }
}
