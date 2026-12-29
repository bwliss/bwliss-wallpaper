// SPDX-License-Identifier: MIT
//! Material 3 Expressive SDF alpha mask rasterizer using libglint's 35 shapes.

use glint::shapes::MaterialShape;

use crate::transitions::mix_u64;

pub const SHAPE_MASK_SIZE: u32 = 512;

pub fn pick_material_shape(seed: u64) -> MaterialShape {
    let idx = (mix_u64(seed) as usize) % MaterialShape::ALL.len();
    MaterialShape::ALL[idx]
}

/// Generates an RGBA8 alpha mask for `shape` centered inside a unit square.
pub fn rasterize_shape_mask(shape: MaterialShape, size: u32) -> (u32, u32, Vec<u8>) {
    let size = size.clamp(64, 1024);
    let poly = shape.outline().flatten(0.003);
    let n = poly.len();
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    if n < 3 {
        return (size, size, pixels);
    }

    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &[x, y] in &poly {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let span = (max_x - min_x).max(max_y - min_y).max(1e-4);
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let norm: Vec<[f32; 2]> = poly
        .iter()
        .map(|&[x, y]| [(x - cx) / span * 0.84 + 0.5, (y - cy) / span * 0.84 + 0.5])
        .collect();

    let inv = 1.0 / (size as f32);
    let aa = 1.5 * inv;
    for py in 0..size {
        let y = (py as f32 + 0.5) * inv;
        for px in 0..size {
            let x = (px as f32 + 0.5) * inv;
            let inside = point_in_poly(x, y, &norm);
            let dist = min_edge_dist(x, y, &norm);
            let signed = if inside { dist } else { -dist };
            let cov = smoothstep(-aa, aa, signed);
            let v = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            let off = ((py * size + px) * 4) as usize;
            pixels[off] = v;
            pixels[off + 1] = v;
            pixels[off + 2] = v;
            pixels[off + 3] = v;
        }
    }
    (size, size, pixels)
}

pub fn solid_white_mask() -> (u32, u32, Vec<u8>) {
    (1, 1, vec![255, 255, 255, 255])
}

fn point_in_poly(px: f32, py: f32, poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        let intersects = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / ((yj - yi).abs().max(1e-7).copysign(yj - yi)) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn min_edge_dist(px: f32, py: f32, poly: &[[f32; 2]]) -> f32 {
    let mut best_sq = f32::MAX;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let [ax, ay] = poly[j];
        let [bx, by] = poly[i];
        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq > 1e-10 {
            (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let ex = px - (ax + dx * t);
        let ey = py - (ay + dy * t);
        let d_sq = ex * ex + ey * ey;
        if d_sq < best_sq {
            best_sq = d_sq;
        }
        j = i;
    }
    best_sq.sqrt()
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_mask_is_filled_at_center_and_empty_at_corner() {
        let (w, h, px) = rasterize_shape_mask(MaterialShape::Circle, 64);
        assert_eq!((w, h), (64, 64));
        let center = ((32 * 64 + 32) * 4) as usize;
        assert!(px[center] > 240);
        assert!(px[0] < 15);
    }
}
