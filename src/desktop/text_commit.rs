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

impl InlineText {
    pub(super) fn native_preview(&self) -> bool {
        matches!(&self.target,InlineTarget::Block(b) if b.rotation==0. && b.transformed.is_none()
            && !b.selection.runs.is_empty() && b.selection.annotations.is_empty())
    }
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
