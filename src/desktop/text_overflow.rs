//! Page-local checks for the live text draft. Never move neighboring content.
use super::*;
use mypdf_milestone0::{
    annotations::{self, Annotation, Kind},
    rich_text::{self, LineLayout, Span, TextMeasure},
};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Measurement {
    Ready(TextMeasure),
    TooWide,
    // Let the writer report unsupported fonts, malformed spans, etc.
    Unavailable,
}

impl TextFit {
    pub(super) fn measure(
        text: &str,
        width: f32,
        spans: &[Span],
        origins: &[LineLayout],
        previous: Option<Self>,
    ) -> Self {
        let mut widths = previous.map(|f| f.widths).unwrap_or_default();
        let measure =
            match rich_text::measure_positioned(text, width, spans, origins, Some(&mut widths)) {
                Ok(layout) => Measurement::Ready(layout),
                Err(e) if e.is::<rich_text::GlyphTooWide>() => Measurement::TooWide,
                Err(_) => Measurement::Unavailable,
            };
        Self {
            height: match &measure {
                Measurement::Ready(m) => m.height,
                _ => 0.,
            },
            text: text.into(),
            width,
            spans: spans.to_vec(),
            origins: origins.to_vec(),
            layout: None,
            measure,
            checked: None,
            widths,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Warning {
    Page,
    Character,
    Text,
    Image,
    Field,
    Border,
}
impl Warning {
    pub(super) fn blocks_commit(self) -> bool {
        matches!(self, Self::Page | Self::Character)
    }
    fn label(self) -> &'static str {
        match self {
            Self::Page => "Past page edge",
            Self::Character => "Box too narrow",
            Self::Text => "May overlap text",
            Self::Image => "May cover image",
            Self::Field => "May cover field",
            Self::Border => "May cross border",
        }
    }
}

// All geometry below uses displayed page points, independently of zoom.
// The local origin stays anchored when a rotated text block changes height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placement {
    key: Key,
    inspected: bool,
    size: PageSize,
    origin: [f32; 2],
    across: [f32; 2],
    down: [f32; 2],
    alignment: Alignment,
}
struct Space<'a> {
    placement: Placement,
    selection: Option<&'a text_block::Selection>,
    inspection: Option<&'a Inspection>,
    annotations: &'a [Annotation],
}

type Bounds = [f32; 4];

fn intersects(a: Bounds, b: Bounds) -> bool {
    // Ignore touching edges and tiny rounding differences. A border can
    // have zero thickness and still pass through the middle of a line.
    a[0] + 0.5 < b[2] && a[2] - 0.5 > b[0] && a[1] + 0.5 < b[3] && a[3] - 0.5 > b[1]
}

impl Placement {
    fn bounds(&self, [l, t, r, b]: Bounds) -> Bounds {
        let [x, y] = self.origin;
        if self.across == [1., 0.] && self.down == [0., 1.] {
            return [x + l, y + t, x + r, y + b];
        }
        annotations::bounds(&[[l, t], [r, t], [r, b], [l, b]].map(|[u, v]| {
            [
                x + u * self.across[0] + v * self.down[0],
                y + u * self.across[1] + v * self.down[1],
            ]
        }))
    }

    fn outside(&self, [l, t, r, b]: Bounds) -> bool {
        l < -0.01 || t < -0.01 || r > self.size.width + 0.1 || b > self.size.height + 0.1
    }
}

impl Space<'_> {
    fn warning(&self, width: f32, measure: &TextMeasure) -> Option<Warning> {
        let area = self.placement.bounds([0., 0., width, measure.height]);
        if self.placement.outside(area) {
            return Some(Warning::Page);
        }
        let mut lines = Vec::new();
        for line in measure.line_bounds(width, self.placement.alignment) {
            let rect = self.placement.bounds(line);
            if self.placement.outside(rect) {
                return Some(Warning::Page);
            }
            lines.push(rect);
        }
        let hits =
            |rect: Bounds| intersects(area, rect) && lines.iter().any(|&row| intersects(row, rect));
        // A scan or stationery behind the entire page isn't an obstacle.
        let foreground = |[x, y, r, b]: Bounds| {
            r - x < self.placement.size.width * 0.95 || b - y < self.placement.size.height * 0.95
        };
        if let Some(info) = self.inspection {
            if let Ok(runs) = &info.text {
                for (i, run) in runs.iter().enumerate() {
                    if let Some(rect) = run.rect
                        && intersects(area, rect)
                        && !run.text.trim().is_empty()
                        && !self
                            .selection
                            .is_some_and(|s| s.runs.iter().any(|(j, _)| *j == i))
                        && hits(rect)
                    {
                        return Some(Warning::Text);
                    }
                }
            }
            if let Ok(images) = &info.images
                && images.iter().any(|im| foreground(im.rect) && hits(im.rect))
            {
                return Some(Warning::Image);
            }
            if let Ok(fields) = &info.fields
                && fields
                    .iter()
                    .flat_map(|f| &f.widgets)
                    .any(|w| w.page == self.placement.key.2 && hits(w.rect))
            {
                return Some(Warning::Field);
            }
            // A thin row divider can lie entirely in the leading between two lines.
            if info.guides.segments.iter().any(|&edge| {
                if edge[1] == edge[3] && self.placement.down == [0., 1.] {
                    intersects(area, edge)
                        && lines.iter().any(|&[left, _, right, bottom]| {
                            intersects([left, area[1], right, bottom], edge)
                        })
                } else {
                    hits(edge)
                }
            }) {
                return Some(Warning::Border);
            }
        }
        for a in self.annotations {
            if a.page != self.placement.key.2 || a.object.hidden {
                continue;
            }
            match a.kind {
                Kind::Text { .. }
                    if !self
                        .selection
                        .is_some_and(|s| s.annotations.iter().any(|(id, _)| id == &a.id))
                        && hits(a.bounds()) =>
                {
                    return Some(Warning::Text);
                }
                Kind::Image { .. } | Kind::Svg { .. } if foreground(a.rect) && hits(a.bounds()) => {
                    return Some(Warning::Image);
                }
                _ => {}
            }
        }
        None
    }

    fn check(&self, fit: &TextFit) -> Option<Warning> {
        match &fit.measure {
            Measurement::Ready(layout) => self.warning(fit.width, layout),
            Measurement::TooWide => Some(Warning::Character),
            Measurement::Unavailable => None,
        }
    }

    // Search in tenths of a point. Each trial starts with the original
    // mixed styles and hard breaks. Only install a successfully measured fit.
    fn fit_ratio(&self, fit: &mut TextFit) -> Option<f32> {
        let largest = fit.spans.iter().map(|s| s.size).fold(0_f32, f32::max);
        // Stop before any smaller style would drop below the editor floor.
        // Clamping just that style would distort its relative line spacing.
        let smallest = fit.spans.iter().map(|s| s.size).fold(largest, f32::min);
        let mut lo = (40. * largest / smallest).ceil() as i32;
        let mut hi = (largest * 10.).ceil() as i32 - 1;
        let mut best = None;
        let mut spans = fit.spans.clone();
        let mut origins = fit.origins.clone();
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let ratio = mid as f32 / (largest * 10.);
            spans.clone_from(&fit.spans);
            origins.clone_from(&fit.origins);
            scale(&mut spans, &mut origins, ratio);
            if rich_text::measure_positioned(
                &fit.text,
                fit.width,
                &spans,
                &origins,
                Some(&mut fit.widths),
            )
            .is_ok_and(|m| self.warning(fit.width, &m).is_none())
            {
                best = Some(ratio);
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
        best
    }
}

fn scale(spans: &mut [Span], origins: &mut [LineLayout], ratio: f32) {
    for s in spans {
        s.size = (s.size * ratio).max(4.);
    }
    for line in origins {
        line.baseline *= ratio;
    }
}

impl ContentState {
    // The inspector and commit path share the same measurement as the canvas.
    // A keyboard shortcut can arrive before the next paint, so validate the
    // cache against the latest text, styles and width here as well.
    fn text_space<'a>(&'a mut self, tab: &'a Tab) -> Option<(Space<'a>, &'a mut TextFit)> {
        if self.existing.is_none() && self.new_placed {
            self.sync_new_styles();
        }
        let session = tab.session.as_ref()?;
        let (page, origin, angle, flip, alignment, selection, fit) =
            if let Some(draft) = &mut self.existing {
                if !draft.changed()
                    || draft.text.trim().is_empty()
                    || draft.key.0 != tab.id
                    || draft.key.1 != session.revision()
                {
                    return None;
                }
                let InlineTarget::Block(b) = &mut draft.target else {
                    return None;
                };
                if b.styled_text != draft.text {
                    b.layout = rich_text::edited_layout(
                        &b.styled_text,
                        &draft.text,
                        &b.layout,
                        draft.size * 1.3,
                    );
                    b.spans = rich_text::edited(&b.styled_text, &draft.text, &b.spans);
                    b.styled_text.clone_from(&draft.text);
                }
                let [x, y, r, bottom] = draft.rect;
                let origins = if b.preserve_layout && b.rotation == 0. {
                    b.layout.as_slice()
                } else {
                    &[]
                };
                let width = r - x;
                if b.fit.as_ref().is_none_or(|f| {
                    f.text != draft.text
                        || f.spans != b.spans
                        || f.origins != origins
                        || (f.width - width).abs() > 0.001
                }) {
                    b.fit = Some(TextFit::measure(
                        &draft.text,
                        width,
                        &b.spans,
                        origins,
                        b.fit.take(),
                    ));
                }
                let flip = b
                    .transformed
                    .as_ref()
                    .map_or([false; 2], |a| [a.flip_x, a.flip_y]);
                let origin = annotations::rotate(
                    [
                        if flip[0] { r } else { x },
                        if flip[1] { bottom } else { y },
                    ],
                    draft.rect,
                    b.rotation,
                );
                (
                    draft.key.2,
                    origin,
                    b.rotation,
                    flip,
                    b.alignment,
                    Some(&b.selection),
                    b.fit.as_mut()?,
                )
            } else {
                let (id, page) = self.add_target?;
                if id != tab.id || !self.new_placed || self.new_text.trim().is_empty() {
                    return None;
                }
                let [x, y, w, _] = self.new_rect;
                cached_text_height(&mut self.new_fit, &self.new_text, &self.new_spans, w, &[]);
                (
                    page,
                    [x, y],
                    0.,
                    [false; 2],
                    self.new_alignment,
                    None,
                    self.new_fit.as_mut()?,
                )
            };
        let (sin, cos) = angle.to_radians().sin_cos();
        let [dx, dy] = flip.map(|f| if f { -1. } else { 1. });
        let key = (tab.id, session.revision(), page);
        let inspection = self.inspection.as_ref().filter(|i| i.key == key);
        let space = Space {
            placement: Placement {
                key,
                inspected: inspection.is_some(),
                size: *tab.pages.get(page)?,
                origin,
                across: [dx * cos, dx * sin],
                down: [-dy * sin, dy * cos],
                alignment,
            },
            selection,
            inspection,
            annotations: &session.annotations,
        };
        Some((space, fit))
    }

    pub(super) fn text_warning(&mut self, tab: &Tab) -> Option<Warning> {
        let (space, fit) = self.text_space(tab)?;
        // The canvas and inspector can both ask on every frame. Recheck
        // only on layout, movement or revision/inspection changes.
        if let Some((placement, warning)) = fit.checked
            && placement == space.placement
        {
            return warning;
        }
        let warning = space.check(fit);
        fit.checked = Some((space.placement, warning));
        warning
    }

    pub(super) fn text_outline(&mut self, tab: &Tab) -> Color32 {
        if self.text_warning(tab).is_some() {
            theme::warning()
        } else {
            theme::accent()
        }
    }

    pub(super) fn fit_font(&mut self, tab: &Tab) -> bool {
        let Some((space, fit)) = self.text_space(tab) else {
            return false;
        };
        if space.check(fit).is_none() {
            return false;
        }
        let Some(ratio) = space.fit_ratio(fit) else {
            return false;
        };
        if let Some(draft) = &mut self.existing {
            let InlineTarget::Block(b) = &mut draft.target else {
                return false;
            };
            scale(&mut b.spans, &mut b.layout, ratio);
            draft.size = (draft.size * ratio).max(4.);
            b.fit = None;
            draft.focus = true;
        } else {
            scale(&mut self.new_spans, &mut [], ratio);
            let original = self.next_text_size();
            self.new_size = (self.new_size * ratio).max(4.);
            self.fitted_size = Some((original, self.new_size));
            self.new_fit = None;
            self.focus_new_text = true;
        }
        true
    }
}

impl Viewer {
    pub(super) fn overflow_hint(&mut self, ui: &mut egui::Ui, warning: Warning, enabled: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            let (_, rect) = ui.allocate_space(vec2(15., 15.));
            ui::draw_icon(ui.painter(), rect, Icon::Warning, theme::warning());
            ui.label(
                RichText::new(warning.label())
                    .size(12.)
                    .color(theme::warning()),
            )
            .on_hover_text(if warning.blocks_commit() {
                "Move or widen the box, shorten the text, or fit the font before applying."
            } else {
                "Check the page before applying. Choose Done to keep an intentional overlap."
            });
            if ui
                .add_enabled(enabled, egui::Button::new("Fit font").small())
                .on_hover_text(
                    "Reduce type and line spacing in this block only. Review before choosing Done.",
                )
                .clicked()
            {
                if self.content.fit_font(&self.tabs[self.active]) {
                    self.status = None;
                } else {
                    self.status = Some((
                        "No smaller size fits here. Move or widen the box, or shorten the text."
                            .into(),
                        true,
                    ));
                }
                ui.ctx().request_repaint();
            }
        });
    }

    pub(super) fn blocked_by_overflow(&mut self, index: usize, ctx: &egui::Context) -> bool {
        if !self
            .content
            .text_warning(&self.tabs[index])
            .is_some_and(Warning::blocks_commit)
        {
            return false;
        }
        self.cancel_queued_edit(ctx, true);
        self.status = Some((
            "Text does not fit. Choose Fit font, widen or move the box, or shorten the text."
                .into(),
            true,
        ));
        true
    }
}
