//! Stroke geometry shared by the interactive canvas and saved PDF appearances.
use crate::annotations::{Point2, Primitive};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
    Wave,
    ShortDash,
    Zigzag,
    CrossTicks,
}
impl StrokeStyle {
    pub const ALL: [Self; 8] = [
        Self::Solid,
        Self::Dashed,
        Self::ShortDash,
        Self::Dotted,
        Self::DashDot,
        Self::Wave,
        Self::Zigzag,
        Self::CrossTicks,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Dashed => "Dashed",
            Self::Dotted => "Dotted",
            Self::DashDot => "Dash-dot",
            Self::Wave => "Wavy",
            Self::ShortDash => "Short dash",
            Self::Zigzag => "Zigzag",
            Self::CrossTicks => "Cross ticks",
        }
    }
    /// Gap between dashes, distance between dots or ticks, or one wavelength.
    pub fn default_spacing(self, width: f32) -> f32 {
        let u = width.max(0.6);
        match self {
            Self::Solid => 0.,
            Self::Dashed => 2.5 * u,
            Self::ShortDash | Self::DashDot => 2. * u,
            Self::Dotted => 3. * u,
            Self::Wave => 14. * u,
            Self::Zigzag | Self::CrossTicks => 8. * u,
        }
    }
    pub fn default_amplitude(self, width: f32) -> f32 {
        let u = width.max(0.6);
        match self {
            // A quarter-period rise of 2 widths gives Zigzag 90° peaks.
            Self::Zigzag | Self::CrossTicks => 2. * u,
            Self::Wave => 1.2 * u,
            _ => 0.,
        }
    }
    /// Standard PDF fallback for readers that regenerate an annotation's appearance.
    pub fn dash_array(self, width: f32) -> Option<Vec<f32>> {
        self.dash_array_with_spacing(width, None)
    }
    pub fn dash_array_with_spacing(self, width: f32, spacing: Option<f32>) -> Option<Vec<f32>> {
        let u = width.max(0.6);
        let gap = spacing.unwrap_or_else(|| self.default_spacing(width));
        match self {
            Self::Dashed => Some(vec![4. * u, gap]),
            Self::ShortDash => Some(vec![1.75 * u, gap]),
            Self::Dotted => Some(vec![0., gap]),
            Self::DashDot => Some(vec![4. * u, gap, 0., gap]),
            _ => None,
        }
    }
}

/// Continue the pattern across vertices instead of restarting at each segment.
/// Geometry is expressed in page points, so zoom and export have identical spacing.
pub fn path(points: Vec<Point2>, closed: bool, width: f32, style: StrokeStyle) -> Vec<Primitive> {
    path_with_options(points, closed, width, style, None, None)
}

pub fn path_with_options(
    points: Vec<Point2>,
    closed: bool,
    width: f32,
    style: StrokeStyle,
    spacing: Option<f32>,
    amplitude: Option<f32>,
) -> Vec<Primitive> {
    path_with_joins(points, closed, width, style, spacing, amplitude, [0.; 2])
}

/// Positive landing lengths reserve space at symbols on line shafts. A zero
/// landing keeps the original pattern at a free endpoint or an inline gap.
pub(crate) fn path_with_joins(
    points: Vec<Point2>,
    closed: bool,
    width: f32,
    style: StrokeStyle,
    spacing: Option<f32>,
    amplitude: Option<f32>,
    [lead, tail]: [f32; 2],
) -> Vec<Primitive> {
    if style == StrokeStyle::Solid || points.len() < 2 {
        return vec![Primitive::Path {
            points,
            closed,
            fill: false,
        }];
    }
    let mut p = Vec::with_capacity(points.len() + usize::from(closed));
    for point in points {
        if p.last()
            .is_none_or(|last: &Point2| distance(*last, point) > 0.0001)
        {
            p.push(point);
        }
    }
    if closed && p.len() > 1 && distance(p[0], *p.last().unwrap()) > 0.0001 {
        p.push(p[0]);
    }
    if p.len() < 2 {
        return vec![];
    }
    let mut lengths = vec![0.];
    for pair in p.windows(2) {
        lengths.push(lengths.last().unwrap() + distance(pair[0], pair[1]));
    }
    let total = *lengths.last().unwrap();
    if !total.is_finite() || total < 0.0001 {
        return vec![];
    }
    let sample = |d: f32| {
        // A final tiny segment can disappear when accumulated into a long
        // f32 path. Return the exact end instead of dividing by a zero length.
        if d >= total {
            return (p.len() - 2, 1., p[p.len() - 1]);
        }
        let i = lengths
            .partition_point(|v| *v <= d)
            .saturating_sub(1)
            .min(p.len() - 2);
        let t = ((d - lengths[i]) / (lengths[i + 1] - lengths[i])).clamp(0., 1.);
        (
            i,
            t,
            [
                p[i][0] + (p[i + 1][0] - p[i][0]) * t,
                p[i][1] + (p[i + 1][1] - p[i][1]) * t,
            ],
        )
    };
    // Bound generated geometry even for unusually long paths with very thin strokes.
    const MAX_REPEATS: usize = 6000;
    let u = width.max(0.6).max(total / 12_000.);
    let gap = spacing
        .unwrap_or_else(|| style.default_spacing(u))
        .max(total / MAX_REPEATS as f32);
    let amplitude = amplitude.unwrap_or_else(|| style.default_amplitude(width));
    let span = total - lead - tail;
    let mut result = vec![];
    if style == StrokeStyle::CrossTicks {
        // Center ticks as a group so an open line never ends on a partial
        // tick. At vertices use the tangent through both adjacent segments.
        let count = if span > 0. {
            (span / gap).floor().clamp(1., MAX_REPEATS as f32) as usize
        } else {
            0
        };
        let first = lead + (span - (count as f32 - 1.) * gap) / 2.;
        let reach = (width * 0.5).max(0.01).min(gap * 0.25);
        for index in 0..count {
            let d = first + index as f32 * gap;
            let q = sample(d).2;
            let a = sample((d - reach).max(0.)).2;
            let b = sample((d + reach).min(total)).2;
            let len = distance(a, b);
            if len > 0.0001 {
                let dx = (a[1] - b[1]) / len * amplitude;
                let dy = (b[0] - a[0]) / len * amplitude;
                result.push(Primitive::Path {
                    points: vec![[q[0] - dx, q[1] - dy], [q[0] + dx, q[1] + dy]],
                    closed: false,
                    fill: false,
                });
            }
        }
        result.insert(
            0,
            Primitive::Path {
                points: p,
                closed,
                fill: false,
            },
        );
        return result;
    }
    if matches!(style, StrokeStyle::Wave | StrokeStyle::Zigzag) {
        // Don't squeeze a whole cycle into the tiny sliver between two heads.
        if (lead > 0. || tail > 0.) && span <= 2. * width.max(0.6) {
            return vec![Primitive::Path {
                points: p,
                closed,
                fill: false,
            }];
        }
        let normal = |a: Point2, b: Point2| {
            let len = distance(a, b);
            [-(b[1] - a[1]) / len, (b[0] - a[0]) / len]
        };
        let normals: Vec<_> = (0..p.len())
            .map(|i| {
                let before = if i == 0 {
                    if closed { p[p.len() - 2] } else { p[0] }
                } else {
                    p[i - 1]
                };
                let after = if i == p.len() - 1 {
                    if closed { p[1] } else { p[i] }
                } else {
                    p[i + 1]
                };
                if distance(before, p[i]) < 0.0001 {
                    return normal(p[i], after);
                }
                if distance(p[i], after) < 0.0001 {
                    return normal(before, p[i]);
                }
                let a = normal(before, p[i]);
                let b = normal(p[i], after);
                let len = (a[0] + b[0]).hypot(a[1] + b[1]);
                if len < 0.0001 {
                    b
                } else {
                    [(a[0] + b[0]) / len, (a[1] + b[1]) / len]
                }
            })
            .collect();
        // Whole waves meet cleanly at the endpoints and at a closed path's seam.
        let steps_per_cycle = if style == StrokeStyle::Zigzag { 4 } else { 16 };
        let cycles = (span / gap)
            .round()
            .clamp(1., (24_000 / steps_per_cycle) as f32);
        let steps = cycles as usize * steps_per_cycle;
        let mut distances = lengths.clone();
        if lead > 0. {
            distances.push(lead);
        }
        if tail > 0. {
            distances.push(total - tail);
        }
        distances.extend((1..steps).map(|i| lead + span * (i as f32 / steps as f32)));
        distances.sort_unstable_by(f32::total_cmp);
        distances.dedup_by(|a, b| (*a - *b).abs() < 0.0001);
        // The last interior sample can be closer than the dedup threshold.
        *distances.last_mut().unwrap() = total;
        let points = distances
            .into_iter()
            .map(|d| {
                let (i, t, q) = sample(d);
                let phase = (d - lead) / span * cycles;
                let offset = if d <= lead || d >= total - tail {
                    0.
                } else if style == StrokeStyle::Zigzag {
                    // Triangular wave with exact corners at the quarter periods.
                    1. - 4. * ((phase + 0.25).fract() - 0.5).abs()
                } else {
                    // Ease the first and last quarter-waves into their
                    // straight landings without flattening subsequent peaks.
                    let mut wave = (phase * std::f32::consts::TAU).sin();
                    if lead > 0. && phase < 0.25 || tail > 0. && cycles - phase < 0.25 {
                        wave *= wave.abs();
                    }
                    wave
                } * amplitude;
                [
                    q[0] + (normals[i][0] * (1. - t) + normals[i + 1][0] * t) * offset,
                    q[1] + (normals[i][1] * (1. - t) + normals[i + 1][1] * t) * offset,
                ]
            })
            .collect();
        result.push(Primitive::Path {
            points,
            closed,
            fill: false,
        });
        return result;
    }
    let dash = match style {
        StrokeStyle::Dotted => 0.,
        StrokeStyle::ShortDash => 1.75 * u,
        _ => 4. * u,
    };
    let cycle = match style {
        StrokeStyle::Dotted => gap,
        StrokeStyle::DashDot => dash + 2. * gap,
        _ => dash + gap,
    };
    // A fixed pitch can leave the final marker floating over a gap. Fit an
    // integral number of repeats while preserving dash length and both tips.
    let room = total - dash;
    let (count, pitch) = if tail > 0. {
        let intervals = (room / cycle).round().max(1.);
        if room <= dash * intervals {
            return vec![Primitive::Path {
                points: p,
                closed,
                fill: false,
            }];
        }
        (intervals as usize + 1, room / intervals)
    } else {
        (MAX_REPEATS + 1, cycle)
    };
    let mut start = 0.;
    for i in 0..count {
        let at_head = tail > 0. && i + 1 == count;
        if at_head {
            start = room;
        } else if start >= total {
            break;
        }
        if style == StrokeStyle::Dotted {
            result.push(Primitive::Dot {
                center: sample(start).2,
            });
        } else {
            let end = if at_head {
                total
            } else {
                (start + dash).min(total)
            };
            let mut points = vec![sample(start).2];
            let first = lengths.partition_point(|v| *v <= start);
            let last = lengths.partition_point(|v| *v < end);
            points.extend_from_slice(&p[first..last]);
            points.push(sample(end).2);
            result.push(Primitive::Path {
                points,
                closed: false,
                fill: false,
            });
            let dot = if tail > 0. {
                start + (pitch + dash) * 0.5
            } else {
                start + dash + gap
            };
            if style == StrokeStyle::DashDot && !at_head && dot < total {
                result.push(Primitive::Dot {
                    center: sample(dot).2,
                });
            }
        }
        start += pitch;
    }
    result
}
fn distance(a: Point2, b: Point2) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Join silhouettes built from adjacent polygons (for example, the library's rings)
/// before stroking. Shared construction edges must never appear as drawing borders.
pub fn outlines(polygons: &[Vec<Point2>]) -> Vec<Vec<Point2>> {
    use std::collections::BTreeMap;
    let key = |p: Point2| {
        [
            (p[0] * 100_000.).round() as i64,
            (p[1] * 100_000.).round() as i64,
        ]
    };
    let mut edges = BTreeMap::new();
    for polygon in polygons {
        for i in 0..polygon.len() {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            let (ka, kb) = (key(a), key(b));
            if ka == kb {
                continue;
            }
            let edge = if ka < kb { (ka, kb) } else { (kb, ka) };
            if edges.remove(&edge).is_none() {
                edges.insert(edge, (a, b));
            }
        }
    }
    let mut neighbors: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for &(a, b) in edges.values() {
        neighbors.entry(key(a)).or_default().push(b);
        neighbors.entry(key(b)).or_default().push(a);
    }
    let mut paths = vec![];
    while let Some((_, (a, b))) = edges.pop_first() {
        let mut path = vec![a, b];
        let mut current = b;
        while key(current) != key(a) {
            let mut next = None;
            if let Some(options) = neighbors.get_mut(&key(current)) {
                while let Some(p) = options.pop() {
                    let (ka, kb) = (key(current), key(p));
                    let edge = if ka < kb { (ka, kb) } else { (kb, ka) };
                    if edges.remove(&edge).is_some() {
                        next = Some(p);
                        break;
                    }
                }
            }
            let Some(p) = next else {
                break;
            };
            path.push(p);
            current = p;
        }
        paths.push(path);
    }
    paths
}
