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
    Left,
    Check,
    Lock,
    Unlock,
    ToFront,
    ToBack,
    Copy,
    Paste,
    Cut,
    Trash,
    Edit,
    Fill,
    Center,
    Shape,
    Quit,
    Keyboard,
    Expand,
    Collapse,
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
            // A gear with eight teeth.
            let tooth = std::f32::consts::TAU / 8.0;
            let corner = |i: usize| {
                let (turn, radius) = [(-0.30, 5.4), (-0.19, 7.1), (0.19, 7.1), (0.30, 5.4)][i % 4];
                let (y, x) = ((((i / 4) % 8) as f32 + turn) * tooth).sin_cos();
                (8.0 + radius * x, 8.0 + radius * y)
            };
            line(&(0..=32).map(corner).collect::<Vec<_>>());
            p.circle_stroke(area.center(), 2.3 * k, stroke);
        }
        Icon::Expand => {
            line(&[(9.4, 2.4), (13.6, 2.4), (13.6, 6.6)]);
            line(&[(13.4, 2.6), (9.2, 6.8)]);
            line(&[(6.6, 13.6), (2.4, 13.6), (2.4, 9.4)]);
            line(&[(2.6, 13.4), (6.8, 9.2)]);
        }
        Icon::Collapse => {
            line(&[(9.2, 2.6), (9.2, 6.8), (13.4, 6.8)]);
            line(&[(9.4, 6.6), (13.8, 2.2)]);
            line(&[(2.6, 9.2), (6.8, 9.2), (6.8, 13.4)]);
            line(&[(6.6, 9.4), (2.2, 13.8)]);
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
        Icon::Left => line(&[(9.8, 4.0), (5.8, 8.0), (9.8, 12.0)]),
        Icon::Check => line(&[(3.0, 8.4), (6.4, 11.8), (13.0, 4.6)]),
        Icon::Lock | Icon::Unlock => {
            frame(3.0, 7.2, 10.0, 7.0);
            let right = if icon == Icon::Lock { 7.2 } else { 4.6 };
            line(&[(5.2, 7.2), (5.2, 4.6), (6.2, 2.7), (8.0, 1.9), (9.8, 2.7), (10.8, 4.6), (10.8, right)]);
        }
        Icon::ToFront => {
            line(&[(3.0, 2.5), (13.0, 2.5)]);
            line(&[(8.0, 13.5), (8.0, 5.8)]);
            line(&[(4.4, 9.2), (8.0, 5.6), (11.6, 9.2)]);
        }
        Icon::ToBack => {
            line(&[(3.0, 13.5), (13.0, 13.5)]);
            line(&[(8.0, 2.5), (8.0, 10.2)]);
            line(&[(4.4, 6.8), (8.0, 10.4), (11.6, 6.8)]);
        }
        Icon::Copy => {
            frame(5.5, 5.5, 8.5, 8.5);
            line(&[(3.4, 10.4), (2.0, 10.4), (2.0, 2.0), (10.4, 2.0), (10.4, 3.4)]);
        }
        Icon::Paste => {
            frame(3.0, 3.2, 10.0, 11.3);
            line(&[(5.8, 3.2), (5.8, 1.6), (10.2, 1.6), (10.2, 3.2)]);
            line(&[(5.8, 7.6), (10.2, 7.6)]);
            line(&[(5.8, 10.6), (9.0, 10.6)]);
        }
        Icon::Cut => {
            p.circle_stroke(at(4.0, 12.0), 2.0 * k, stroke);
            p.circle_stroke(at(12.0, 12.0), 2.0 * k, stroke);
            line(&[(5.2, 10.4), (11.6, 1.8)]);
            line(&[(10.8, 10.4), (4.4, 1.8)]);
        }
        Icon::Trash => {
            line(&[(2.2, 4.0), (13.8, 4.0)]);
            line(&[(5.8, 4.0), (5.8, 2.0), (10.2, 2.0), (10.2, 4.0)]);
            line(&[(3.6, 4.0), (4.3, 14.0), (11.7, 14.0), (12.4, 4.0)]);
        }
        Icon::Edit => line(&[(2.5, 13.5), (3.2, 10.2), (10.8, 2.6), (13.4, 5.2), (5.8, 12.8), (2.5, 13.5)]),
        Icon::Fill => {
            for (x, y, dx, dy) in
                [(2.0, 2.0, 1.0, 1.0), (14.0, 2.0, -1.0, 1.0), (14.0, 14.0, -1.0, -1.0), (2.0, 14.0, 1.0, -1.0)]
            {
                line(&[(x + 3.6 * dx, y), (x, y), (x, y + 3.6 * dy)]);
            }
        }
        Icon::Center => {
            p.circle_stroke(area.center(), 3.2 * k, stroke);
            line(&[(8.0, 1.0), (8.0, 4.8)]);
            line(&[(8.0, 11.2), (8.0, 15.0)]);
            line(&[(1.0, 8.0), (4.8, 8.0)]);
            line(&[(11.2, 8.0), (15.0, 8.0)]);
        }
        Icon::Shape => {
            frame(1.5, 4.0, 13.0, 8.0);
            line(&[(4.5, 8.0), (11.5, 8.0)]);
        }
        Icon::Keyboard => {
            frame(1.0, 3.8, 14.0, 8.6);
            for x in [4.0, 6.7, 9.4, 12.1] {
                p.circle_filled(at(x, 6.7), 0.75 * k, color);
            }
            line(&[(5.0, 9.8), (11.0, 9.8)]);
        }
        Icon::Quit => {
            line(&[(8.0, 1.8), (8.0, 7.6)]);
            let arc = (0..=16).map(|i| {
                let a = -0.9 + (std::f32::consts::TAU - 1.35) * i as f32 / 16.0;
                (8.0 + 5.6 * a.cos(), 8.8 + 5.6 * a.sin())
            });
            line(&arc.collect::<Vec<_>>());
        }
        Icon::More => {
            for x in [3.0, 8.0, 13.0] {
                p.circle_filled(pos2(at(x, 0.0).x, area.center().y), 1.4 * k, color);
            }
        }
    }
}
