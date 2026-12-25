//! Layer placement, hit testing and snapping. Independent of the renderer.

use crate::{Crop, Fit, Layer};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where to draw a source inside its layer and which part of it (in 0..1 texture coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub dst: Rect,
    pub uv: Rect,
}

/// Returns `None` when the crop lies completely outside the source.
pub fn place(layer: &Layer, src_w: f32, src_h: f32) -> Option<Placement> {
    let c = layer.crop.unwrap_or(Crop { x: 0.0, y: 0.0, width: src_w, height: src_h });
    let (mut sx, mut sy) = (c.x, c.y);
    let mut sw = c.width.min(src_w - sx);
    let mut sh = c.height.min(src_h - sy);
    if sw <= 0.0 || sh <= 0.0 {
        return None;
    }
    let mut dst = Rect { x: layer.x, y: layer.y, w: layer.width, h: layer.height };
    let (kx, ky) = (dst.w / sw, dst.h / sh);
    match layer.fit {
        Fit::Stretch => {}
        Fit::Contain => {
            let k = kx.min(ky);
            let (w, h) = (sw * k, sh * k);
            dst = Rect { x: dst.x + (dst.w - w) / 2.0, y: dst.y + (dst.h - h) / 2.0, w, h };
        }
        Fit::Cover => {
            let k = kx.max(ky);
            let (w, h) = (dst.w / k, dst.h / k);
            sx += (sw - w) / 2.0;
            sy += (sh - h) / 2.0;
            sw = w;
            sh = h;
        }
    }
    Some(Placement { dst, uv: Rect { x: sx / src_w, y: sy / src_h, w: sw / src_w, h: sh / src_h } })
}

/// Rotates the offset `(dx, dy)` clockwise (y points down).
pub fn rotate(dx: f32, dy: f32, deg: f32) -> (f32, f32) {
    let (s, c) = deg.to_radians().sin_cos();
    (dx * c - dy * s, dx * s + dy * c)
}

/// Corners in order top-left, top-right, bottom-right, bottom-left, rotated around the centre.
pub fn corners(l: &Layer) -> [(f32, f32); 4] {
    let (hw, hh) = (l.width / 2.0, l.height / 2.0);
    [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(dx, dy)| {
        let (rx, ry) = rotate(dx, dy, l.rotation_deg);
        (l.x + hw + rx, l.y + hh + ry)
    })
}

pub fn hit(l: &Layer, px: f32, py: f32) -> bool {
    let (cx, cy) = (l.x + l.width / 2.0, l.y + l.height / 2.0);
    let (dx, dy) = rotate(px - cx, py - cy, -l.rotation_deg);
    dx.abs() <= l.width / 2.0 && dy.abs() <= l.height / 2.0
}

/// Resizes by dragging corner `corner` (see [`corners`]) by a canvas-space offset.
/// The opposite corner stays where it is, also for rotated layers.
pub fn resize(l: &mut Layer, corner: usize, dx: f32, dy: f32, keep_aspect: bool) {
    let anchor_idx = (corner + 2) % 4;
    let anchor = corners(l)[anchor_idx];
    let (lx, ly) = rotate(dx, dy, -l.rotation_deg);
    let sx = if matches!(corner, 1 | 2) { 1.0 } else { -1.0 };
    let sy = if matches!(corner, 2 | 3) { 1.0 } else { -1.0 };
    let mut w = (l.width + lx * sx).max(8.0);
    let mut h = (l.height + ly * sy).max(8.0);
    if keep_aspect {
        let k = (w / l.width).max(h / l.height);
        w = l.width * k;
        h = l.height * k;
    }
    l.width = w;
    l.height = h;
    let moved = corners(l)[anchor_idx];
    l.x += anchor.0 - moved.0;
    l.y += anchor.1 - moved.1;
}

/// Resizes by dragging one side: 0 is the top, then clockwise. The opposite side stays where it is.
pub fn resize_side(l: &mut Layer, side: usize, dx: f32, dy: f32) {
    let (lx, ly) = rotate(dx, dy, -l.rotation_deg);
    let (lx, ly) = if matches!(side, 0 | 2) { (0.0, ly) } else { (lx, 0.0) };
    let (dx, dy) = rotate(lx, ly, l.rotation_deg);
    // The corner with the same number lies on that side.
    resize(l, side, dx, dy, false);
}

/// The largest size with the shape of `source` that fits into `space`.
pub fn fit_into(source: (f32, f32), space: (f32, f32)) -> (f32, f32) {
    let k = (space.0 / source.0).min(space.1 / source.1);
    ((source.0 * k).round().max(1.0), (source.1 * k).round().max(1.0))
}

/// Best offset that aligns one of `edges` with one of `targets`, and the target that was hit.
pub fn snap(edges: &[f32], targets: &[f32], threshold: f32) -> Option<(f32, f32)> {
    edges
        .iter()
        .flat_map(|e| targets.iter().map(move |t| (t - e, *t)))
        .filter(|(d, _)| d.abs() <= threshold)
        .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}

/// Edges and centres of the canvas and all other layers, as x and y snap targets.
pub fn snap_targets(layers: &[Layer], skip: usize, w: f32, h: f32) -> (Vec<f32>, Vec<f32>) {
    let mut xs = vec![0.0, w / 2.0, w];
    let mut ys = vec![0.0, h / 2.0, h];
    for (i, l) in layers.iter().enumerate() {
        if i != skip && l.visible && l.rotation_deg == 0.0 {
            xs.extend([l.x, l.x + l.width / 2.0, l.x + l.width]);
            ys.extend([l.y, l.y + l.height / 2.0, l.y + l.height]);
        }
    }
    (xs, ys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn keeps_the_shape_of_the_source() {
        assert_eq!(fit_into((1080.0, 1920.0), (1920.0, 1080.0)), (608.0, 1080.0));
        assert_eq!(fit_into((1920.0, 1080.0), (1920.0, 1080.0)), (1920.0, 1080.0));
        assert_eq!(fit_into((100.0, 100.0), (960.0, 540.0)), (540.0, 540.0));
    }

    #[test]
    fn a_side_changes_only_one_dimension() {
        let sides = [(0, (10.0, 15.0, 100.0, 55.0)), (1, (10.0, 20.0, 107.0, 50.0))];
        for (side, want) in sides.into_iter().chain([(2, (10.0, 20.0, 100.0, 45.0)), (3, (17.0, 20.0, 93.0, 50.0))]) {
            let mut l = layer(10.0, 20.0, 100.0, 50.0);
            resize_side(&mut l, side, 7.0, -5.0);
            assert_eq!((l.x, l.y, l.width, l.height), want, "side {side}");
        }
        // Rotated by a quarter turn, the top points to the right.
        let mut l = layer(0.0, 0.0, 100.0, 50.0);
        l.rotation_deg = 90.0;
        resize_side(&mut l, 0, 10.0, 0.0);
        assert!((l.width - 100.0).abs() < 0.01 && (l.height - 60.0).abs() < 0.01, "{l:?}");
    }

    fn layer(x: f32, y: f32, w: f32, h: f32) -> Layer {
        Layer::new("l".into(), Source::Color { color: "#000000".into() }, x, y, w, h)
    }

    #[test]
    fn fit_modes() {
        let mut l = layer(0.0, 0.0, 200.0, 200.0);
        let p = place(&l, 100.0, 50.0).unwrap();
        assert_eq!(p.dst, Rect { x: 0.0, y: 50.0, w: 200.0, h: 100.0 });
        l.fit = Fit::Cover;
        let p = place(&l, 100.0, 50.0).unwrap();
        assert_eq!(p.dst, Rect { x: 0.0, y: 0.0, w: 200.0, h: 200.0 });
        assert_eq!(p.uv, Rect { x: 0.25, y: 0.0, w: 0.5, h: 1.0 });
        l.fit = Fit::Stretch;
        l.crop = Some(Crop { x: 50.0, y: 0.0, width: 500.0, height: 25.0 });
        let p = place(&l, 100.0, 50.0).unwrap();
        assert_eq!(p.uv, Rect { x: 0.5, y: 0.0, w: 0.5, h: 0.5 });
        l.crop = Some(Crop { x: 100.0, y: 0.0, width: 10.0, height: 10.0 });
        assert!(place(&l, 100.0, 50.0).is_none());
    }

    #[test]
    fn rotated_hit() {
        let mut l = layer(0.0, 40.0, 100.0, 20.0);
        assert!(hit(&l, 95.0, 50.0) && !hit(&l, 50.0, 5.0));
        l.rotation_deg = 90.0;
        assert!(!hit(&l, 95.0, 50.0) && hit(&l, 50.0, 5.0));
    }

    #[test]
    fn resize_keeps_opposite_corner() {
        for deg in [0.0, 30.0, 90.0, 200.0] {
            for corner in 0..4 {
                let mut l = layer(10.0, 20.0, 100.0, 50.0);
                l.rotation_deg = deg;
                let before = corners(&l);
                resize(&mut l, corner, 7.0, -5.0, false);
                let after = corners(&l);
                let o = (corner + 2) % 4;
                assert!((before[o].0 - after[o].0).abs() < 0.01);
                assert!((before[o].1 - after[o].1).abs() < 0.01);
                assert!((before[corner].0 + 7.0 - after[corner].0).abs() < 0.01);
                assert!((before[corner].1 - 5.0 - after[corner].1).abs() < 0.01);
            }
        }
    }

    #[test]
    fn snapping_picks_nearest() {
        assert_eq!(snap(&[97.0, 197.0], &[0.0, 100.0, 199.0], 5.0), Some((2.0, 199.0)));
        assert_eq!(snap(&[50.0], &[0.0, 100.0], 5.0), None);
    }
}
