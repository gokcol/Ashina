//! Lay out a single caption in reading order. The same rotated runs are used
//! by the canvas, hit testing and the vector text in a PDF appearance.
use super::{
    Annotation, Box2, Frame, Point2, Primitive, advance, direction, distance, lerp, nearest_along,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Part {
    pub range: Range<usize>,
    pub rect: Box2,
    pub rotation: f32,
}

impl Part {
    pub(super) fn clears(&self, tip: Point2, radius: f32) -> bool {
        let [x, y] = super::super::rotate(tip, self.rect, -self.rotation);
        let [l, t, r, b] = self.rect;
        (x - x.clamp(l, r)).hypot(y - y.clamp(t, b)) > radius
    }
}

/// The offset route has its own length. Measuring on the shaft instead would
/// bunch letters on the inside of a bend and spread them on the outside.
struct Baseline {
    points: Vec<Point2>,
    lengths: Vec<f32>,
    middle: f32,
}

impl Baseline {
    fn new(mut path: Vec<Point2>, frame: &Frame, offset: f32) -> Option<Self> {
        // Pick one direction for the entire string, even where the tangent
        // crosses vertical. Flips must never mirror individual letters.
        let (index, t) = if frame.reversed {
            path.reverse();
            (path.len() - 2 - frame.segment, 1. - frame.fraction)
        } else {
            (frame.segment, frame.fraction)
        };
        if offset != 0. {
            let mut previous = path[0];
            for i in 0..path.len() {
                let point = path[i];
                let next = path.get(i + 1).copied().unwrap_or(point);
                let [dx, dy] = direction(previous, next)?;
                path[i] = [point[0] + dy * offset, point[1] - dx * offset];
                previous = point;
            }
        }
        let mut lengths = Vec::with_capacity(path.len());
        lengths.push(0.);
        for (i, pair) in path.windows(2).enumerate() {
            lengths.push(lengths[i] + distance(pair[0], pair[1]) as f32);
        }
        let middle = lengths[index] + t * (lengths[index + 1] - lengths[index]);
        Some(Self {
            points: path,
            lengths,
            middle,
        })
    }

    /// Continue at the endpoint tangent when the user drags an above/below
    /// label past a tip. Clamping each letter would stack them at that tip.
    fn at(&self, delta: f32) -> Option<Point2> {
        let d = self.middle + delta;
        let i = self
            .lengths
            .partition_point(|&s| s < d)
            .clamp(1, self.points.len() - 1);
        let span = self.lengths[i] - self.lengths[i - 1];
        (span > 1e-5).then(|| {
            lerp(
                self.points[i - 1],
                self.points[i],
                (d - self.lengths[i - 1]) / span,
            )
        })
    }
}

pub(super) fn arrange(
    a: &Annotation,
    path: &[Point2],
    frame: &Frame,
    offset: f32,
    text: &str,
    size: f32,
    width: f32,
) -> Option<Vec<Part>> {
    let path = path.iter().map(|&p| a.rotated(p)).collect();
    let track = Baseline::new(path, frame, offset)?;
    let mut x = -width * 0.5;
    let h = size * 0.675 + 1.;
    let mut parts = Vec::with_capacity(text.chars().count());
    let mut last: Option<Point2> = None;
    for (start, cluster) in text.grapheme_indices(true) {
        let width = advance(cluster, size);
        let mid = x + width * 0.5;
        let [cx, cy] = track.at(mid)?;
        // Sample both sides so a narrow letter at a sample boundary has a
        // continuous angle as the user drags the caption along the route.
        let reach = (size * 0.3).max(width * 0.5);
        let [dx, dy] = direction(track.at(mid - reach)?, track.at(mid + reach)?)?;
        if let Some([u, v]) = last
            && dx * u + dy * v < 0.8
        {
            // A cusp or a folded inner offset cannot hold legible letters.
            // Leave the caption intact at the central tangent in that case.
            return None;
        }
        last = Some([dx, dy]);
        let w = width * 0.5 + 0.5;
        parts.push(Part {
            range: start..start + cluster.len(),
            rect: [cx - w, cy - h, cx + w, cy + h],
            rotation: dy.atan2(dx).to_degrees(),
        });
        x += width;
    }
    Some(parts)
}

/// Remove a continuous length of the *actual* shaft after fitting the heads.
/// A rectangular cut would leave visible bits of the line through the text.
pub(super) fn cut_gap(
    a: &Annotation,
    path: &[Point2],
    anchor: Point2,
    radius: f32,
    out: &mut Vec<Primitive>,
) {
    let Some((at, _)) = nearest_along(path, a.untransformed(anchor), false) else {
        return;
    };
    let left = at - f64::from(radius);
    let right = at + f64::from(radius);
    let mut before = vec![path[0]];
    let mut after = Vec::new();
    let mut d = 0.;
    for pair in path.windows(2) {
        let len = distance(pair[0], pair[1]);
        let next = d + len;
        let at = |s| lerp(pair[0], pair[1], ((s - d) / len) as f32);
        if next <= left {
            before.push(pair[1]);
        } else if d < left {
            before.push(at(left));
        }
        if next > right {
            if after.is_empty() {
                after.push(at(right.max(d)));
            }
            after.push(pair[1]);
        }
        d = next;
    }
    for points in [before, after] {
        if points.len() >= 2 {
            out.push(Primitive::Path {
                points,
                closed: false,
                fill: false,
            });
        }
    }
}
