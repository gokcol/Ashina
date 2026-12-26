//! Optional overrides shared by saved styles, line previews and PDF appearances.
use super::{Kind, LineEnd, LineEndings, Primitive, StrokeStyle, Style, line_endings};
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
