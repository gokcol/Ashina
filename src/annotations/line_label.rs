//! Editable captions and measurements. The scale lives on each annotation, so
//! recalibrating a drawing never changes measurements elsewhere in a PDF.
use super::{Annotation, Box2, Point2, Primitive, line_center_path};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    Above,
    #[default]
    Inline,
    Below,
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
fn label_width(text: &str, size: f32) -> f32 {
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
    ems * size * 1.05 + 8.
}

/// Position captions at the halfway point along the connector, always upright
/// in page space even after reflection. Short lines keep their heads intact.
pub(super) fn decorate(a: &Annotation, primitives: &mut Vec<Primitive>) {
    let Some(label) = a.object.line_label.as_deref().filter(|l| l.visible()) else {
        return;
    };
    let Some(path) = line_center_path(a) else {
        return;
    };
    let Some(metrics) = Metrics::along(a, &path) else {
        return;
    };
    let text = label.format(metrics);
    let width = label_width(&text, label.size);
    let height = 1.35 * label.size + 2.;
    let mut remaining = metrics.points * 0.5;
    for pair in path.windows(2) {
        let len = distance(pair[0], pair[1]);
        if len <= 1e-6 || remaining > len {
            remaining -= len;
            continue;
        }
        let start = a.rotated(pair[0]);
        let end = a.rotated(pair[1]);
        let mut mid = lerp(start, end, (remaining / len) as f32);
        let [dx, dy] = [
            (end[0] - start[0]) / len as f32,
            (end[1] - start[1]) / len as f32,
        ];
        let gap = 2.
            + a.style.width
            + if a.style.stroke.default_amplitude(a.style.width) > 0. {
                a.style.stroke_amplitude()
            } else {
                0.
            };
        let half_extent = ((width * 0.5 + gap) / dx.abs()).min((height * 0.5 + gap) / dy.abs());
        let ends = a.line_endings().unwrap();
        let opts = a.style.line_options();
        let mut space = 4f32;
        for (end, size) in [(ends.start, opts.start_size), (ends.end, opts.end_size)] {
            if end != super::LineEnd::None {
                space = space.max(size.unwrap_or(ends.size) + 2.);
            }
        }
        let inline = label.position == Position::Inline
            && metrics.points as f32 > 2. * (half_extent + space);
        if !inline {
            let mut normal = [dy, -dx];
            if normal[1] > 0. || (normal[1] == 0. && normal[0] > 0.) {
                normal = [-normal[0], -normal[1]];
            }
            let offset = (normal[0].abs() * width + normal[1].abs() * height) * 0.5 + gap;
            let offset = if label.position == Position::Below {
                -offset
            } else {
                offset
            };
            mid = [mid[0] + normal[0] * offset, mid[1] + normal[1] * offset];
        }
        let rect = [
            mid[0] - width * 0.5,
            mid[1] - height * 0.5,
            mid[0] + width * 0.5,
            mid[1] + height * 0.5,
        ];
        if inline {
            let clear = [rect[0] - gap, rect[1] - gap, rect[2] + gap, rect[3] + gap];
            for primitive in std::mem::take(primitives) {
                match primitive {
                    Primitive::Path {
                        points,
                        closed: false,
                        fill: false,
                    } => cut_gap(a, &points, clear, primitives),
                    other => primitives.push(other),
                }
            }
        }
        primitives.push(Primitive::Text {
            text,
            rect,
            size: label.size,
            centered: true,
            color: None,
        });
        break;
    }
}

fn lerp(a: Point2, b: Point2, t: f32) -> Point2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

// Cut a transparent gap rather than masking the document with a white box.
// Preserve each uninterrupted run so bends and line patterns keep continuity.
fn cut_gap(a: &Annotation, path: &[Point2], rect: Box2, out: &mut Vec<Primitive>) {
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
    for s in path.windows(2) {
        let u = a.rotated(s[0]);
        let v = a.rotated(s[1]);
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
    use crate::annotations::{self, Kind, Route, Style};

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
        let mut a = line();
        let label = a.object.line_label.as_mut().unwrap();
        label.text = "Ölçü".into();
        label.length = true;
        label.angle = true;
        label.scale = 12.5;
        label.position = Position::Above;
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
        // Read the PDF appearance independently of the editor. Both ends of
        // the upright label should contain ink after rotating and reflecting.
        let ([w, _], rgba) = crate::viewer::render_page(&pdf, 0, 2.)?;
        let [left, top, right, bottom] = label_box(&a).map(|x| (x * 2.) as usize);
        let third = (right - left) / 3;
        for start in [left, right - third] {
            let ink = (top..bottom)
                .flat_map(|y| (start..start + third).map(move |x| (y * w + x) * 4))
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
