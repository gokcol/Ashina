//! Keep the last live layout on screen until a committed page replaces it.
use super::*;
use text_block::NativeBackground;

const MAX_BACKGROUND_BYTES: usize = 24 * 1024 * 1024;
type Background = mpsc::Receiver<Arc<NativeBackground>>;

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

    pub(super) fn texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if let Some(rx) = &self.rx {
            let image = match rx.try_recv() {
                Ok(image) => image,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            self.rx = None;
            self.texture = image.map(|image| {
                ctx.load_texture("erased_block_page", image, egui::TextureOptions::LINEAR)
            });
        }
        self.texture.as_ref().map(TextureHandle::id)
    }
}

pub(super) fn render_background(
    bytes: &[u8],
    page: u32,
    selection: text_block::Selection,
    scale: f32,
    send: Option<mpsc::Sender<Arc<NativeBackground>>>,
) -> anyhow::Result<egui::ColorImage> {
    let render = |bytes: &[u8]| -> anyhow::Result<_> {
        let (size, rgba) = viewer::render_page(bytes, page as usize - 1, scale)?;
        Ok(egui::ColorImage::from_rgba_premultiplied(size, &rgba))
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
            paint_masks(&painter, clean, page_rect, &block.masks, screen);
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
    texture: egui::TextureId,
    page_rect: Rect,
    masks: &[[f32; 4]],
    screen: impl Fn([f32; 4]) -> Rect,
) {
    let uv = egui::emath::RectTransform::from_to(
        page_rect,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
    );
    for mask in masks {
        let r = screen(*mask).expand(2.);
        painter.image(texture, r, uv.transform_rect(r), Color32::WHITE);
    }
}
