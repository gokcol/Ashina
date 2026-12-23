//! Live, display-only transforms for images embedded in the page content.
use super::*;

pub(super) struct Layers {
    pub(super) key: (Key, usize),
    pending: mpsc::Receiver<content::ImageDragLayers>,
    ready: Option<([f32; 4], TextureHandle, TextureHandle)>,
}

impl Layers {
    pub(super) fn start(
        ctx: &egui::Context,
        source: Arc<[u8]>,
        key: (Key, usize),
        image: &content::ImageObject,
        scale: f32,
    ) -> Self {
        let (tx, pending) = mpsc::channel();
        let wake = ctx.clone();
        let page = key.0.2;
        let image = image.clone();
        let scale = scale * ctx.pixels_per_point();
        std::thread::spawn(move || {
            if let Ok(Ok(layers)) = std::panic::catch_unwind(|| {
                content::image_drag_layers(&source, page as u32 + 1, &image, scale)
            }) && tx.send(layers).is_ok()
            {
                wake.request_repaint();
            }
        });
        Self {
            key,
            pending,
            ready: None,
        }
    }
}

/// Reserve space below live annotations, then fill it after handling this frame's
/// pointer events. The image, outline and handles all use the very same transform.
pub(in crate::desktop) struct ImageLayer {
    painter: egui::Painter,
    back: egui::layers::ShapeIdx,
    front: egui::layers::ShapeIdx,
    page_rect: Rect,
    scale: f32,
}

impl ImageLayer {
    pub(in crate::desktop) fn reserve(ui: &egui::Ui, page_rect: Rect, scale: f32) -> Self {
        let painter = ui
            .painter()
            .with_clip_rect(page_rect.intersect(ui.clip_rect()));
        Self {
            back: painter.add(egui::Shape::Noop),
            front: painter.add(egui::Shape::Noop),
            painter,
            page_rect,
            scale,
        }
    }

    pub(in crate::desktop) fn paint(self, state: &mut ContentState, tab: &Tab, page: usize) {
        let Some(g) = state.image_gesture.as_mut().or(state.image_drop.as_mut()) else {
            return;
        };
        if g.key.0 != tab.id || g.key.2 != page || !g.changed() {
            return;
        }
        let Some(layers) = &mut state.image_layers else {
            return;
        };
        let painter = self.painter;
        let screen = |[x, y, x1, y1]: [f32; 4]| {
            Rect::from_min_max(
                self.page_rect.min + vec2(x, y) * self.scale,
                self.page_rect.min + vec2(x1, y1) * self.scale,
            )
        };
        if let Ok(images) = layers.pending.try_recv() {
            let load = |image: egui::ColorImage| {
                painter
                    .ctx()
                    .load_texture("image_drag", image, egui::TextureOptions::LINEAR)
            };
            layers.ready = Some((
                images.background_rect,
                load(images.background),
                load(images.foreground),
            ));
        }
        let unit = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        let mut target = screen(g.rect);
        let (texture, uv) = if let Some((cover, back, front)) = &layers.ready {
            painter.set(
                self.back,
                egui::Shape::image(back.id(), screen(*cover), unit, Color32::WHITE),
            );
            (front.id(), unit)
        } else {
            // Immediate feedback even on the very first movement, before the
            // worker has separated the foreground and the underlying content.
            let size = tab.pages[page];
            let wanted = viewer::raster_key(
                page,
                size,
                self.scale * painter.ctx().pixels_per_point(),
                false,
            );
            let Some(raster) = tab
                .rasters
                .iter()
                .filter(|(k, _)| k.page == page && !k.thumbnail)
                .min_by_key(|(k, _)| k.scale.abs_diff(wanted.scale))
                .map(|(_, r)| r)
                .or_else(|| tab.stale.get(&page))
            else {
                return;
            };
            let original = screen(g.original);
            let clipped = original.intersect(self.page_rect);
            if !clipped.is_positive() {
                return;
            }
            let map =
                |rect| egui::emath::RectTransform::from_to(rect, unit).transform_rect(clipped);
            target =
                egui::emath::RectTransform::from_to(unit, target).transform_rect(map(original));
            (raster.texture.id(), map(self.page_rect))
        };
        let mut mesh = egui::Mesh::with_texture(texture);
        mesh.add_rect_with_uv(target, uv, Color32::WHITE);
        if g.rotation != 0. {
            mesh.rotate(
                egui::emath::Rot2::from_angle(g.rotation.to_radians()),
                screen(g.rect).center(),
            );
        }
        painter.set(self.front, egui::Shape::mesh(mesh));
    }
}

impl ImageGesture {
    pub(super) fn changed(&self) -> bool {
        self.rect != self.original || self.rotation.abs() > 0.01
    }
}

impl ContentState {
    /// Called after page refresh has moved the previous texture to the stale
    /// cache, and after any newly rendered page has replaced that texture.
    pub(in crate::desktop) fn check_image_drag(&mut self, tab: Option<&Tab>, mode: editing::Mode) {
        let Some(layers) = &self.image_layers else {
            return;
        };
        let (key, ordinal) = layers.key;
        let current = tab.and_then(|t| Some((t.id, t.session.as_ref()?.revision(), t.page)));
        let keep = if let Some(g) = &self.image_drop {
            if let Some(revision) = g.committed {
                current == Some((key.0, revision, key.2))
                    && tab.is_some_and(|t| {
                        t.stale.contains_key(&key.2) && !t.render_errors.contains_key(&key.2)
                    })
            } else {
                current == Some(key) && self.busy && self.image_reselect.is_some()
            }
        } else {
            current == Some(key) && self.selected == Some(ordinal)
        };
        if !keep || mode != editing::Mode::Edit || !self.image_mode {
            self.image_layers = None;
            self.image_gesture = None;
            self.image_drop = None;
        }
    }
}
