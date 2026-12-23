//! Shared, unrotated page geometry for drawing, picking and PDF export.
use super::{Annotation, Kind, Point2, Shape};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub(super) fn sharp(value: &u8) -> bool {
    *value == 0
}

pub(super) fn outline(a: &Annotation) -> Vec<Point2> {
    let amount = f32::from(a.style.corner_rounding.min(100)) / 100.;
    let map = |points: &[Point2]| points.iter().map(|p| a.local(*p)).collect::<Vec<_>>();
    let points = match &a.kind {
        Kind::Rectangle => map(&Shape::Square.outline()),
        Kind::Ellipse => map(&Shape::Circle.outline()),
        Kind::Polygon { points, .. } => map(points),
        Kind::Shape {
            shape: Shape::Semicircle,
        } if amount > 0. => {
            return map(&semicircle(amount));
        }
        Kind::Shape {
            shape: Shape::Cloud,
        } if amount > 0. => return map(&cloud(amount)),
        Kind::Shape { shape } => map(&shape.outline()),
        _ => unreachable!("Only drawing shapes have a vertex outline"),
    };
    if amount == 0. || !a.kind.supports_rounded_corners() {
        return points;
    }
    round_vertices(points, amount)
}

// Soften the cusps of the existing circular lobes without adding a separate
// arc for each sample along a lobe.
fn cloud(amount: f32) -> Vec<Point2> {
    let mut points = Shape::Cloud.outline();
    clean(&mut points);
    let n = points.len();
    for _ in 0..3 {
        let old = points.clone();
        for (i, p) in points.iter_mut().enumerate() {
            let prev = old[(i + n - 1) % n];
            let next = old[(i + 1) % n];
            for k in 0..2 {
                p[k] += (prev[k] + next[k] - 2. * p[k]) * amount * 0.25;
            }
        }
    }
    points
}

fn clean(points: &mut Vec<Point2>) {
    let same = |a: Point2, b: Point2| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) < 0.0001;
    points.dedup_by(|a, b| same(*a, *b));
    if points.len() > 1 && same(points[0], points[points.len() - 1]) {
        points.pop();
    }
}

fn round_vertices(mut vertices: Vec<Point2>, amount: f32) -> Vec<Point2> {
    clean(&mut vertices);
    let n = vertices.len();
    if n < 3 {
        return vertices;
    }
    // Bound the extra work for long hand-drawn polygons. Trim at most half
    // each edge so adjacent corners never pass one another.
    let steps = (2048 / n).clamp(2, 16);
    let mut result = Vec::with_capacity(n * (steps + 1));
    for (i, &b) in vertices.iter().enumerate() {
        let diff = |p: Point2| [p[0] - b[0], p[1] - b[1]];
        let u = diff(vertices[(i + n - 1) % n]);
        let v = diff(vertices[(i + 1) % n]);
        let (l, r) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        let dot = (u[0] * v[0] + u[1] * v[1]) / (l * r);
        if dot.abs() >= 0.99999 {
            result.push(b);
            continue;
        }
        // A rational quadratic with the corner as its control point traces
        // a circular arc, including at reflex corners and in either winding.
        let weight = ((1. - dot) * 0.5).sqrt();
        let trim = l.min(r) * amount * 0.5;
        for j in 0..=steps {
            let t = j as f32 / steps as f32;
            let s = 1. - t;
            let scale = trim / (s * s + 2. * weight * s * t + t * t);
            result.push([0, 1].map(|k| b[k] + scale * (s * s * u[k] / l + t * t * v[k] / r)));
        }
    }
    clean(&mut result);
    result
}

fn semicircle(amount: f32) -> Vec<Point2> {
    // The two small arcs are tangent to both the flat base and the dome.
    let radius = amount * 0.5;
    let x = (1. - amount).sqrt();
    let angle = radius.atan2(x);
    let mut points = Vec::new();
    for (cx, cy, r, start, end, steps) in [
        (-x, -radius, radius, FRAC_PI_2, PI + angle, 32),
        (0., 0., 1., PI + angle, TAU - angle, 64),
        (x, -radius, radius, -angle, FRAC_PI_2, 32),
    ] {
        for i in 0..=steps {
            let theta = start + (end - start) * i as f32 / steps as f32;
            points.push([
                0.5 + 0.5 * (cx + r * theta.cos()),
                1. + cy + r * theta.sin(),
            ]);
        }
    }
    clean(&mut points);
    points
}
