//! Optional overrides shared by saved styles, line previews and PDF appearances.
use super::{
    Annotation, Kind, LineEnd, LineEndings, Point2, Primitive, StrokeStyle, Style, connector,
    ending_setback, line_endings,
};
use serde::{Deserialize, Serialize};

/// All lengths are PDF points. Missing terminal values follow the shared size
/// and stroke color. Pattern geometry follows the stroke width until overridden.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LineOptions {
    pub start_size: Option<f32>,
    pub end_size: Option<f32>,
    pub start_color: Option<[f32; 3]>,
    pub end_color: Option<[f32; 3]>,
    pub spacing: Option<f32>,
    pub amplitude: Option<f32>,
}

impl LineOptions {
    pub(super) fn valid(&self) -> bool {
        [self.start_size, self.end_size]
            .into_iter()
            .flatten()
            .all(|size| (0.5..=256.).contains(&size))
            && [self.start_color, self.end_color]
                .into_iter()
                .flatten()
                .flatten()
                .all(|v| (0.0..=1.).contains(&v))
            && self.spacing.is_none_or(|s| (1.0..=100.).contains(&s))
            && self.amplitude.is_none_or(|a| (0.1..=50.).contains(&a))
    }
}

impl LineEndings {
    pub fn dimension(engineering: bool, size: f32) -> Self {
        let head = if engineering {
            LineEnd::EngineeringDimension
        } else {
            LineEnd::Dimension
        };
        Self {
            start: head,
            end: head,
            size,
        }
    }
}

impl LineEnd {
    pub fn filled(self) -> bool {
        matches!(
            self,
            Self::FilledArrow | Self::FilledCircle | Self::Dimension | Self::EngineeringDimension
        )
    }
}

impl Annotation {
    /// Keep the shaft on its axis inside an open head. Other markers already
    /// trim the shaft to their base, so only need a short straight connection.
    pub(super) fn shaft_path(&self, points: Vec<Point2>, ends: LineEndings) -> Vec<Primitive> {
        let opts = self.style.pattern_options();
        let width = self.style.width;
        let parallel = if matches!(self.kind, Kind::DoubleLine { .. }) {
            width
        } else {
            0.
        };
        // Inline labels can split a shaft into several independent runs.
        // A cut beside the text must not acquire the clearance of a distant tip.
        let tips = self
            .object
            .line_label
            .as_ref()
            .and_then(|_| connector::ends(self));
        let clearance = |i: usize, p: Option<&Point2>, end: LineEnd, size: f32| {
            if end == LineEnd::None {
                return 0.;
            }
            let trim = ending_setback(end, size, parallel);
            if let (Some(tips), Some(&p)) = (tips, p) {
                let [x, y] = self.rotated(p);
                if (x - tips[i][0]).hypot(y - tips[i][1]) > trim.hypot(parallel) + 0.01 {
                    return 0.;
                }
            }
            let reach = match end {
                LineEnd::OpenArrow => size * 0.45_f32.cos() - trim,
                LineEnd::Slash => size * 0.25,
                _ => 0.,
            };
            reach + width.max(0.6).max(self.style.stroke_amplitude() * 0.5)
        };
        let joins = [
            clearance(
                0,
                points.first(),
                ends.start,
                opts.start_size.unwrap_or(ends.size),
            ),
            clearance(
                1,
                points.last(),
                ends.end,
                opts.end_size.unwrap_or(ends.size),
            ),
        ];
        crate::stroke::path_with_joins(
            points,
            false,
            width,
            self.style.stroke,
            opts.spacing,
            opts.amplitude,
            joins,
        )
    }
}

/// A rigid marker covers a chord of the curve. Using arc length for the shaft
/// but an endpoint tangent for the marker would disconnect them at a bend.
pub(super) fn align_curve(path: &mut Vec<Point2>, end: LineEnd, size: f32, trim: f32) {
    if path.len() < 3 {
        return;
    }
    let reach = if end == LineEnd::OpenArrow {
        size * 0.45_f32.cos()
    } else {
        trim
    };
    if reach <= 0. {
        return;
    }
    let tip = path[0];
    let Some(i) = path
        .iter()
        .position(|p| (p[0] - tip[0]).hypot(p[1] - tip[1]) >= reach)
    else {
        return;
    };
    if end == LineEnd::OpenArrow {
        // Preserve the endpoint tangent on gentle bends. If a tight turn
        // carries the shaft outside the middle third of the opening, align
        // the head with the chord through the wings instead.
        let dx = path[1][0] - tip[0];
        let dy = path[1][1] - tip[1];
        let drift = dx * (path[i][1] - tip[1]) - dy * (path[i][0] - tip[0]);
        if drift.abs() <= dx.hypot(dy) * size * 0.45_f32.sin() / 3. {
            return;
        }
    }
    path.drain(1..i);
}

impl Style {
    pub fn line_options(&self) -> LineOptions {
        self.line_options.as_deref().copied().unwrap_or_default()
    }

    pub fn set_line_options(&mut self, options: LineOptions) {
        self.line_options = (options != LineOptions::default()).then(|| Box::new(options));
    }

    /// Reverse only the markers. The bends and any magnetic anchors stay put.
    pub fn reverse_line(&mut self, kind: &Kind) {
        if let Some(mut pair) = line_endings(kind, self) {
            std::mem::swap(&mut pair.start, &mut pair.end);
            self.line_endings = Some(pair);
            if let Some(opts) = self.line_options.as_deref_mut() {
                std::mem::swap(&mut opts.start_color, &mut opts.end_color);
                std::mem::swap(&mut opts.start_size, &mut opts.end_size);
            }
        }
    }

    fn pattern_options(&self) -> LineOptions {
        let mut opts = self.line_options();
        if self.legacy_pattern == Some(self.stroke) {
            let unit = self.width.max(0.6);
            match self.stroke {
                StrokeStyle::Wave => {
                    opts.spacing.get_or_insert(8. * unit);
                }
                StrokeStyle::Zigzag => {
                    opts.amplitude.get_or_insert(1.2 * unit);
                }
                _ => {}
            }
        }
        opts
    }

    pub fn stroke_spacing(&self) -> f32 {
        self.pattern_options()
            .spacing
            .unwrap_or_else(|| self.stroke.default_spacing(self.width))
    }

    pub fn stroke_amplitude(&self) -> f32 {
        self.pattern_options()
            .amplitude
            .unwrap_or_else(|| self.stroke.default_amplitude(self.width))
    }

    pub(super) fn stroke_path(&self, points: Vec<super::Point2>, closed: bool) -> Vec<Primitive> {
        let opts = self.pattern_options();
        crate::stroke::path_with_options(
            points,
            closed,
            self.width,
            self.stroke,
            opts.spacing,
            opts.amplitude,
        )
    }
}
