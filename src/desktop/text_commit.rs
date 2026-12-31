//! Keep the last live layout on screen until a committed page replaces it.
use super::*;
use text_block::NativeBackground;

const MAX_BACKGROUND_BYTES: usize = 24 * 1024 * 1024;
type Background = mpsc::Receiver<Arc<NativeBackground>>;
pub(super) type Patch = ([f32; 4], egui::ColorImage);

pub(super) struct Prepared {
    source: std::sync::Weak<[u8]>,
    selection: text_block::Selection,
    pending: Background,
}

impl Prepared {
    pub(super) fn start(
        session: &mypdf_milestone0::annotations::Session,
        key: Key,
        selection: &text_block::Selection,
    ) -> Option<(Self, mpsc::Sender<Arc<NativeBackground>>)> {
        if selection.runs.is_empty()
            || !selection.annotations.is_empty()
            || session.source.len() > MAX_BACKGROUND_BYTES
            || key.1 != session.revision()
        {
            return None;
        }
        let (send, pending) = mpsc::channel();
        Some((
            Self {
                source: Arc::downgrade(&session.source),
                selection: selection.clone(),
                pending,
            },
            send,
        ))
    }
}

impl Erased {
    pub(super) fn take_background(
        &mut self,
        source: &Arc<[u8]>,
        key: Key,
        selection: &text_block::Selection,
    ) -> Option<Background> {
        let prepared = self.prepared.as_ref()?;
        if self.key != key
            || prepared.selection != *selection
            || !prepared.source.ptr_eq(&Arc::downgrade(source))
        {
            return None;
        }
        Some(self.prepared.take()?.pending)
    }

    pub(super) fn texture(&mut self, ctx: &egui::Context) -> Option<([f32; 4], egui::TextureId)> {
        if let Some(rx) = &self.rx {
            let image = match rx.try_recv() {
                Ok(image) => image,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            self.rx = None;
            self.texture = image.map(|(bounds, image)| {
                (
                    bounds,
                    ctx.load_texture("erased_block_patch", image, egui::TextureOptions::LINEAR),
                )
            });
        }
        self.texture
            .as_ref()
            .map(|(bounds, texture)| (*bounds, texture.id()))
    }
}

pub(super) fn mask_bounds(masks: &[[f32; 4]], scale: f32) -> [f32; 4] {
    let mut bounds = Rect::NOTHING;
    for &[x, y, r, b] in masks {
        bounds = bounds.union(Rect::from_min_max(pos2(x, y), pos2(r, b)));
    }
    // The patch stays live across zoom changes. Keep the two screen points
    // of masking at the minimum manual zoom (10%) or a smaller fit scale,
    // without starting another render on every pinch.
    let bounds = bounds.expand(2. / scale.min(0.1));
    [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
}

pub(super) fn render_background(
    bytes: &[u8],
    page: u32,
    selection: text_block::Selection,
    scale: f32,
    bounds: [f32; 4],
    send: Option<mpsc::Sender<Arc<NativeBackground>>>,
) -> anyhow::Result<Patch> {
    let render = |bytes: &[u8]| -> anyhow::Result<_> {
        viewer::PageRenderer::new(bytes)?.render_region(page as usize - 1, scale, bounds)
    };
    if let Some(send) = send {
        let clean = Arc::new(NativeBackground::prepare(bytes, page, selection)?);
        // Share the exact validation result, even if the page is still rendering.
        if clean.bytes().len() <= MAX_BACKGROUND_BYTES {
            let _ = send.send(clean.clone());
        }
        drop(send);
        return render(clean.bytes());
    }
    let replacement = text_block::Replacement {
        layout: vec![],
        spans: vec![],
        selection,
        text: String::new(),
        rect: [0., 0., 1., 1.],
        size: 12.,
        color: [0.; 3],
        format: TextFormat::default(),
    };
    render(&text_block::replace(bytes, page, &replacement)?)
}

#[derive(Clone, Copy)]
pub(in crate::desktop) struct OriginalOperator {
    index: usize,
    preview: [f32; 4],
}

impl InlineText {
    pub(super) fn native_preview(&self) -> bool {
        matches!(&self.target,InlineTarget::Block(b) if b.rotation==0. && b.transformed.is_none()
            && !b.selection.runs.is_empty() && b.selection.annotations.is_empty())
    }

    /// A click opens a line editor even for a single PDF operator. A plain
    /// correction can still use that operator's original font and text matrix.
    pub(super) fn original_operator(
        &self,
        inspection: Option<&Inspection>,
    ) -> Option<OriginalOperator> {
        let InlineTarget::Block(block) = &self.target else {
            return None;
        };
        let [(ordinal, expected)] = block.selection.runs.as_slice() else {
            return None;
        };
        let run = inspection
            .filter(|i| i.key == self.key)?
            .text
            .as_ref()
            .ok()?
            .get(*ordinal)?;
        let layout = run.layout.as_ref()?;
        if !self.native_preview()
            || layout.vertical
            || *expected != self.original
            || run.text != self.original
            || layout.text != self.original
            || self.text == self.original
            || self.text.contains(['\n', '\r', '\t'])
            || mypdf_milestone0::unicode_text::complex(&self.original)
            || mypdf_milestone0::unicode_text::complex(&self.text)
        {
            return None;
        }
        let ([initial], [current]) = (block.initial_spans.as_slice(), block.spans.as_slice())
        else {
            return None;
        };
        let fit = block.fit.as_ref()?;
        let overflow::Measurement::Ready(measured) = &fit.measure else {
            return None;
        };
        let mut lines = measured.line_bounds(fit.width, block.alignment);
        let mut preview = lines.next()?;
        // The estimated ascent/descent is Latin-based. Allow the original
        // line's existing vertical extent, e.g. for full-height CJK glyphs.
        let [_, top, _, bottom] = run.rect?;
        preview[1] = preview[1].min(top - self.rect[1]);
        preview[3] = preview[3].max(bottom - self.rect[1]);
        (!block.placement_changed(self.rect)
            && block.preserve_layout
            && block.layout.len() == 1
            && block.layout == block.initial_layout
            && block.alignment == Alignment::Left
            && initial.font == current.font
            && initial.size == current.size
            && initial.color == current.color
            && fit.text == self.text
            && lines.next().is_none())
        .then_some(OriginalOperator {
            index: run.operator_index,
            preview,
        })
    }
}

/// Verify the actual PDF metrics as well as the preview. A wider embedded
/// face, inferred spaces or missing glyphs need the regular block writer.
pub(super) fn replace_in_place(
    bytes: &[u8],
    page: u32,
    operator: OriginalOperator,
    block: &text_block::Replacement,
) -> Option<Vec<u8>> {
    let [(ordinal, original)] = block.selection.runs.as_slice() else {
        return None;
    };
    let updated =
        document::replace_in_original_font(bytes, page, operator.index, original, &block.text)
            .ok()?;
    let runs = mypdf_milestone0::text_geometry::runs(&updated, page).ok()?;
    let run = runs.get(*ordinal)?;
    let layout = run.layout.as_ref()?;
    let line = block.layout.first()?;
    let [x, y, w, h] = block.rect;
    let [left, top, right, bottom] = run.rect?;
    // Space::warning uses the previewed ink, not the extra room for typing.
    // A tracked font can reach a neighboring column even inside this box.
    let [l, t, r, b] = operator.preview;
    (run.operator_index == operator.index
        && layout.text == block.text
        && (layout.origin[0] - x - line.left).abs() < 0.1
        && (layout.origin[1] - y - line.baseline).abs() < 0.1
        && left >= x + l - 0.5
        && top >= y + t - 0.5
        && right <= x + r + 0.5
        && bottom <= y + b + 0.5
        && left >= x - 0.1
        && right <= x + w + 0.1
        && top >= y - 0.1
        && bottom <= y + h + 0.1)
        .then_some(updated)
}

impl ContentState {
    // After a successful commit only the stale raster needs a patch. Undo,
    // a different revision, or a new raster must suppress it immediately.
    fn showing_previous_page(&self, tab: &Tab) -> bool {
        self.text_drop.as_ref().is_some_and(|(revision, draft)| {
            // Continuous and spread views can show a page other than the
            // navigation focus when the background edit finishes.
            let page = draft.key.2;
            draft.key.0 == tab.id
                && tab
                    .session
                    .as_ref()
                    .is_some_and(|s| s.revision() == *revision)
                && tab.stale.contains_key(&page)
                && !tab.render_errors.contains_key(&page)
        })
    }

    pub(in crate::desktop) fn check_text_commit(&mut self, tab: Option<&Tab>, mode: editing::Mode) {
        if self.existing.is_some()
            || mode != editing::Mode::Edit
            || !tab.is_some_and(|t| self.showing_previous_page(t))
        {
            self.text_drop = None;
        }
        if self.existing.is_none() && self.text_drop.is_none() {
            self.erased = None;
        }
    }

    pub(super) fn paint_text_commit(
        &mut self,
        tab: &Tab,
        ui: &egui::Ui,
        page: usize,
        page_rect: Rect,
        scale: f32,
    ) -> bool {
        let draft = if self.busy && self.replacing_text {
            self.existing.as_ref().filter(|d| {
                d.native_preview()
                    && d.key.0 == tab.id
                    && d.key.2 == page
                    && tab
                        .session
                        .as_ref()
                        .is_some_and(|s| s.revision() == d.key.1)
            })
        } else if self.showing_previous_page(tab) {
            self.text_drop
                .as_ref()
                .map(|(_, d)| d)
                .filter(|d| d.key.2 == page)
        } else {
            None
        };
        let Some(draft) = draft else { return false };
        let InlineTarget::Block(block) = &draft.target else {
            return false;
        };
        let painter = ui
            .painter()
            .with_clip_rect(page_rect.intersect(ui.clip_rect()));
        let screen = |r: [f32; 4]| {
            Rect::from_min_max(
                page_rect.min + vec2(r[0], r[1]) * scale,
                page_rect.min + vec2(r[2], r[3]) * scale,
            )
        };
        if let Some(clean) = self
            .erased
            .as_mut()
            .filter(|e| e.key == draft.key && e.masks == block.masks)
            .and_then(|e| e.texture(ui.ctx()))
        {
            paint_masks(&painter, clean, &block.masks, screen);
        } else if let Some(texture) =
            displayed_texture(tab, page, scale * ui.ctx().pixels_per_point())
        {
            pending_text_ink(
                &painter,
                (painter.add(egui::Shape::Noop), texture),
                draft,
                page_rect,
                screen,
            );
        }
        let rect = screen(draft.rect);
        if let Some(shaped) = script_preview::build(ui.ctx(), draft, rect, scale) {
            shaped.paint_with_cursor(&painter, None, true);
        } else {
            let family = text_style::fonts()
                .get(block.font)
                .map(|f| egui::FontFamily::Name(f.ui_name().into()))
                .unwrap_or(egui::FontFamily::Proportional);
            let color = editing::color(draft.color, 1.);
            let origins = if block.preserve_layout && block.alignment == Alignment::Left {
                &block.layout[..]
            } else {
                &[]
            };
            let galley = formatting::layout_positioned(
                ui,
                &draft.text,
                &block.styled_text,
                &block.spans,
                FontId::new(draft.size * scale, family),
                color,
                rect.width().max(10.),
                scale,
                block.alignment,
                origins,
            );
            painter.galley(rect.min, galley, color);
        }
        true
    }
}

pub(super) fn paint_masks(
    painter: &egui::Painter,
    (bounds, texture): ([f32; 4], egui::TextureId),
    masks: &[[f32; 4]],
    screen: impl Fn([f32; 4]) -> Rect,
) {
    let patch = screen(bounds);
    let uv =
        egui::emath::RectTransform::from_to(patch, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)));
    for mask in masks {
        let r = screen(*mask).expand(2.).intersect(patch);
        if r.is_positive() {
            painter.image(texture, r, uv.transform_rect(r), Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_font_cannot_overrun_the_preview_into_a_separate_column() -> anyhow::Result<()> {
        use lopdf::{Document, Stream, dictionary};
        use mypdf_milestone0::{rich_text, text_geometry};
        let mut pdf = Document::load_mem(&convert::blank(400., 500.)?)?;
        let id = pdf.get_pages()[&1];
        let font = pdf.add_object(dictionary! {
            "Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica", "Encoding"=>"WinAnsiEncoding"
        });
        let stream = pdf.add_object(Stream::new(
            dictionary! {},
            b"BT /F 12 Tf 9 Tc 1 0 0 1 50 400 Tm (A) Tj 0 Tc 1 0 0 1 95 400 Tm (Next) Tj ET"
                .to_vec(),
        ));
        pdf.get_dictionary_mut(id)?.set("Contents", stream);
        pdf.get_dictionary_mut(id)?
            .set("Resources", dictionary! {"Font"=>dictionary!{"F"=>font}});
        let source = content::serialize(&mut pdf)?;
        let runs = text_geometry::runs(&source, 1)?;
        let neighbor = runs[1].rect.unwrap();
        let items = context::run_candidates((1, 0, 0), &runs);
        let mut draft = line_at(
            items[0].clone(),
            &items,
            PageSize {
                width: 400.,
                height: 500.,
            },
        );
        assert_eq!(draft.original, "A");
        draft.text = "WWW".into();
        let InlineTarget::Block(block) = &mut draft.target else {
            panic!("expected line")
        };
        block.spans = rich_text::edited(&draft.original, &draft.text, &block.spans);
        block.styled_text.clone_from(&draft.text);
        block.fit = Some(TextFit::measure(
            &draft.text,
            draft.rect[2] - draft.rect[0],
            &block.spans,
            &block.layout,
            None,
        ));
        let info = Inspection {
            key: draft.key,
            text: Ok(runs),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
            guides: Default::default(),
        };
        let operator = draft.original_operator(Some(&info)).unwrap();
        assert!(draft.rect[0] + operator.preview[2] < neighbor[0]);
        let tracked = document::replace_run(&source, 1, "A", "WWW")?;
        let right = text_geometry::runs(&tracked, 1)?[0].rect.unwrap()[2];
        assert!(right > neighbor[0] && right < draft.rect[2]);
        let InlineTarget::Block(block) = draft.target else {
            unreachable!()
        };
        let edit = block_replacement(*block, draft.text, draft.rect, draft.size, draft.color);
        assert!(replace_in_place(&source, 1, operator, &edit).is_none());
        let output = text_block::replace(&source, 1, &edit)?;
        let after = text_geometry::runs(&output, 1)?;
        assert_eq!(after[1].rect.unwrap(), neighbor);
        assert!(
            after
                .iter()
                .find(|r| r.text == "WWW")
                .unwrap()
                .rect
                .unwrap()[2]
                < neighbor[0]
        );
        Ok(())
    }

    #[test]
    fn cached_patch_covers_mask_after_zooming_out() {
        let masks = [[100., 100., 200., 120.]];
        assert_eq!(mask_bounds(&masks, 4.), mask_bounds(&masks, 0.1));
        assert_eq!(mask_bounds(&masks, 0.05), [60., 60., 240., 160.]);
    }

    #[test]
    fn clipped_edit_previews_keep_the_full_pixel_grid_at_page_edges() {
        let bytes = edit_benchmark::load_pdf::report(1, 128);
        let renderer = viewer::PageRenderer::new(&bytes).unwrap();
        for scale in [0.733, 1.25, 3.062] {
            let ([w, h], pixels) = renderer.render(0, scale).unwrap();
            for bounds in [
                [-5., -1., 182., 88.], // Includes the text at the top.
                [0., 268., 177.1, 488.2],
                [214.4, 212.7, 401., 505.],
                [31., 25., 395., 480.], // Large enough to keep the whole bitmap.
            ] {
                let ([left, top, right, bottom], patch) =
                    renderer.render_region(0, scale, bounds).unwrap();
                let x = (left * w as f32 / 400.).round() as usize;
                let y = (top * h as f32 / 500.).round() as usize;
                assert_eq!(
                    x + patch.width(),
                    (right * w as f32 / 400.).round() as usize
                );
                assert_eq!(
                    y + patch.height(),
                    (bottom * h as f32 / 500.).round() as usize
                );
                for (i, row) in patch.as_raw().chunks_exact(patch.width() * 4).enumerate() {
                    let start = ((y + i) * w + x) * 4;
                    assert!(
                        row == &pixels[start..start + row.len()],
                        "{scale} {bounds:?} row {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn zoomed_multiline_patch_matches_full_page_pixels() {
        let bytes = edit_benchmark::load_pdf::report(1, 128);
        let renderer = viewer::PageRenderer::new(&bytes).unwrap();
        let lines = [[39.4, 44.1, 155.6, 69.3], [32.6, 70., 202.1, 83.7]];
        let scan = [[142.2, 271., 216.4, 286.7], [107., 299.5, 250.5, 326.]];
        for scale in [1., 1.531, 3.062] {
            let (size, pixels) = renderer.render(0, scale).unwrap();
            for masks in [&lines, &scan] {
                let wanted = mask_bounds(masks, scale);
                let ([left, top, right, bottom], patch) =
                    renderer.render_region(0, scale, wanted).unwrap();
                assert!(left <= wanted[0] && top <= wanted[1]);
                assert!(right >= wanted[2] && bottom >= wanted[3]);
                assert!(patch.pixels.len() * 10 < size[0] * size[1]);
                let x = (left * size[0] as f32 / 400.).round() as usize;
                let y = (top * size[1] as f32 / 500.).round() as usize;
                assert!(patch.pixels.iter().any(|p| *p != Color32::WHITE));
                for (i, row) in patch.as_raw().chunks_exact(patch.width() * 4).enumerate() {
                    let offset = ((y + i) * size[0] + x) * 4;
                    assert!(
                        row == &pixels[offset..offset + row.len()],
                        "pixel mismatch at zoom {scale} row {i}, region {wanted:?}"
                    );
                }
            }
        }
    }
}
