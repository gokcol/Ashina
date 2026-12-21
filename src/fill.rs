//! Vector fills shared by the canvas and saved PDF appearances.
use crate::annotations::Point2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FillPattern {
    #[default]
    Solid,
    Diagonal,
    Crosshatch,
    Horizontal,
    Dots,
    Gradient,
}

impl FillPattern {
    pub const ALL: [Self; 6] = [
        Self::Solid,
        Self::Diagonal,
        Self::Crosshatch,
        Self::Horizontal,
        Self::Dots,
        Self::Gradient,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Diagonal => "Diagonal",
            Self::Crosshatch => "Crosshatch",
            Self::Horizontal => "Horizontal",
            Self::Dots => "Dots",
            Self::Gradient => "Gradient",
        }
    }

    pub fn has_spacing(self) -> bool {
        matches!(
            self,
            Self::Diagonal | Self::Crosshatch | Self::Horizontal | Self::Dots
        )
    }
}

pub const SPACING: std::ops::RangeInclusive<f32> = 2.0..=96.0;

/// None in a saved style uses the original stroke-dependent spacing.
pub fn auto_spacing(width: f32) -> f32 {
    (width * 3.0).max(6.0)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradientStop {
    /// Percentage of the axis, measured from the start color.
    pub percent: u8,
    pub color: [f32; 3],
}

impl GradientStop {
    pub fn offset(self) -> f32 {
        f32::from(self.percent) / 100.
    }
}

/// The start color is the shape's regular fill. Angles run clockwise in page
/// coordinates, before the object's own rotation and reflection.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Gradient {
    pub end: [f32; 3],
    pub angle: f32,
    /// Zero, one or two interior colors. Two-color drawings keep their old JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<GradientStop>,
}

impl Gradient {
    pub const MAX_INTERMEDIATE_STOPS: usize = 2;

    pub fn for_start(start: [f32; 3]) -> Self {
        let [r, g, b] = start;
        let end = if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.78 {
            [0.12, 0.32, 0.68]
        } else {
            [1.; 3]
        };
        Self {
            end,
            ..Self::default()
        }
    }

    pub(crate) fn valid(&self) -> bool {
        let rgb = |color: &[f32; 3]| color.iter().all(|c| (0.0..=1.0).contains(c));
        rgb(&self.end)
            && (0.0..=360.0).contains(&self.angle)
            && self.stops.len() <= Self::MAX_INTERMEDIATE_STOPS
            && self
                .stops
                .iter()
                .all(|s| (1..100).contains(&s.percent) && rgb(&s.color))
            && self.stops.windows(2).all(|s| s[0].percent < s[1].percent)
    }

    pub fn ramp(&self, start: [f32; 3]) -> impl Iterator<Item = GradientStop> {
        std::iter::once(GradientStop {
            percent: 0,
            color: start,
        })
        .chain(self.stops.iter().copied())
        .chain(std::iter::once(GradientStop {
            percent: 100,
            color: self.end,
        }))
    }

    pub fn sample(&self, start: [f32; 3], offset: f32) -> [f32; 3] {
        let mut previous = GradientStop {
            percent: 0,
            color: start,
        };
        for stop in self.ramp(start).skip(1) {
            if offset <= stop.offset() {
                let t = ((offset - previous.offset()) / (stop.offset() - previous.offset()))
                    .clamp(0., 1.);
                return std::array::from_fn(|i| previous.color[i] * (1. - t) + stop.color[i] * t);
            }
            previous = stop;
        }
        self.end
    }

    pub fn reverse(&mut self, start: &mut [f32; 3]) {
        std::mem::swap(start, &mut self.end);
        self.stops.reverse();
        for stop in &mut self.stops {
            stop.percent = 100 - stop.percent;
        }
    }

    /// Sample the ramp before insertion so the drawing stays unchanged until
    /// the new color is edited. The endpoints are always present.
    pub fn insert_stop(&mut self, start: [f32; 3], percent: u8) -> Option<usize> {
        if self.stops.len() >= Self::MAX_INTERMEDIATE_STOPS || !(1..100).contains(&percent) {
            return None;
        }
        let index = self
            .stops
            .binary_search_by_key(&percent, |s| s.percent)
            .err()?;
        let color = self.sample(start, f32::from(percent) / 100.);
        self.stops.insert(index, GradientStop { percent, color });
        Some(index)
    }

    pub fn set_color_count(&mut self, start: [f32; 3], count: usize) {
        let interior = count.saturating_sub(2).min(Self::MAX_INTERMEDIATE_STOPS);
        self.stops.truncate(interior);
        let positions: &[u8] = match (self.stops.as_slice(), interior) {
            ([], 1) => &[50],
            ([], 2) => &[33, 67],
            ([s], 2) if s.percent <= 50 => &[(s.percent + 100) / 2],
            ([s], 2) => &[s.percent / 2],
            _ => return,
        };
        for &percent in positions {
            self.insert_stop(start, percent);
        }
    }

    /// Project the actual silhouette, so even slanted edges and callout
    /// bodies reach both colors. The leader and stroke don't extend the ramp.
    pub fn axis(self, points: &[Point2], start: [f32; 3]) -> Option<GradientAxis> {
        let &origin = points.first()?;
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let mut min = 0_f32;
        let mut max = 0_f32;
        for p in points {
            let t = (p[0] - origin[0]) * cos + (p[1] - origin[1]) * sin;
            min = min.min(t);
            max = max.max(t);
        }
        if !self.valid() || !(max - min).is_finite() || max - min < 0.0001 {
            return None;
        }
        let at = |t: f32| [origin[0] + cos * t, origin[1] + sin * t];
        Some(GradientAxis {
            from: at(min),
            to: at(max),
            start,
            gradient: self,
        })
    }
}

pub struct GradientAxis {
    pub from: Point2,
    pub to: Point2,
    pub start: [f32; 3],
    pub gradient: Gradient,
}

impl GradientAxis {
    fn offset(&self, p: Point2) -> f32 {
        let dx = self.to[0] - self.from[0];
        let dy = self.to[1] - self.from[1];
        let dot = (p[0] - self.from[0]) * dx + (p[1] - self.from[1]) * dy;
        (dot / (dx * dx + dy * dy).max(f32::MIN_POSITIVE)).clamp(0., 1.)
    }

    pub fn color_at(&self, p: Point2) -> [f32; 3] {
        self.gradient.sample(self.start, self.offset(p))
    }

    /// A triangle's vertex colors interpolate linearly. Split only triangles
    /// crossing a stop, so even a stop inside a large flat face is visible.
    pub fn triangles(&self, points: &[Point2]) -> Vec<[Point2; 3]> {
        let mut triangles = crate::annotations::triangulate(points);
        for stop in &self.gradient.stops {
            let boundary = stop.offset();
            let mut next = Vec::with_capacity(triangles.len());
            for triangle in triangles {
                let offsets = triangle.map(|p| self.offset(p));
                if offsets.iter().all(|&t| t <= boundary) || offsets.iter().all(|&t| t >= boundary)
                {
                    next.push(triangle);
                    continue;
                }
                for sign in [-1., 1.] {
                    let polygon = clip(&triangle, |p| sign * (self.offset(p) - boundary));
                    for i in 2..polygon.len() {
                        next.push([polygon[0], polygon[i - 1], polygon[i]]);
                    }
                }
            }
            triangles = next;
        }
        triangles
    }
}

/// Return closed, filled polygons clipped to the shape. No texture resolution or
/// PDF-viewer-specific pattern implementation is involved. Triangular clipping
/// also handles concave polygons without drawing through their empty corners.
pub fn paths(outline: &[Point2], pattern: FillPattern, width: f32) -> Vec<Vec<Point2>> {
    paths_with_spacing(outline, pattern, width, None)
}

pub fn paths_with_spacing(
    outline: &[Point2],
    pattern: FillPattern,
    width: f32,
    spacing: Option<f32>,
) -> Vec<Vec<Point2>> {
    if outline.len() < 3 || outline.iter().flatten().any(|v| !v.is_finite()) {
        return vec![];
    }
    if !pattern.has_spacing() {
        return vec![outline.to_vec()];
    }
    let bounds = crate::annotations::bounds(outline);
    if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return vec![];
    }
    let spacing = spacing.filter(|s| SPACING.contains(s));
    let pitch = spacing.unwrap_or_else(|| auto_spacing(width));
    // Anchor to the object. If the user chooses a pitch larger than the shape,
    // center the sparse pattern instead of letting the last line or dot vanish.
    // Keep automatic placement unchanged for previously saved drawings.
    let mut origin = [bounds[0], bounds[1]];
    if spacing.is_some() {
        let w = bounds[2] - bounds[0];
        let h = bounds[3] - bounds[1];
        match pattern {
            FillPattern::Horizontal | FillPattern::Dots => {
                if pattern == FillPattern::Dots && w < pitch {
                    origin[0] += (w - pitch) / 2.;
                }
                if h < pitch {
                    origin[1] += (h - pitch) / 2.;
                }
            }
            FillPattern::Diagonal | FillPattern::Crosshatch if w.max(h) < pitch => {
                // Both 45° projections cross the center at half a pitch.
                origin[0] += w / 2. - pitch * std::f32::consts::FRAC_1_SQRT_2;
                origin[1] += h / 2.;
            }
            _ => {}
        }
    }
    let local: Vec<_> = outline
        .iter()
        .map(|p| [p[0] - origin[0], p[1] - origin[1]])
        .collect();
    let triangles = crate::annotations::triangulate(&local);
    let ink = (width * 0.35).clamp(0.45, 1.5);
    let mut result = match pattern {
        FillPattern::Solid | FillPattern::Gradient => unreachable!(),
        FillPattern::Horizontal => stripes(&triangles, [0., 1.], pitch, ink),
        FillPattern::Diagonal => {
            stripes(&triangles, [std::f32::consts::FRAC_1_SQRT_2; 2], pitch, ink)
        }
        FillPattern::Crosshatch => {
            let mut paths = stripes(&triangles, [std::f32::consts::FRAC_1_SQRT_2; 2], pitch, ink);
            paths.extend(stripes(
                &triangles,
                [
                    std::f32::consts::FRAC_1_SQRT_2,
                    -std::f32::consts::FRAC_1_SQRT_2,
                ],
                pitch,
                ink,
            ));
            paths
        }
        FillPattern::Dots => dots(
            &triangles,
            pitch,
            (width * 0.45).clamp(0.6, 1.6).min(pitch * 0.44),
        ),
    };
    for path in &mut result {
        for p in path {
            p[0] += origin[0];
            p[1] += origin[1];
        }
    }
    result
}

fn stripes(triangles: &[[Point2; 3]], normal: Point2, pitch: f32, ink: f32) -> Vec<Vec<Point2>> {
    let projection = |p: Point2| p[0] * normal[0] + p[1] * normal[1];
    let ranges: Vec<_> = triangles
        .iter()
        .map(|t| {
            t.iter()
                .map(|p| projection(*p))
                .fold([f32::INFINITY, f32::NEG_INFINITY], |r, p| {
                    [r[0].min(p), r[1].max(p)]
                })
        })
        .collect();
    // Keep generated geometry bounded for very large or intricate polygons.
    let span: f32 = ranges.iter().map(|r| r[1] - r[0]).sum();
    let pitch = pitch.max(span / 5000.0);
    let mut result = vec![];
    for (triangle, range) in triangles.iter().zip(ranges) {
        let first = ((range[0] - ink) / pitch - 0.5).ceil() as i32;
        let last = ((range[1] + ink) / pitch - 0.5).floor() as i32;
        for i in first..=last {
            let center = (i as f32 + 0.5) * pitch;
            let clipped = clip(triangle, |p| projection(p) - center + ink / 2.0);
            let clipped = clip(&clipped, |p| center + ink / 2.0 - projection(p));
            if area(&clipped).abs() > 0.00001 {
                result.push(clipped);
            }
        }
    }
    result
}

fn dots(triangles: &[[Point2; 3]], mut pitch: f32, radius: f32) -> Vec<Vec<Point2>> {
    let bounds: Vec<_> = triangles
        .iter()
        .map(|t| crate::annotations::bounds(t))
        .collect();
    let range = |r: [f32; 4], pitch: f32| {
        [
            ((r[0] - radius) / pitch - 0.5).ceil() as i32,
            ((r[1] - radius) / pitch - 0.5).ceil() as i32,
            ((r[2] + radius) / pitch - 0.5).floor() as i32,
            ((r[3] + radius) / pitch - 0.5).floor() as i32,
        ]
    };
    for _ in 0..12 {
        let candidates: f32 = bounds
            .iter()
            .map(|r| {
                let r = range(*r, pitch);
                (r[2] - r[0] + 1).max(0) as f32 * (r[3] - r[1] + 1).max(0) as f32
            })
            .sum();
        if candidates <= 10000.0 {
            break;
        }
        pitch *= (candidates / 9000.0).sqrt().max(1.05);
    }
    // Reuse the same twelve offsets and clipping buffers across the grid.
    // Only fragments that survive all three edges need owned storage.
    let offsets: [Point2; 12] = std::array::from_fn(|i| {
        let angle = i as f32 / 12.0 * std::f32::consts::TAU;
        [angle.cos() * radius, angle.sin() * radius]
    });
    let mut circle = Vec::with_capacity(15);
    let mut scratch = Vec::with_capacity(15);
    let mut result = vec![];
    for (triangle, bounds) in triangles.iter().zip(bounds) {
        let r = range(bounds, pitch);
        let sign = cross(triangle[0], triangle[1], triangle[2]).signum();
        for y in r[1]..=r[3] {
            for x in r[0]..=r[2] {
                let center = [(x as f32 + 0.5) * pitch, (y as f32 + 0.5) * pitch];
                circle.clear();
                circle.extend(offsets.map(|d| [center[0] + d[0], center[1] + d[1]]));
                for i in 0..3 {
                    clip_into(&circle, &mut scratch, |p| {
                        cross(triangle[i], triangle[(i + 1) % 3], p) * sign
                    });
                    std::mem::swap(&mut circle, &mut scratch);
                    if circle.len() < 3 {
                        break;
                    }
                }
                if area(&circle).abs() > 0.00001 {
                    result.push(circle.clone());
                }
            }
        }
    }
    result
}

fn cross(a: Point2, b: Point2, c: Point2) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn area(points: &[Point2]) -> f32 {
    if points.len() < 3 {
        return 0.;
    }
    points[1..]
        .windows(2)
        .map(|p| cross(points[0], p[0], p[1]))
        .sum::<f32>()
        / 2.0
}

/// Clip a convex subject to the positive half-plane of a linear distance.
fn clip(points: &[Point2], distance: impl Fn(Point2) -> f32) -> Vec<Point2> {
    let mut result = Vec::with_capacity(points.len() + 1);
    clip_into(points, &mut result, distance);
    result
}

fn clip_into(points: &[Point2], result: &mut Vec<Point2>, distance: impl Fn(Point2) -> f32) {
    result.clear();
    if points.len() < 3 {
        return;
    }
    let mut previous = *points.last().unwrap();
    let mut previous_d = distance(previous);
    for &p in points {
        let d = distance(p);
        if (d >= 0.) != (previous_d >= 0.) {
            let t = previous_d / (previous_d - d);
            result.push([
                previous[0] + (p[0] - previous[0]) * t,
                previous[1] + (p[1] - previous[1]) * t,
            ]);
        }
        if d >= 0. {
            result.push(p);
        }
        previous = p;
        previous_d = d;
    }
    result.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.00001 && (a[1] - b[1]).abs() < 0.00001);
    if result.len() > 1
        && (result[0][0] - result.last().unwrap()[0]).abs() < 0.00001
        && (result[0][1] - result.last().unwrap()[1]).abs() < 0.00001
    {
        result.pop();
    }
}
