//! Editable captions and measurements. The scale lives on each annotation, so
//! recalibrating a drawing never changes measurements elsewhere in a PDF.
use super::{Annotation, Box2, Point2, Primitive, line_center_path};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

mod curved;

/// Only the underlying route bends a caption. A wavy or dashed stroke on a
/// straight line still has a straight baseline.
pub fn is_curved(a: &Annotation) -> bool {
    use super::connector::{Routing, routing};
    match routing(a) {
        Routing::Curve | Routing::SCurve | Routing::Bezier => true,
        Routing::Elbow | Routing::Stepped | Routing::Segments => {
            a.object.connector.as_ref().is_some_and(|c| c.radius > 0.)
        }
        Routing::Straight => false,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    Above,
    #[default]
    Inline,
    Below,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    /// Existing PDFs have upright labels, even after rotating the line.
    #[default]
    Horizontal,
    FollowLine,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Mm,
    Cm,
    M,
    In,
    Ft,
    Pt,
}

impl Unit {
    pub const ALL: [Self; 6] = [Self::Mm, Self::Cm, Self::M, Self::In, Self::Ft, Self::Pt];

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::In => "in",
            Self::Ft => "ft",
            Self::Pt => "pt",
        }
    }

    fn convert_points(self, length: f64) -> f64 {
        length / 72.
            * match self {
                Self::Mm => 25.4,
                Self::Cm => 2.54,
                Self::M => 0.0254,
                Self::In => 1.,
                Self::Ft => 1. / 12.,
                Self::Pt => 72.,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineLabel {
    pub text: String,
    pub position: Position,
    pub orientation: Orientation,
    /// Custom clockwise angle in displayed page coordinates.
    pub rotation: f32,
    /// Fraction of the route length, measured from its start.
    pub along: f32,
    pub size: f32,
    pub length: bool,
    pub angle: bool,
    pub unit: Unit,
    /// Real length / printed length, independent of the displayed unit.
    pub scale: f64,
}

impl Default for LineLabel {
    fn default() -> Self {
        Self {
            text: String::new(),
            position: Position::Inline,
            orientation: Orientation::Horizontal,
            rotation: 0.,
            along: 0.5,
            size: 11.,
            length: false,
            angle: false,
            unit: Unit::default(),
            scale: 1.,
        }
    }
}

impl LineLabel {
    pub const MAX_CHARS: usize = 120;

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.text.chars().count() <= Self::MAX_CHARS
                && !self.text.chars().any(char::is_control),
            "Use one line of up to 120 characters"
        );
        ensure!((6.0..=48.).contains(&self.size), "Invalid label size");
        ensure!(
            (-180.0..=180.).contains(&self.rotation),
            "Invalid label rotation"
        );
        ensure!((0.0..=1.).contains(&self.along), "Invalid label position");
        ensure!(
            (1e-12..=1e12).contains(&self.scale),
            "Invalid measurement scale"
        );
        Ok(())
    }

    pub fn visible(&self) -> bool {
        self.length || self.angle || !self.text.trim().is_empty()
    }

    /// A known distance along the entire (possibly routed) line.
    pub fn calibration(&self, points: f64, actual: f64) -> Option<f64> {
        let scale = actual / self.unit.convert_points(points);
        (points > 0. && (1e-12..=1e12).contains(&scale)).then_some(scale)
    }

    fn format(&self, metrics: Metrics) -> String {
        let mut parts = Vec::with_capacity(3);
        if !self.text.trim().is_empty() {
            parts.push(self.text.trim().to_owned());
        }
        if self.length {
            let value = self.unit.convert_points(metrics.points) * self.scale;
            let digits = if value >= 1. { 2 } else { 4 };
            let formatted = if value > 0. && value < 0.0001 {
                format!("{value:.2e}")
            } else {
                number(value, digits)
            };
            parts.push(format!("{formatted} {}", self.unit.symbol()));
        }
        if self.angle {
            parts.push(format!("{}°", number(metrics.angle, 1)));
        }
        parts.join(" · ")
    }
}

fn number(value: f64, digits: usize) -> String {
    format!("{value:.digits$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    /// Route length in displayed page points, before trimming arrowheads.
    pub points: f64,
    /// End-to-end direction, counterclockwise from the right.
    pub angle: f64,
}

impl Metrics {
    pub fn of(a: &Annotation) -> Option<Self> {
        Self::along(a, &line_center_path(a)?)
    }

    fn along(a: &Annotation, path: &[Point2]) -> Option<Self> {
        let points = path.windows(2).map(|s| distance(s[0], s[1])).sum();
        let [x, y] = a.rotated(*path.first()?);
        let [u, v] = a.rotated(*path.last()?);
        let angle = (f64::from(y - v).atan2(f64::from(u - x)).to_degrees() * 10.)
            .round()
            .rem_euclid(3600.)
            / 10.;
        Some(Self {
            points,
            angle: angle.abs(),
        })
    }
}

fn distance(p: Point2, q: Point2) -> f64 {
    f64::from(q[0] - p[0]).hypot(f64::from(q[1] - p[1]))
}

pub(super) fn caption(a: &Annotation) -> Option<String> {
    let label = a.object.line_label.as_deref().filter(|l| l.visible())?;
    Some(label.format(Metrics::of(a)?))
}

// Resolve the same face as the plain annotation appearance, once. In
// particular, narrow digits and wide captions should leave different gaps.
fn advance(text: &str, size: f32) -> f32 {
    static FONT: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    let font = FONT.get_or_init(|| {
        static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();
        let bytes = BYTES.get_or_init(|| std::fs::read(crate::document::default_font().ok()?).ok());
        ttf_parser::Face::parse(bytes.as_deref()?, 0).ok()
    });
    let ems: f32 = text
        .chars()
        .map(|ch| {
            font.as_ref()
                .and_then(|f| {
                    Some(f.glyph_hor_advance(f.glyph_index(ch)?)? as f32 / f.units_per_em() as f32)
                })
                .unwrap_or(1.)
        })
        .sum();
    ems * size
}

/// Nearest centerline point, measured along the full path. Keep marker
/// trimming, dash breaks and label gaps out of the drag calculation.
pub fn project_fraction(a: &Annotation, point: Point2) -> Option<f32> {
    projection(a, point, false)
}

/// Let a drag that starts on overhanging text follow the endpoint tangent.
/// Only the closest segment can extend, so a distant bend cannot steal a hit.
pub fn project_drag_fraction(a: &Annotation, point: Point2) -> Option<f32> {
    projection(a, point, true)
}

fn projection(a: &Annotation, point: Point2, extend: bool) -> Option<f32> {
    let path = line_center_path(a)?;
    let (nearest, length) = nearest_along(&path, a.untransformed(point), extend)?;
    Some((nearest / length) as f32)
}

fn nearest_along(path: &[Point2], point: Point2, extend: bool) -> Option<(f64, f64)> {
    let mut traversed = 0.;
    let mut nearest = 0.;
    let mut best = f64::INFINITY;
    for (i, segment) in path.windows(2).enumerate() {
        let (p, q) = (segment[0], segment[1]);
        let len = distance(p, q);
        if len <= 1e-6 {
            continue;
        }
        let dot = f64::from(point[0] - p[0]) * f64::from(q[0] - p[0])
            + f64::from(point[1] - p[1]) * f64::from(q[1] - p[1]);
        let t = dot / (len * len);
        let clipped = t.clamp(0., 1.);
        let d = distance(point, lerp(p, q, clipped as f32));
        if d < best {
            best = d;
            let beyond = extend && ((traversed == 0. && t < 0.) || (i + 2 == path.len() && t > 1.));
            let fraction = if beyond { t } else { clipped };
            nearest = traversed + fraction * len;
        }
        traversed += len;
    }
    best.is_finite().then_some((nearest, traversed))
}

#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// Unrotated text box in displayed page points.
    pub rect: Box2,
    /// Clockwise degrees about the center of rect, independent of object rotation.
    pub rotation: f32,
    /// Effective centerline point before the above/below offset.
    pub anchor: Point2,
}

/// Test the rotated caption itself, excluding the empty corners of its outer bounds.
pub fn hit(rect: Box2, rotation: f32, point: Point2, tolerance: f32) -> bool {
    let p = super::rotate(point, rect, -rotation);
    (0..2).all(|i| p[i] >= rect[i] - tolerance && p[i] <= rect[i + 2] + tolerance)
}

/// Use the same placement for canvas interaction and the saved appearance.
pub fn placement(a: &Annotation) -> Option<Placement> {
    Some(layout(a)?.placement)
}

/// Grab anywhere along a curved caption, including the spaces between words.
/// The effective anchor stays at the middle of the complete label.
pub fn placement_at(a: &Annotation, point: Point2) -> Option<Placement> {
    let layout = layout(a)?;
    let p = layout.placement;
    let inside = match &layout.curve {
        Some(parts) => parts
            .iter()
            .any(|part| hit(part.rect, part.rotation, point, 0.)),
        None => hit(p.rect, p.rotation, point, 0.),
    };
    inside.then_some(p)
}

struct Layout {
    placement: Placement,
    text: String,
    size: f32,
    inline_gap: Option<f32>,
    curve: Option<Vec<curved::Part>>,
}

struct Frame {
    segment: usize,
    fraction: f32,
    reversed: bool,
    anchor: Point2,
    /// Unit vector pointing right (or up for vertical lines) in page space.
    tangent: Point2,
    rotation: f32,
    /// Projection of the tangent onto the two text axes, ignoring signs.
    alignment: Point2,
}

fn direction(a: Point2, b: Point2) -> Option<Point2> {
    let length = distance(a, b) as f32;
    (length > 1e-6).then(|| [(b[0] - a[0]) / length, (b[1] - a[1]) / length])
}

/// Blend neighboring directions on a sampled curve so the baseline turns
/// continuously as the label moves. Preserve hard corners at elbow joints.
fn tangent(path: &[Point2], i: usize, t: f32) -> Option<Point2> {
    let current = direction(path[i], path[i + 1])?;
    let adjacent = if t < 0.5 {
        i.checked_sub(1)
    } else {
        Some(i + 1)
    };
    if let Some(j) = adjacent
        && let Some(&end) = path.get(j + 1)
        && let Some(other) = direction(path[j], end)
        && current[0] * other[0] + current[1] * other[1] > 0.8
    {
        return direction([0., 0.], lerp(current, other, (t - 0.5).abs()));
    }
    Some(current)
}

fn frame(a: &Annotation, label: &LineLabel, path: &[Point2], mut at: f64) -> Option<Frame> {
    for (i, pair) in path.windows(2).enumerate() {
        let len = distance(pair[0], pair[1]);
        if len <= 1e-6 || at > len + 1e-6 {
            at -= len;
            continue;
        }
        let t = (at / len).clamp(0., 1.) as f32;
        let anchor = a.rotated(lerp(pair[0], pair[1], t));
        let [mut x, mut y] = tangent(path, i, t)?;
        if a.flip_x {
            x = -x;
        }
        if a.flip_y {
            y = -y;
        }
        let (sin, cos) = a.rotation.to_radians().sin_cos();
        let (dx, dy) = (x * cos - y * sin, x * sin + y * cos);
        // Both directions of a vertical line read bottom to top.
        let reversed = if dx.abs() < 1e-5 { dy > 0. } else { dx < 0. };
        let [dx, dy] = if dx.abs() < 1e-5 {
            [0., -1.]
        } else if dx < 0. {
            [-dx, -dy]
        } else {
            [dx, dy]
        };
        let rotation = match label.orientation {
            Orientation::Horizontal => 0.,
            Orientation::FollowLine => dy.atan2(dx).to_degrees(),
            Orientation::Custom => label.rotation,
        };
        let (sin, cos) = rotation.to_radians().sin_cos();
        return Some(Frame {
            segment: i,
            fraction: t,
            reversed,
            anchor,
            tangent: [dx, dy],
            rotation,
            alignment: [(dx * cos + dy * sin).abs(), (dy * cos - dx * sin).abs()],
        });
    }
    None
}

fn layout(a: &Annotation) -> Option<Layout> {
    let label = a.object.line_label.as_deref().filter(|l| l.visible())?;
    let path = line_center_path(a)?;
    let metrics = Metrics::along(a, &path)?;
    let text = label.format(metrics);
    let width = advance(&text, label.size);
    let w = width * 1.05 * 0.5 + 4.;
    let h = (1.35 * label.size + 2.) * 0.5;
    let at = metrics.points * f64::from(label.along);
    let mut location = frame(a, label, &path, at)?;
    let mut gap = 2. + a.style.width;
    if a.style.stroke.default_amplitude(a.style.width) > 0. {
        gap += a.style.stroke_amplitude();
    }
    if matches!(a.kind, super::Kind::DoubleLine { .. }) {
        gap += a.style.width;
    }
    let ends = a.line_endings()?;
    let opts = a.style.line_options();
    let radius = |end, size: Option<f32>| {
        if end == super::LineEnd::None {
            0.
        } else {
            size.unwrap_or(ends.size)
        }
    };
    let start = radius(ends.start, opts.start_size);
    let end = radius(ends.end, opts.end_size);
    let follow = label.orientation == Orientation::FollowLine && is_curved(a);
    let arrange = |location: &Frame, offset| {
        if follow {
            curved::arrange(a, &path, location, offset, &text, label.size, width)
        } else {
            None
        }
    };
    let mut curve = None;
    let mut inline = false;
    if label.position == Position::Inline {
        // Clamp to usable shaft length before moving off the line. A routed
        // shaft may return to a head, so also check the actual endpoint tips.
        let [x, y] = location.alignment;
        let extent = ((w + gap) / x).min((h + gap) / y);
        let min = f64::from(extent + (start + 2.).max(4.));
        let max = metrics.points - f64::from(extent + (end + 2.).max(4.));
        if min <= max {
            let adjusted = at.clamp(min, max);
            if adjusted != at {
                location = frame(a, label, &path, adjusted)?;
            }
            curve = arrange(&location, 0.);
            let clear = |tip: Point2, size: f32| {
                let tip = a.rotated(tip);
                if let Some(parts) = &curve {
                    // On a returning bend the far end of the word can touch
                    // a marker even though its midpoint is well clear.
                    return parts.iter().all(|p| p.clears(tip, size + gap));
                }
                let (sin, cos) = location.rotation.to_radians().sin_cos();
                let [x, y] = tip;
                let (x, y) = (x - location.anchor[0], y - location.anchor[1]);
                let du = ((x * cos + y * sin).abs() - w - gap).max(0.);
                let dv = ((y * cos - x * sin).abs() - h - gap).max(0.);
                du.hypot(dv) > size
            };
            inline = clear(path[0], start) && clear(*path.last()?, end);
        }
    }
    let mut center = location.anchor;
    if !inline {
        let [x, y] = location.alignment;
        let [dx, dy] = location.tangent;
        let mut offset = y * w + x * h + gap;
        // Leave the full outline of an oversized marker visible on short
        // lines, or when an offset label is dragged next to an endpoint.
        for (tip, size) in [(path[0], start), (*path.last()?, end)] {
            if size > 0.
                && distance(location.anchor, a.rotated(tip)) < f64::from(x * w + y * h + size)
            {
                offset = offset.max(y * w + x * h + 2. + a.style.width + size * 0.75);
            }
        }
        if label.position == Position::Below {
            offset = -offset;
        }
        center = [center[0] + dy * offset, center[1] - dx * offset];
        curve = arrange(&location, offset);
    }
    Some(Layout {
        placement: Placement {
            rect: [center[0] - w, center[1] - h, center[0] + w, center[1] + h],
            rotation: location.rotation,
            anchor: location.anchor,
        },
        text,
        size: label.size,
        inline_gap: inline.then_some(gap),
        curve,
    })
}

pub(super) fn decorate(a: &Annotation, primitives: &mut Vec<Primitive>) {
    let Some(layout) = layout(a) else { return };
    let Placement { rect, rotation, .. } = layout.placement;
    if let Some(gap) = layout.inline_gap {
        let clear = [rect[0] - gap, rect[1] - gap, rect[2] + gap, rect[3] + gap];
        for primitive in std::mem::take(primitives) {
            match primitive {
                Primitive::Path {
                    points,
                    closed: false,
                    fill: false,
                } => {
                    if layout.curve.is_some() {
                        curved::cut_gap(
                            a,
                            &points,
                            layout.placement.anchor,
                            (rect[2] - rect[0]) * 0.5 + gap,
                            primitives,
                        );
                    } else {
                        cut_gap(a, &points, clear, rotation, primitives);
                    }
                }
                other => primitives.push(other),
            }
        }
    }
    let mut paint = |text, rect, rotation| {
        primitives.push(Primitive::Text {
            text,
            rect,
            size: layout.size,
            centered: true,
            color: None,
            page_rotation: Some(rotation),
        })
    };
    if let Some(parts) = layout.curve {
        for part in parts {
            paint(layout.text[part.range].to_owned(), part.rect, part.rotation);
        }
    } else {
        paint(layout.text, rect, rotation);
    }
}

fn lerp(a: Point2, b: Point2, t: f32) -> Point2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

// Cut a transparent gap rather than masking the document with a white box.
// Preserve each uninterrupted run so bends and line patterns keep continuity.
fn cut_gap(a: &Annotation, path: &[Point2], rect: Box2, rotation: f32, out: &mut Vec<Primitive>) {
    let Some(&start) = path.first() else {
        return;
    };
    let mut run = vec![start];
    let flush = |run: &mut Vec<Point2>, out: &mut Vec<Primitive>| {
        if run.len() >= 2 {
            out.push(Primitive::Path {
                points: std::mem::take(run),
                closed: false,
                fill: false,
            });
        } else {
            run.clear();
        }
    };
    // Clip in the text's local axes but keep all output vertices in the
    // annotation's original frame. No unrotation of cut points is needed.
    let local = |p| super::rotate(a.rotated(p), rect, -rotation);
    let mut previous = local(start);
    for s in path.windows(2) {
        let v = local(s[1]);
        let u = std::mem::replace(&mut previous, v);
        let (mut enter, mut exit) = (0f32, 1f32);
        for axis in 0..2 {
            let delta = v[axis] - u[axis];
            if delta.abs() < 1e-6 {
                if u[axis] < rect[axis] || u[axis] > rect[axis + 2] {
                    exit = 0.;
                }
            } else {
                let low = (rect[axis] - u[axis]) / delta;
                let high = (rect[axis + 2] - u[axis]) / delta;
                enter = enter.max(low.min(high));
                exit = exit.min(low.max(high));
            }
        }
        if enter < exit {
            if enter > 0. {
                run.push(lerp(s[0], s[1], enter));
            }
            flush(&mut run, out);
            if exit < 1. {
                run.push(lerp(s[0], s[1], exit));
            } else {
                continue;
            }
        } else if run.is_empty() {
            run.push(s[0]);
        }
        run.push(s[1]);
    }
    flush(&mut run, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{self, Kind, Route, Style, connector, rotate};

    fn line() -> Annotation {
        let mut a = Annotation::new(
            0,
            [80., 160., 296., 162.],
            Kind::Line {
                start: [0., 0.5],
                end: [1., 0.5],
                arrow: true,
            },
            Style::default(),
        );
        a.object.line_label = Some(Box::new(LineLabel {
            text: "Span".into(),
            ..Default::default()
        }));
        a
    }

    fn label_box(a: &Annotation) -> Box2 {
        annotations::primitives(a)
            .into_iter()
            .find_map(|p| match p {
                Primitive::Text { rect, .. } => Some(rect),
                _ => None,
            })
            .expect("a visible line label")
    }

    #[test]
    fn legacy_labels_stay_horizontal_and_follow_line_stays_readable() {
        let mut a = line();
        a.object.line_label =
            Some(serde_json::from_str(r#"{"text":"Span","length":true}"#).unwrap());
        a.rotate_by(32.);
        let original = placement(&a).unwrap();
        assert_eq!(original.rotation, 0.);
        assert_eq!(original.anchor, [188., 161.]);
        a.object.line_label.as_mut().unwrap().orientation = Orientation::FollowLine;
        for (rotation, expected) in [
            (32., 32.),
            (-50., -50.),
            (140., -40.),
            (90., -90.),
            (-90., -90.),
        ] {
            a.rotation = rotation;
            for reverse in [false, true] {
                a.flip_x = reverse;
                let p = placement(&a).unwrap();
                assert!((p.rotation - expected).abs() < 0.001);
            }
        }
    }

    #[test]
    fn drag_projects_onto_local_bezier_tangent_with_rotation_and_reflection() {
        let mut a = line();
        connector::set_route(&mut a, connector::Routing::Bezier);
        connector::move_control(&mut a, 0, [100., 50.]);
        connector::move_control(&mut a, 1, [204., 268.]);
        a.rotate_by(17.);
        a.flip_horizontal();
        let path = line_center_path(&a).unwrap();
        for i in [2, 20, 41] {
            let start = a.rotated(path[i]);
            let end = a.rotated(path[i + 1]);
            let middle = lerp(start, end, 0.5);
            let along = project_fraction(&a, middle).unwrap();
            let label = a.object.line_label.as_mut().unwrap();
            label.position = Position::Above;
            label.orientation = Orientation::FollowLine;
            label.along = along;
            let p = placement(&a).unwrap();
            assert!(distance(p.anchor, middle) < 0.001);
            let [x, y] = direction(start, end).unwrap();
            let (sin, cos) = p.rotation.to_radians().sin_cos();
            assert!((x * cos + y * sin).abs() > 0.9999);
            assert!((-90.0..=90.).contains(&p.rotation));
        }
        assert_eq!(project_fraction(&a, [f32::NAN, 42.]), None);
    }

    #[test]
    fn inline_clip_tracks_rotation_and_leaves_space_for_heads() {
        let mut a = line();
        a.rotate_by(42.);
        a.flip_vertical();
        for (orientation, along) in [
            (Orientation::Custom, 0.35),
            (Orientation::FollowLine, 0.),
            (Orientation::FollowLine, 1.),
        ] {
            let label = a.object.line_label.as_mut().unwrap();
            label.orientation = orientation;
            label.rotation = 30.;
            label.along = along;
            let p = placement(&a).unwrap();
            if orientation == Orientation::Custom {
                assert_eq!(p.rotation, 30.);
            }
            let parts = annotations::primitives(&a);
            let mut halves = 0;
            for part in parts {
                if let Primitive::Path { points, .. } = part {
                    let cut = a.rotated(points[usize::from(halves == 0)]);
                    assert!(!hit(p.rect, p.rotation, cut, 3.9));
                    assert!(hit(p.rect, p.rotation, cut, 4.1));
                    halves += 1;
                }
            }
            assert_eq!(halves, 2);
            assert!(distance(p.anchor, a.rotated([296., 161.])) > 10.);
        }
    }

    #[test]
    fn rotated_label_uses_its_real_outline_for_hits_and_bounds() {
        let mut a = line();
        let label = a.object.line_label.as_mut().unwrap();
        label.text = "Supply duct".into();
        label.orientation = Orientation::FollowLine;
        label.position = Position::Above;
        label.along = 0.18;
        a.rotate_by(55.);
        let p = placement(&a).unwrap();
        let [x, y, x2, y2] = p.rect;
        assert!(!hit(p.rect, p.rotation, [x, y], 0.));
        let bounds = a.bounds();
        for point in [[x + 1., y + 1.], [x2 - 1., y2 - 1.]] {
            let corner = rotate(point, p.rect, p.rotation);
            assert!(hit(p.rect, p.rotation, corner, 0.));
            assert!(a.hit_test(corner, 0.));
            assert!((0..2).all(|i| (bounds[i]..=bounds[i + 2]).contains(&corner[i])));
        }
    }

    #[test]
    fn calibrated_measurements_follow_edits_rotation_and_reflection() {
        let mut a = line();
        let points = Metrics::of(&a).unwrap().points;
        let label = a.object.line_label.as_mut().unwrap();
        label.length = true;
        label.angle = true;
        label.unit = Unit::In;
        assert_eq!(label.calibration(points, 0.), None);
        assert_eq!(label.calibration(0., 1.), None);
        label.scale = label.calibration(points, 30.).unwrap();
        assert_eq!(caption(&a).unwrap(), "Span · 30 in · 0°");
        a.rect[2] = 188.;
        a.rotate_by(-45.);
        a.object.line_label.as_mut().unwrap().unit = Unit::Cm;
        assert_eq!(caption(&a).unwrap(), "Span · 38.1 cm · 45°");
        a.flip_horizontal();
        assert_eq!(caption(&a).unwrap(), "Span · 38.1 cm · 135°");
    }

    #[test]
    fn connector_length_uses_route_not_chord_or_head_trim() {
        let mut a = line();
        a.kind = Kind::RoutedDoubleArrow {
            start: [0., 0.],
            end: [1., 1.],
            route: Route::Elbow,
        };
        a.rect = [0., 0., 144., 144.];
        let m = Metrics::of(&a).unwrap();
        assert_eq!(m.points, 288.);
        assert_eq!(m.angle, 315.);
        let rect = label_box(&a);
        assert!((rect[0] + rect[2] - 288.).abs() < 0.01);
        assert!((rect[1] + rect[3]).abs() < 0.01);
    }

    #[test]
    fn inline_gap_splits_shafts_but_not_heads_and_never_masks_document() {
        let mut a = line();
        let rect = label_box(&a);
        let parts = annotations::primitives(&a);
        let paths: Vec<_> = parts
            .iter()
            .filter_map(|p| match p {
                Primitive::Path {
                    points,
                    closed: false,
                    fill: false,
                } => Some(points),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);
        assert!(paths[0].last().unwrap()[0] < rect[0] && paths[1][0][0] > rect[2]);
        assert!(parts.iter().any(|p| matches!(p, Primitive::Head { .. })));
        assert!(
            !parts
                .iter()
                .any(|p| matches!(p, Primitive::Path { fill: true, .. }))
        );
        a.rect[2] = 103.;
        assert!(
            label_box(&a)[3] < 161.,
            "short shafts must keep their heads"
        );
    }

    #[test]
    fn offset_labels_have_upright_bounds_and_are_selectable() {
        for rotation in [0., 45., 90., -15.] {
            let mut a = line();
            a.rotate_by(rotation);
            a.flip_horizontal();
            for position in [Position::Above, Position::Below] {
                a.object.line_label.as_mut().unwrap().position = position;
                let r = label_box(&a);
                let b = a.bounds();
                assert!(
                    b[0] <= r[0] + 0.01
                        && b[1] <= r[1] + 0.01
                        && b[2] >= r[2] - 0.01
                        && b[3] >= r[3] - 0.01
                );
                assert!(a.hit_test([r[0] + 1., r[1] + 1.], 0.));
            }
        }
    }

    #[test]
    fn save_and_reopen_includes_editable_caption_and_visible_glyphs() -> Result<()> {
        verify_export(Orientation::Horizontal, 0.5, 0.)?;
        verify_export(Orientation::FollowLine, 0.35, -25.)?;
        verify_export(Orientation::Custom, 0.62, 38.)
    }

    fn verify_export(orientation: Orientation, along: f32, expected_rotation: f32) -> Result<()> {
        let mut a = line();
        let label = a.object.line_label.as_mut().unwrap();
        label.text = "Ölçü".into();
        label.length = true;
        label.angle = true;
        label.scale = 12.5;
        label.position = Position::Above;
        label.orientation = orientation;
        label.along = along;
        label.rotation = 38.;
        a.rotate_by(25.);
        a.flip_horizontal();
        let pdf = annotations::export(
            &crate::convert::blank(450., 550.)?,
            std::slice::from_ref(&a),
        )?;
        let doc = lopdf::Document::load_mem(&pdf)?;
        let loaded = annotations::load(&doc);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].object.line_label, a.object.line_label);
        let stream = doc
            .objects
            .values()
            .filter_map(|v| v.as_stream().ok())
            .find(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).ok() == Some(b"Form"))
            .unwrap();
        let bytes = stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone());
        let appearance = String::from_utf8(bytes)?;
        assert!(appearance.contains("BT /UF 11 Tf"));
        assert_eq!(
            appearance.matches(" Tj").count(),
            caption(&a).unwrap().chars().count()
        );
        // Sample both ends of the rendered caption at its expected angle.
        // A mirrored, displaced or clipped label should not pass silently.
        let ([w, _], rgba) = crate::viewer::render_page(&pdf, 0, 2.)?;
        let rect = label_box(&a).map(|x| x * 2.);
        let [left, top, right, bottom] = rect.map(|x| x as usize);
        let third = (right - left) / 3;
        for start in [left, right - third] {
            let ink = (top..bottom)
                .flat_map(|y| {
                    (start..start + third).map(move |x| {
                        let [u, v] = rotate([x as f32, y as f32], rect, expected_rotation);
                        (v as usize * w + u as usize) * 4
                    })
                })
                .filter(|&i| rgba[i] < 160 && rgba[i + 3] > 0)
                .count();
            assert!(ink > 50, "cropped or displaced caption: {ink} pixels");
        }
        Ok(())
    }

    #[test]
    fn invalid_scales_labels_and_incompatible_objects_are_rejected() {
        let mut a = line();
        assert!(a.validate().is_ok());
        let original = a.object.line_label.clone();
        for (along, rotation) in [(-0.1, 0.), (1.1, 32.), (0.5, 181.), (0., f32::NAN)] {
            let label = a.object.line_label.as_mut().unwrap();
            label.along = along;
            label.rotation = rotation;
            assert!(a.validate().is_err());
        }
        a.object.line_label = original.clone();
        a.object.line_label.as_mut().unwrap().scale = f64::NAN;
        assert!(a.validate().is_err());
        a.object.line_label = original;
        a.object.line_label.as_mut().unwrap().text = "ab\ncd".into();
        assert!(a.validate().is_err());
        a.object.line_label = Some(Box::default());
        a.kind = Kind::Rectangle;
        assert!(a.validate().is_err());
    }
}
