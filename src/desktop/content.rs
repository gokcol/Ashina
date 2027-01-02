//! Native content inspector, AcroForm panel, and local conversion workflows.
use super::*;
use mypdf_milestone0::{
    annotations::PreparedDocument,
    content,
    convert::{self, Format},
    document, form_design, forms, text_block, text_order,
    text_style::{self, Alignment, TextFormat},
};

#[path = "context_menu.rs"]
pub(super) mod context;
#[path = "text_formatting.rs"]
mod formatting;
#[path = "image_drag.rs"]
mod image_drag;
#[path = "text_overflow.rs"]
mod overflow;
#[path = "text_commit.rs"]
mod text_commit;
pub(super) use image_drag::ImageLayer;
#[path = "image_effects.rs"]
mod image_effects;
#[path = "link_tool.rs"]
mod link_tool;
#[path = "image_region.rs"]
mod region;
#[path = "script_preview.rs"]
pub(super) mod script_preview;
pub(super) use context::{page_menu, smart_select};

type Key = (u64, u64, usize);
#[derive(Clone, PartialEq, Debug)]
enum InlineTarget {
    Run(usize),
    Annotation(String),
    Block(Box<BlockDraft>),
}
#[derive(Clone, PartialEq, Debug)]
struct TextFit {
    text: String,
    spans: Vec<mypdf_milestone0::rich_text::Span>,
    width: f32,
    height: f32,
    origins: Vec<mypdf_milestone0::rich_text::LineLayout>,
    measure: overflow::Measurement,
    widths: mypdf_milestone0::unicode_text::WordWidths,
    checked: Option<(overflow::Placement, Option<overflow::Warning>)>,
    // Only block editing also measures the unscaled egui layout.
    layout: Option<(f32, Alignment, f32)>,
}
#[derive(Clone, PartialEq, Debug)]
struct BlockDraft {
    rotation: f32,
    initial_rotation: f32,
    fit: Option<TextFit>,
    transformed: Option<mypdf_milestone0::annotations::Annotation>,
    selection: text_block::Selection,
    masks: Vec<[f32; 4]>,
    spans: Vec<mypdf_milestone0::rich_text::Span>,
    styled_text: String,
    selected_chars: Option<std::ops::Range<usize>>,
    initial_spans: Vec<mypdf_milestone0::rich_text::Span>,
    font: usize,
    alignment: Alignment,
    initial_alignment: Alignment,
    /// Font, size, color and right edge when the block opened.
    initial: (usize, f32, [f32; 3], f32, f32),
    initial_origin: [f32; 2],
    layout: Vec<mypdf_milestone0::rich_text::LineLayout>,
    preserve_layout: bool,
    initial_layout: Vec<mypdf_milestone0::rich_text::LineLayout>,
}
impl BlockDraft {
    // A round trip through screen coordinates can leave sub-pixel rounding
    // differences. They must not turn a cancelled move into a PDF rewrite.
    fn placement_changed(&self, [x, y, right, _]: [f32; 4]) -> bool {
        (x - self.initial_origin[0]).abs() > 0.001
            || (y - self.initial_origin[1]).abs() > 0.001
            || (right - self.initial.3).abs() > 0.001
    }

    // Measuring a moved block for overlap must not reformat it on the next frame.
    fn needs_layout(&self, text_changed: bool, [x, y, r, b]: [f32; 4]) -> bool {
        text_changed
            || self.rotation != self.initial_rotation
            || self.spans != self.initial_spans
            || self.layout != self.initial_layout
            || self.alignment != self.initial_alignment
            || self.preserve_layout == self.layout.is_empty()
            || ((r - x) - (self.initial.3 - self.initial_origin[0])).abs() > 0.001
            || ((b - y) - (self.initial.4 - self.initial_origin[1])).abs() > 0.001
    }
}
#[derive(Clone)]
struct InlineText {
    key: Key,
    target: InlineTarget,
    geometry: Option<document::RunLayout>,
    original: String,
    text: String,
    rect: [f32; 4],
    size: f32,
    color: [f32; 3],
    font: String,
    focus: bool,
}
struct ImageGesture {
    key: Key,
    ordinal: usize,
    start: egui::Pos2,
    original: [f32; 4],
    rect: [f32; 4],
    rotation: f32,
    handle: i8,
    committed: Option<u64>,
}
impl InlineText {
    fn layer_preview(&self) -> Option<mypdf_milestone0::annotations::Annotation> {
        let InlineTarget::Block(block) = &self.target else {
            return None;
        };
        let mut a = block.transformed.clone().unwrap_or_else(|| {
            mypdf_milestone0::annotations::Annotation::new(
                self.key.2,
                self.rect,
                mypdf_milestone0::annotations::Kind::Text {
                    text: String::new(),
                },
                Default::default(),
            )
        });
        a.rotation = block.rotation;
        a.rect = self.rect;
        a.kind = mypdf_milestone0::annotations::Kind::Text {
            text: self.text.clone(),
        };
        a.style.font_size = self.size;
        a.style.color = self.color;
        a.object.text = Some(mypdf_milestone0::text_layer::TextLayer {
            base_size: self.size,
            base_color: self.color,
            spans: block.spans.clone(),
            alignment: block.alignment,
        });
        Some(a)
    }

    fn transformed_preview(&self) -> Option<mypdf_milestone0::annotations::Annotation> {
        let InlineTarget::Block(block) = &self.target else {
            return None;
        };
        (block.rotation.rem_euclid(360.) != 0.
            || block
                .transformed
                .as_ref()
                .is_some_and(|a| a.flip_x || a.flip_y))
        .then(|| self.layer_preview())
        .flatten()
    }

    /// Fit transformed text before painting and before a same-frame commit.
    fn fit_transformed_text(&mut self, ctx: &egui::Context) {
        let InlineTarget::Block(block) = &mut self.target else {
            return;
        };
        if block.preserve_layout && block.rotation == 0. {
            return;
        }
        if block.styled_text != self.text {
            block.spans =
                mypdf_milestone0::rich_text::edited(&block.styled_text, &self.text, &block.spans);
            block.styled_text.clone_from(&self.text);
        }
        if !block.needs_layout(self.text != self.original, self.rect) {
            return;
        }
        let width = self.rect[2] - self.rect[0];
        // Moving a block changes its origin but neither its wrapping nor its height.
        // Include display density, since egui rounds text to physical pixels.
        let layout = (self.size, block.alignment, ctx.pixels_per_point());
        let cached = block.fit.as_ref().filter(|fit| {
            fit.layout == Some(layout)
                && fit.text == self.text
                && fit.spans == block.spans
                && (fit.width - width).abs() <= 0.001
        });
        let mut preview = None;
        let required = if let Some(fit) = cached {
            fit.height
        } else {
            let Some(a) = self.layer_preview() else {
                return;
            };
            let galley = annotation_render::layer_layout(ctx, &a, &self.text, 1.);
            let InlineTarget::Block(block) = &mut self.target else {
                return;
            };
            let mut fit = TextFit::measure(&self.text, width, &block.spans, &[], block.fit.take());
            let height = text_layout_height(&galley, 1., self.size).max(fit.height);
            fit.height = height;
            fit.layout = Some(layout);
            block.fit = Some(fit);
            preview = Some(a);
            height
        };
        if (required - (self.rect[3] - self.rect[1])).abs() < 0.01 {
            return;
        }
        let Some(mut a) = preview.or_else(|| self.layer_preview()) else {
            return;
        };
        // Growing around the rotation center would shift the first line.
        // Translate the enlarged local box to retain its painted origin.
        let origin = a.rotated([a.rect[0], a.rect[1]]);
        a.rect[3] = a.rect[1] + required;
        let grown_origin = a.rotated([a.rect[0], a.rect[1]]);
        for i in 0..4 {
            a.rect[i] += origin[i % 2] - grown_origin[i % 2];
        }
        self.rect = a.rect;
    }

    fn bounds(&self) -> [f32; 4] {
        self.transformed_preview().map_or(self.rect, |a| a.bounds())
    }

    /// Whether committing would change the document. An untouched block is
    /// closed as it is rather than rewritten with uniform formatting.
    fn changed(&self) -> bool {
        self.text != self.original
            || matches!(&self.target, InlineTarget::Block(b)
                if b.placement_changed(self.rect) || b.needs_layout(false, self.rect))
    }
}

pub(super) struct Inspection {
    pub(super) key: Key,
    guides: mypdf_milestone0::form_detect::PageGuides,
    text: Result<Vec<document::TextRun>, String>,
    images: Result<Vec<content::ImageObject>, String>,
    pub(super) fields: Result<Vec<forms::Field>, String>,
    /// Every field of the document, as the form designer sees it.
    pub(super) designed: Result<Vec<mypdf_milestone0::form_design::Designed>, String>,
}
struct AppliedChange {
    id: u64,
    revision: u64,
    document: PreparedDocument,
    appearance: Option<image_effects::Applied>,
    note: Option<String>,
    recorded: Option<mypdf_milestone0::automation::Step>,
    field_input: Option<(lopdf::ObjectId, String)>,
}
type Change = Result<AppliedChange, String>;
type Output = Result<(String, Option<PathBuf>), String>;
#[derive(Clone)]
pub(super) enum Edit {
    AddLink(navigation::Link),
    Metadata(mypdf_milestone0::properties::Metadata),
    Navigation {
        bookmarks: Option<Vec<mypdf_milestone0::navigation_edit::Bookmark>>,
        labels: Option<Vec<mypdf_milestone0::navigation_edit::LabelRule>>,
    },
    AddText {
        spans: Vec<mypdf_milestone0::rich_text::Span>,
        page: u32,
        text: String,
        rect: [f32; 4],
        size: f32,
        color: [f32; 3],
        format: TextFormat,
    },
    Text {
        page: u32,
        ordinal: usize,
        original: String,
        replacement: String,
    },
    DetachTable {
        page: u32,
        table: mypdf_milestone0::tables::Table,
    },
    TableWrite {
        page: u32,
        table: mypdf_milestone0::tables::Table,
    },
    TableDelete {
        page: u32,
        table: mypdf_milestone0::tables::Table,
    },
    TableCells {
        page: u32,
        table: mypdf_milestone0::tables::Table,
        base: mypdf_milestone0::tables::Table,
    },
    Block {
        rotation: Option<f32>,
        original_operator: Option<text_commit::OriginalOperator>,
        page: u32,
        block: text_block::Replacement,
    },
    ImageAppearance(image_effects::Apply),
    Image {
        page: u32,
        index: usize,
        edit: content::ImageEdit,
    },
    Field {
        id: lopdf::ObjectId,
        value: String,
    },
    HeaderFooter(mypdf_milestone0::header_footer::Stamp),
    RemoveHeaderFooter(Vec<mypdf_milestone0::header_footer::Kind>),
    Redact {
        areas: Vec<mypdf_milestone0::redact::Area>,
        options: mypdf_milestone0::redact::Options,
    },
    Flatten {
        dpi: f32,
    },
    AddField {
        page: usize,
        rect: [f32; 4],
        kind: mypdf_milestone0::form_design::FieldType,
        properties: mypdf_milestone0::form_design::Properties,
    },
    UpdateField {
        field: lopdf::ObjectId,
        widget: lopdf::ObjectId,
        properties: mypdf_milestone0::form_design::Properties,
    },
    PlaceField {
        widget: lopdf::ObjectId,
        rect: [f32; 4],
    },
    RemoveField {
        field: lopdf::ObjectId,
        widget: Option<lopdf::ObjectId>,
    },
    FieldImage {
        field: lopdf::ObjectId,
        image: Vec<u8>,
    },
    ClearForm,
    FlattenForm,
    DetectFields,
    TabOrder(mypdf_milestone0::form_design::TabOrder),
    ImportFormData {
        data: Vec<u8>,
        format: mypdf_milestone0::form_data::DataFormat,
    },
    InsertLayout {
        page: usize,
        rect: [f32; 4],
        layout: mypdf_milestone0::form_layout::Layout,
    },
    ReduceSize(super::shrink::Prepared),
    Watermark(mypdf_milestone0::watermark::Watermark),
    RemoveWatermarks,
    RecognizeText(Arc<super::recognize::Progress>),
    /// Fill fields with the saved details.
    FillDetails(Vec<mypdf_milestone0::form_profile::Suggestion>),
}
pub(super) enum AfterText {
    Save(u64, super::save::Intent),
    SaveBatch(super::save::Purpose),
    Close(Option<u64>),
    Undo(u64, usize),
    PasteImage(u64, clipboard::Clip),
}
#[derive(Debug)]
struct ImageReselect {
    source: Key,
    index: usize,
    /// Set to the committed revision before restoring this image selection.
    revision: Option<u64>,
    resolved: bool,
    replaced: bool,
    ordinal: usize,
    name: String,
    rect: [f32; 4],
}

pub(super) struct ContentState {
    pub(super) link: Option<link_tool::LinkTool>,
    pub(super) hide_guides: bool,
    pub(super) context: context::State,
    change_page: usize,
    change_name: &'static str,
    pub(super) after_text: Option<AfterText>,
    existing: Option<InlineText>,
    next_existing: Option<InlineText>,
    pending_text_hit: Option<(Key, [f32; 2])>,
    replacing_text: bool,
    text_drop: Option<(u64, InlineText)>,
    add_after_existing: Option<(u64, usize)>,
    pub(super) area_mode: bool,
    marquee: Option<(Key, egui::Pos2)>,
    pub(super) table_selection: Option<(Key, [f32; 4])>,
    selection_hint: Option<String>,
    pub(super) key: Option<Key>,
    pub add_target: Option<(u64, usize)>,
    new_text: String,
    new_styled_text: String,
    new_spans: Vec<mypdf_milestone0::rich_text::Span>,
    new_selection: Option<std::ops::Range<usize>>,
    show_text_inspector: bool,
    focus_new_text: bool,
    new_rect: [f32; 4],
    new_fit: Option<TextFit>,
    pub(super) layout_guides: bool,
    new_initial_rect: Option<[f32; 4]>,
    new_size: f32,
    // Fit font applies to this placement. Keep the original size for the
    // next placement unless the user subsequently sets a different size.
    fitted_size: Option<(f32, f32)>,
    new_color: [f32; 3],
    new_font: usize,
    new_alignment: Alignment,
    new_placed: bool,
    pub(super) new_commit: bool,
    text_owns_pointer: bool,
    inserting_text: bool,
    pub(super) exit_text_tool: bool,
    next_text: Option<(u64, usize, [f32; 2])>,
    pub(super) loading: bool,
    pub(super) inspection: Option<Inspection>,
    selected: Option<usize>,
    /// Keep a keyboard-moved image selected after its fresh inspection arrives.
    image_reselect: Option<ImageReselect>,
    image_nudge_delta: [f32; 2],
    image_effects: Option<image_effects::EmbeddedEffects>,
    adjustments: image_effects::Adjustments,
    image_layers: Option<image_drag::Layers>,
    image_gesture: Option<ImageGesture>,
    // Hold the final pose while the original page texture is still on screen.
    image_drop: Option<ImageGesture>,
    image_transform: Option<(Key, usize, content::ImageEdit)>,
    region: region::State,
    pub image_mode: bool,
    /// Another tool (Redact) owns the page overlay.
    pub(super) paused: bool,
    rect: [f32; 4],
    pub busy: bool,
    /// Owned by the UI as well as the worker so closing the app cancels OCR.
    recognition: Option<Arc<super::recognize::Progress>>,
    tx: mpsc::Sender<Change>,
    rx: mpsc::Receiver<Change>,
    inspect_tx: mpsc::Sender<Inspection>,
    inspect_rx: mpsc::Receiver<Inspection>,
    output_tx: mpsc::Sender<Output>,
    output_rx: mpsc::Receiver<Output>,
    format: Format,
    image_format: Format,
    range: String,
    dpi: f32,
    erased: Option<Erased>,
}
impl Drop for ContentState {
    fn drop(&mut self) {
        if let Some(progress) = &self.recognition {
            progress.cancellation.cancel();
        }
    }
}
/// The page rendered without the words an open block replaces, so the editor
/// hides only those words and keeps backgrounds, lines and boxes around them.
struct Erased {
    prepared: Option<text_commit::Prepared>,
    key: Key,
    masks: Vec<[f32; 4]>,
    rx: Option<mpsc::Receiver<Option<text_commit::Patch>>>,
    texture: Option<([f32; 4], TextureHandle)>,
}
impl ContentState {
    pub(super) fn active_text_layer(&self, tab: &Tab, page: usize) -> Option<&str> {
        let draft = self.existing.as_ref()?;
        if self.paused || draft.key != (tab.id, tab.session.as_ref()?.revision(), page) {
            return None;
        }
        let InlineTarget::Block(block) = &draft.target else {
            return None;
        };
        Some(block.transformed.as_ref()?.id.as_str())
    }

    pub(super) fn finish_image_save(&mut self, tab: u64, revision: u64) {
        self.adjustments.saved(tab, revision);
        if self
            .image_effects
            .as_ref()
            .is_some_and(|e| e.saved_by(tab, revision))
        {
            self.image_effects = None;
        }
    }

    fn appearance_committed(&mut self, change: image_effects::Applied, revision: u64) {
        let (key, index, options) = (change.key, change.index, change.options);
        self.adjustments.record(change, revision);
        if let Some(effects) = &mut self.image_effects
            && effects.key == (key, index)
        {
            effects.committed(revision, options);
        }
        // A replacement keeps this Do operator but gets a fresh XObject name.
        // Never pull focus back if the user has already selected something else.
        if self.image_mode
            && let Some(ordinal) = self.selected
            && let Some(info) = self.inspection.as_ref().filter(|i| i.key == key)
            && let Ok(images) = &info.images
            && let Some(image) = images.get(ordinal).filter(|image| image.index == index)
        {
            self.image_reselect = Some(ImageReselect {
                source: key,
                index,
                revision: Some(revision),
                resolved: false,
                replaced: true,
                ordinal,
                name: image.name.clone(),
                rect: image.rect,
            });
        }
    }

    pub(super) fn image_nudge_pending(&self, tab: u64) -> bool {
        self.image_reselect
            .as_ref()
            .is_some_and(|target| target.source.0 == tab)
    }

    /// A completed move may be waiting for a fresh selection without any
    /// further changes. Only additional arrow presses need a save/close guard.
    pub(super) fn queued_image_move(&self) -> Option<u64> {
        self.image_reselect
            .as_ref()
            .filter(|_| self.image_nudge_delta != [0.; 2])
            .map(|target| target.source.0)
    }

    pub(super) fn queue_image_nudge(&mut self, tab: u64, delta: [f32; 2]) {
        if self.image_nudge_pending(tab) {
            self.image_nudge_delta[0] += delta[0];
            self.image_nudge_delta[1] += delta[1];
        }
    }
    pub(super) fn name_pending_change(&mut self, name: &'static str) {
        self.change_name = name;
    }

    fn next_text_size(&self) -> f32 {
        match self.fitted_size {
            Some((original, fitted)) if self.new_size == fitted => original,
            _ => self.new_size,
        }
    }

    pub(super) fn text_defaults(&self) -> mypdf_milestone0::workflows::TextDefaults {
        mypdf_milestone0::workflows::TextDefaults {
            font: text_style::fonts()
                .get(self.new_font)
                .map_or(String::new(), |f| f.ui_name()),
            size: self.next_text_size(),
            color: self.new_color,
        }
    }
    pub(super) fn apply_text_defaults(
        &mut self,
        style: &mypdf_milestone0::workflows::TextDefaults,
    ) {
        if style.size.is_finite() {
            self.fitted_size = None;
            self.new_size = style.size.clamp(6., 144.);
        }
        if style
            .color
            .iter()
            .all(|v| v.is_finite() && (0. ..=1.).contains(v))
        {
            self.new_color = style.color;
        }
        if let Some(i) = text_style::fonts()
            .iter()
            .position(|f| f.ui_name() == style.font)
        {
            self.new_font = i;
        }
    }

    pub(super) fn release_tab(&mut self, id: u64) {
        self.finish_image_save(id, u64::MAX);
        if self.erased.as_ref().is_some_and(|e| e.key.0 == id) {
            self.erased = None;
        }
        if self.text_drop.as_ref().is_some_and(|(_, d)| d.key.0 == id) {
            self.text_drop = None;
        }
        if self.key.is_some_and(|key| key.0 == id) {
            self.key = None;
            self.inspection = None;
            self.loading = false;
            self.selected = None;
            self.image_layers = None;
            self.image_gesture = None;
            self.image_drop = None;
            self.image_transform = None;
        }
        if self
            .existing
            .as_ref()
            .is_some_and(|draft| draft.key.0 == id)
        {
            self.existing = None;
        }
        if self
            .next_existing
            .as_ref()
            .is_some_and(|draft| draft.key.0 == id)
        {
            self.next_existing = None;
        }
        if self.pending_text_hit.is_some_and(|(key, _)| key.0 == id) {
            self.pending_text_hit = None;
        }
        if self.add_target.is_some_and(|target| target.0 == id) {
            self.clear_new_text();
            self.add_target = None;
            self.new_placed = false;
            self.new_commit = false;
        }
    }

    pub(super) fn set_layout_guides(&mut self, enabled: bool) {
        self.layout_guides = enabled;
        self.key = None;
        self.inspection = None;
    }
    /// Read the inline editor's selection without committing or changing it.
    pub(super) fn selected_translation_text(
        &self,
        ctx: &egui::Context,
        active: Key,
    ) -> Option<String> {
        let (text, id) = if let Some(draft) = &self.existing {
            if draft.key != active {
                return None;
            }
            (
                &draft.text,
                egui::Id::new((draft.key.0, draft.key.2, "inline_existing_text")),
            )
        } else if self.new_placed {
            let (tab, page) = self.add_target?;
            if (tab, page) != (active.0, active.2) {
                return None;
            }
            (
                &self.new_text,
                egui::Id::new((tab, page, "inline_new_text")),
            )
        } else {
            return None;
        };
        let state = egui::text_edit::TextEditState::load(ctx, id)?;
        let range = state.cursor.char_range()?.as_sorted_char_range();
        if range.is_empty() {
            return None;
        }
        let selected: String = text.chars().skip(range.start).take(range.len()).collect();
        (!selected.trim().is_empty()).then_some(selected)
    }
    /// Capture the source block's page geometry together with a translation.
    /// Never infer it later from whichever editor or page happens to be active.
    pub(super) fn translation_anchor(&self, ctx: &egui::Context, active: Key) -> Option<[f32; 4]> {
        self.selected_translation_text(ctx, active)?;
        if let Some(draft) = &self.existing {
            Some(draft.rect)
        } else {
            let [x, y, width, height] = self.new_rect;
            Some([x, y, x + width, y + height])
        }
    }
    /// A note attached to a managed text object must respect its locked state.
    pub(super) fn translation_source_object(
        &self,
        ctx: &egui::Context,
        active: Key,
    ) -> Option<String> {
        self.selected_translation_text(ctx, active)?;
        match &self.existing.as_ref()?.target {
            InlineTarget::Annotation(id) => Some(id.clone()),
            _ => None,
        }
    }
    // Insert places one block. Leave the tool only after its write succeeds.
    fn arm_text_insertion(&mut self, target: (u64, usize)) {
        self.add_target = Some(target);
        self.new_placed = false;
        self.clear_new_text();
        self.exit_text_tool = true;
    }

    fn clear_new_text(&mut self) {
        self.new_size = self.next_text_size();
        self.fitted_size = None;
        self.new_text.clear();
        self.new_styled_text.clear();
        self.new_spans.clear();
        self.new_selection = None;
        self.new_initial_rect = None;
        self.new_fit = None;
    }
    fn sync_new_styles(&mut self) {
        let fallback = formatting::span(
            self.new_font,
            self.new_size,
            self.new_color,
            self.new_text.len(),
        );
        formatting::sync(
            &self.new_text,
            &mut self.new_styled_text,
            &mut self.new_spans,
            fallback,
        );
    }
    fn fit_new_text_height(&mut self, galley: &egui::Galley, scale: f32, page_height: f32) {
        let pdf_height = cached_text_height(
            &mut self.new_fit,
            &self.new_text,
            &self.new_spans,
            self.new_rect[2],
            &[],
        );
        let required = text_layout_height(galley, scale, self.new_size).max(pdf_height);
        self.new_rect[3] = required.min((page_height - self.new_rect[1]).max(0.));
    }
    fn match_surrounding(&mut self) -> bool {
        let Some(info) = self
            .inspection
            .as_ref()
            .filter(|i| self.add_target == Some((i.key.0, i.key.2)))
        else {
            return false;
        };
        let Ok(runs) = &info.text else {
            return false;
        };
        let point = [self.new_rect[0], self.new_rect[1] + self.new_size / 2.];
        let Some(run) = runs
            .iter()
            .filter(|r| !r.text.trim().is_empty() && (1. ..=500.).contains(&r.size))
            .filter_map(|r| {
                r.rect
                    .filter(|b| b.iter().all(|v| v.is_finite()) && b[0] <= b[2] && b[1] <= b[3])
                    .map(|b| {
                        let dx = (point[0] - point[0].clamp(b[0], b[2])).abs();
                        let dy = (point[1] - point[1].clamp(b[1], b[3])).abs();
                        (r, dx.hypot(dy))
                    })
            })
            .filter(|(_, d)| *d <= 120.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(r, _)| r)
        else {
            return false;
        };
        if let Some(index) = text_style::pdf_face_index(&run.base_font) {
            self.new_font = index;
        }
        self.new_size = run.size.clamp(6., 144.);
        self.new_color = run.color;
        self.new_spans = if self.new_text.is_empty() {
            vec![]
        } else {
            vec![formatting::span(
                self.new_font,
                self.new_size,
                self.new_color,
                self.new_text.len(),
            )]
        };
        self.new_styled_text = self.new_text.clone();
        true
    }
    fn text_font(&self, size: f32) -> FontId {
        FontId::new(
            size,
            text_style::fonts()
                .get(self.new_font)
                .map(|f| egui::FontFamily::Name(f.ui_name().into()))
                .unwrap_or(egui::FontFamily::Proportional),
        )
    }
    /// Open Add text in the middle of the page with pasted words, ready to place.
    pub(super) fn paste_new_text(&mut self, id: u64, page: usize, size: PageSize, text: String) {
        self.image_mode = false;
        self.area_mode = false;
        self.place_text(id, page, [size.width / 2. - 120., size.height / 2.], size);
        let lines = text.lines().count().max(1) as f32;
        self.new_rect[3] = (lines * self.new_size * 1.3)
            .max(self.new_rect[3])
            .min(size.height - self.new_rect[1]);
        self.new_text = text;
    }
    fn place_text(&mut self, id: u64, page: usize, point: [f32; 2], size: PageSize) {
        self.add_target = Some((id, page));
        self.new_placed = true;
        self.clear_new_text();
        let x = point[0].clamp(0., (size.width - 10.).max(0.));
        let w = 240_f32.min(size.width - x);
        let h = (self.new_size * 1.3).min(size.height);
        // The I-beam click anchors the first line's center, not the top of its
        // line box. Keep the same page-space rectangle for editing and saving.
        let top = point[1] - self.new_size * 1.3 / 2.;
        self.new_rect = [x, top.clamp(0., (size.height - h).max(0.)), w, h];
        self.new_initial_rect = Some(self.new_rect);
        self.focus_new_text = true;
        self.show_text_inspector = true;
    }
    #[cfg(test)]
    pub(super) fn existing_preview(&mut self, id: u64) {
        if let Some(info) = &self.inspection
            && let Ok(runs) = &info.text
            && let Some((ordinal, run)) = runs
                .iter()
                .enumerate()
                .find(|(_, r)| r.text == document::ORIGINAL)
            && let Some(rect) = run.rect
        {
            self.existing = Some(InlineText {
                key: (id, info.key.1, info.key.2),
                target: InlineTarget::Run(ordinal),
                geometry: run.layout.clone(),
                original: run.text.clone(),
                text: document::REPLACEMENT.into(),
                rect,
                size: run.size,
                color: run.color,
                font: run.base_font.clone(),
                focus: true,
            });
        }
    }
    #[cfg(test)]
    pub(super) fn block_preview(&mut self, id: u64) {
        if let Some(info) = &self.inspection
            && let Ok(runs) = &info.text
        {
            let items = runs
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.text == document::ORIGINAL || r.text == document::TURKISH_ORIGINAL
                })
                .filter_map(|(ordinal, run)| {
                    Some(InlineText {
                        key: (id, info.key.1, info.key.2),
                        target: InlineTarget::Run(ordinal),
                        geometry: run.layout.clone(),
                        original: run.text.clone(),
                        text: run.text.clone(),
                        rect: run.rect?,
                        size: run.size,
                        color: run.color,
                        font: run.base_font.clone(),
                        focus: true,
                    })
                })
                .collect();
            self.existing = selected_block(
                items,
                [48., 140., 545., 260.],
                PageSize {
                    width: 595.,
                    height: 842.,
                },
            );
            self.area_mode = true;
        }
    }
    #[cfg(test)]
    pub(super) fn erased_ready(&self) -> bool {
        self.erased.as_ref().is_some_and(|e| e.rx.is_none())
    }
    #[cfg(test)]
    pub(super) fn text_preview(&mut self, id: u64) {
        self.add_target = Some((id, 0));
        self.new_placed = true;
        self.new_rect = [72., 170., 340., 100.];
        self.new_text = "Type directly on the page.\nMake it yours.".into();
        self.new_font = text_style::fonts()
            .iter()
            .position(|f| f.bold && !f.italic)
            .unwrap_or(0);
        self.new_size = 22.;
    }
    /// Decide ownership at press time, before any page handles input. A fast
    /// drag can deliver only a release at the new location, which egui may
    /// report as a click on a different page or outside the previous bounds.
    pub(super) fn track_text_pointer(
        &mut self,
        ui: &egui::Ui,
        tab: u64,
        layout: &reading::Layout,
        canvas: Rect,
    ) {
        if !self.text_editor_active() {
            self.text_owns_pointer = false;
            return;
        }
        let (press, active) = ui.input(|i| {
            (
                primary_press(i),
                i.pointer.primary_down() || i.pointer.primary_released(),
            )
        });
        if !active {
            self.text_owns_pointer = false;
            return;
        }
        let Some(pos) = press else { return };
        self.text_owns_pointer = false;
        let (page, [left, top, right, bottom], transformed) =
            if let Some(draft) = self.existing.as_ref().filter(|draft| draft.key.0 == tab) {
                let layer = draft.transformed_preview();
                (
                    draft.key.2,
                    layer.as_ref().map_or(draft.rect, |a| a.bounds()),
                    layer,
                )
            } else if let Some((_, page)) = self
                .add_target
                .filter(|(id, _)| *id == tab && self.new_placed)
            {
                let [x, y, w, h] = self.new_rect;
                (page, [x, y, x + w, y + h], None)
            } else {
                return;
            };
        if let Some(rect) = layout
            .rects
            .get(page)
            .filter(|_| layout.shown.contains(&page))
        {
            let page_rect = rect.translate(canvas.min.to_vec2());
            let bounds = Rect::from_min_max(
                page_rect.min + vec2(left, top) * layout.scale,
                page_rect.min + vec2(right, bottom) * layout.scale,
            );
            let handles = transformed.as_ref().map_or_else(
                || [bounds.left_center(), bounds.right_center()],
                |a| text_width_centers(a, page_rect, layout.scale),
            );
            self.text_owns_pointer = (bounds.expand(8.).contains(pos)
                || handles
                    .into_iter()
                    .any(|c| text_width_target(c).contains(pos)))
                && ui.clip_rect().contains(pos)
                && ui.ctx().layer_id_at(pos) == Some(ui.layer_id());
        }
    }

    /// A click away from the open text editor: keep changes, or close an
    /// untouched selection without rewriting anything.
    pub(super) fn click_outside(&mut self, tab: u64) {
        if self.busy || self.text_owns_pointer {
            return;
        }
        if self.existing.as_ref().is_some_and(|e| e.key.0 == tab)
            || (self.new_placed
                && self.add_target.is_some_and(|(id, _)| id == tab)
                && !self.new_text.trim().is_empty())
        {
            self.new_commit = true;
        }
        if self.new_placed
            && self.add_target.is_some_and(|(id, _)| id == tab)
            && self.new_text.trim().is_empty()
        {
            self.clear_new_text();
            self.new_placed = false;
        }
        self.pending_text_hit = None;
        if self.table_selection.is_some_and(|(key, _)| key.0 == tab) {
            self.table_selection = None;
            self.selection_hint = None;
        }
        self.selected = None;
        self.image_reselect = None;
        self.image_nudge_delta = [0.; 2];
        self.image_mode = false;
        self.context.clear_selection = Some(tab);
    }
    pub(super) fn interaction_page(&self, tab: u64) -> Option<usize> {
        self.pending_text_hit
            .filter(|(key, _)| key.0 == tab)
            .map(|(key, _)| key.2)
            .or_else(|| {
                self.existing
                    .as_ref()
                    .filter(|e| e.key.0 == tab)
                    .map(|e| e.key.2)
                    .or_else(|| {
                        self.context
                            .area_after_table
                            .filter(|v| v.0 == tab)
                            .map(|v| v.1)
                    })
                    .or_else(|| {
                        self.context
                            .select_after_text
                            .filter(|v| v.0 == tab)
                            .map(|v| v.1)
                    })
            })
    }
    pub(super) fn has_keyboard_selection(&self, tab: u64) -> bool {
        self.pending_text() == Some(tab)
            || self.add_target.is_some_and(|target| target.0 == tab)
            || self.selected.is_some()
            || self.table_selection.is_some_and(|(key, _)| key.0 == tab)
            || self.area_mode
            || self.region.active
    }
    pub(super) fn region_active(&self) -> bool {
        self.region.active
    }
    pub(super) fn cancel_table_handoff_tools(&mut self) {
        self.add_target = None;
        self.area_mode = false;
        self.marquee = None;
        self.region.active = false;
        self.region.drag = None;
        self.image_mode = false;
    }
    #[cfg(test)]
    pub(super) fn existing_text(&self) -> Option<&str> {
        self.existing.as_ref().map(|draft| draft.text.as_str())
    }
    pub(super) fn release_table_selection(&mut self) -> Option<(Key, [f32; 4])> {
        if self.existing.as_ref().is_some_and(|e| e.changed()) {
            return None;
        }
        let area = self.table_selection.take()?;
        self.existing = None;
        self.next_existing = None;
        self.new_commit = false;
        Some(area)
    }
    pub(super) fn selects_complete_table(&self, key: Key, rect: [f32; 4]) -> bool {
        let Some((selected_key, area)) = self.table_selection else {
            return false;
        };
        let contains = |outer: [f32; 4], inner: [f32; 4]| {
            inner[0] >= outer[0] - 3.
                && inner[1] >= outer[1] - 3.
                && inner[2] <= outer[2] + 3.
                && inner[3] <= outer[3] + 3.
        };
        selected_key == key
            && contains(area, rect)
            && self.existing.as_ref().is_some_and(|draft| {
                draft.key == key
                    && !draft.changed()
                    && matches!(&draft.target, InlineTarget::Block(block)
                        if block.masks.iter().all(|mask| contains(rect, *mask)))
            })
    }
    /// An empty, newly placed block is already an editor, even before it has
    /// any text to commit.
    pub(super) fn text_editor_active(&self) -> bool {
        self.existing.is_some() || (self.add_target.is_some() && self.new_placed)
    }
    pub(super) fn pending_text(&self) -> Option<u64> {
        if let Some(text) = &self.existing {
            return Some(text.key.0);
        }
        self.add_target
            .filter(|_| !self.new_text.trim().is_empty())
            .map(|(id, _)| id)
    }
    pub(super) fn has_pending_text_change(&self, tab: u64) -> bool {
        self.existing
            .as_ref()
            .is_some_and(|draft| draft.key.0 == tab && draft.changed())
            || self.add_target.is_some_and(|target| target.0 == tab)
                && !self.new_text.trim().is_empty()
    }
    /// Text-field Undo normally stays with typing. Once placement also changes,
    /// Undo needs the complete draft so it cannot silently leave the move behind.
    pub(super) fn placement_undo_owns_input(&self, ctx: &egui::Context, tab: u64) -> bool {
        let (placed, id) = if let Some(draft) = &self.existing {
            (
                draft.key.0 == tab
                    && matches!(&draft.target, InlineTarget::Block(block)
                    if block.placement_changed(draft.rect)),
                egui::Id::new((tab, draft.key.2, "inline_existing_text")),
            )
        } else if let Some((id, page)) = self.add_target {
            (
                id == tab
                    && !self.new_text.trim().is_empty()
                    && self
                        .new_initial_rect
                        .is_some_and(|initial| initial[..3] != self.new_rect[..3]),
                egui::Id::new((tab, page, "inline_new_text")),
            )
        } else {
            return false;
        };
        placed && (!ctx.wants_keyboard_input() || ctx.memory(|memory| memory.has_focus(id)))
    }
    /// Toolbar/history Undo must not act on an older document while an edit is
    /// still in place. Commit then undo atomically; failures retain the draft.
    pub(super) fn queue_text_undo(&mut self, tab: u64, redo: bool) -> bool {
        if !self.has_pending_text_change(tab) {
            if self
                .existing
                .as_ref()
                .is_some_and(|draft| draft.key.0 == tab)
            {
                self.existing = None;
                self.next_existing = None;
            }
            if self.add_target.is_some_and(|target| target.0 == tab) {
                self.clear_new_text();
                self.new_placed = false;
                self.add_target = None;
            }
            return false;
        }
        if !redo && self.after_text.is_none() {
            let page = self
                .existing
                .as_ref()
                .map(|draft| draft.key.2)
                .or_else(|| self.add_target.map(|(_, page)| page))
                .unwrap_or(0);
            self.after_text = Some(AfterText::Undo(tab, page));
            self.new_commit = true;
            self.next_existing = None;
            self.add_after_existing = None;
            self.next_text = None;
            self.exit_text_tool = true;
        }
        true
    }
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (inspect_tx, inspect_rx) = mpsc::channel();
        let (output_tx, output_rx) = mpsc::channel();
        Self {
            link: None,
            hide_guides: false,
            context: Default::default(),
            change_page: 0,
            change_name: "Edit PDF content",
            after_text: None,
            existing: None,
            next_existing: None,
            pending_text_hit: None,
            replacing_text: false,
            text_drop: None,
            add_after_existing: None,
            area_mode: false,
            marquee: None,
            table_selection: None,
            selection_hint: None,
            key: None,
            add_target: None,
            new_text: String::new(),
            new_styled_text: String::new(),
            new_spans: Vec::new(),
            new_selection: None,
            show_text_inspector: false,
            focus_new_text: false,
            new_rect: [48., 48., 300., 120.],
            new_fit: None,
            layout_guides: false,
            new_initial_rect: None,
            new_size: 18.,
            fitted_size: None,
            new_color: [0.13, 0.15, 0.2],
            new_font: 0,
            new_alignment: Alignment::Left,
            new_placed: false,
            new_commit: false,
            text_owns_pointer: false,
            inserting_text: false,
            exit_text_tool: false,
            next_text: None,
            loading: false,
            inspection: None,
            selected: None,
            image_reselect: None,
            image_nudge_delta: [0.; 2],
            image_effects: None,
            adjustments: Default::default(),
            image_layers: None,
            image_gesture: None,
            image_drop: None,
            image_transform: None,
            region: region::State::default(),
            image_mode: false,
            paused: false,
            rect: [0.; 4],
            busy: false,
            recognition: None,
            tx,
            rx,
            inspect_tx,
            inspect_rx,
            output_tx,
            output_rx,
            format: Format::Png,
            image_format: Format::Png,
            range: "1".into(),
            dpi: 144.,
            erased: None,
        }
    }
}
impl Viewer {
    fn undo_finished_text(&mut self, id: u64, page: usize, ctx: &egui::Context) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id)
            && let Some(session) = &mut tab.session
        {
            session.undo();
            // Release the editor's invisible focus so Redo routes to the document.
            ctx.memory_mut(|memory| {
                for editor in ["inline_existing_text", "inline_new_text"] {
                    memory.surrender_focus(egui::Id::new((id, page, editor)));
                }
            });
            self.status = Some((
                "Text edit undone • Redo restores your text and position".into(),
                false,
            ));
        }
    }
    // A failed edit must never leave a deferred Save, Close or selection
    // waiting to run on the next successful edit.
    fn cancel_queued_edit(&mut self, ctx: &egui::Context, restore_text: bool) {
        let state = &mut self.content;
        state.image_reselect = None;
        state.image_nudge_delta = [0.; 2];
        state.inserting_text = false;
        state.replacing_text = false;
        state.next_existing = None;
        state.add_after_existing = None;
        state.after_text = None;
        state.next_text = None;
        state.exit_text_tool = false;
        state.context.select_after_text = None;
        state.context.area_after_table = None;
        if restore_text
            && let Some((id, page)) = state
                .existing
                .as_ref()
                .map(|draft| (draft.key.0, draft.key.2))
                .or(state.add_target.filter(|_| state.new_placed))
            && let Some(index) = self.tabs.iter().position(|tab| tab.id == id)
        {
            self.active = index;
            self.home.visible = false;
            self.editor.mode = editing::Mode::Edit;
            state.image_mode = false;
            self.inspector = true;
            let tab = &mut self.tabs[index];
            if tab.page != page && page < tab.pages.len() {
                tab.jump(page);
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn content_events(&mut self, ctx: &egui::Context) {
        if let Some((key, ordinal, edit)) = self.content.image_transform.take()
            && !self.content.busy
            && let Some(tab) = self.tabs.get(self.active)
            && let Some(session) = &tab.session
            && (tab.id, session.revision(), tab.page) == key
            && let Some(image) = self
                .content
                .inspection
                .as_ref()
                .filter(|i| i.key == key)
                .and_then(|i| i.images.as_ref().ok())
                .and_then(|images| images.get(ordinal))
                .cloned()
        {
            let rect = match &edit {
                content::ImageEdit::Place(rect) => *rect,
                content::ImageEdit::Rotate(degrees) => {
                    use hayro::kurbo::{Affine, Rect};
                    let center = (
                        ((image.rect[0] + image.rect[2]) / 2.) as f64,
                        ((image.rect[1] + image.rect[3]) / 2.) as f64,
                    );
                    let geometry = mypdf_milestone0::annotations::page_geometry(&session.source);
                    let Ok(geometry) = geometry else { return };
                    let matrix = Affine::translate(center)
                        * Affine::rotate(f64::from(*degrees).to_radians())
                        * Affine::translate((-center.0, -center.1))
                        * Affine::new(geometry[key.2].1).inverse()
                        * Affine::new(image.matrix);
                    let bounds = matrix.transform_rect_bbox(Rect::new(0., 0., 1., 1.));
                    [
                        bounds.x0 as f32,
                        bounds.y0 as f32,
                        bounds.x1 as f32,
                        bounds.y1 as f32,
                    ]
                }
                _ => image.rect,
            };
            self.content.image_reselect = Some(ImageReselect {
                source: key,
                index: image.index,
                revision: None,
                resolved: false,
                replaced: false,
                ordinal,
                name: image.name,
                rect,
            });
            self.content_change(
                ctx,
                Edit::Image {
                    page: key.2 as u32 + 1,
                    index: image.index,
                    edit,
                },
            );
        }
        if std::mem::take(&mut self.content.show_text_inspector) {
            panels::reveal_tool_properties(ctx, &mut self.inspector);
        }
        let mut after_text = None;
        let changes: Vec<_> = self.content.rx.try_iter().collect();
        for result in changes {
            self.content.busy = false;
            let recognition = self.content.recognition.take();
            if recognition
                .as_ref()
                .is_some_and(|p| p.cancellation.is_cancelled())
            {
                self.ocr_progress = None;
                self.status = Some((
                    "Text recognition cancelled. The document is unchanged.".into(),
                    false,
                ));
                continue;
            }
            match result {
                Ok(AppliedChange {
                    id,
                    revision,
                    document,
                    appearance,
                    note,
                    recorded,
                    field_input,
                }) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id)
                        && let Some(s) = &mut tab.session
                    {
                        if s.revision() != revision {
                            self.cancel_queued_edit(ctx, false);
                            self.status=Some(("The document changed during processing. Select the object again and retry.".into(),true));
                            continue;
                        }
                        let require_undo = matches!(&self.content.after_text, Some(AfterText::Undo(target, _)) if *target == id);
                        match s.commit_prepared_document(document, require_undo) {
                            Ok(()) => {
                                if let Some((field, input)) = field_input {
                                    self.forms.value_applied(id, field, &input);
                                }
                                self.productivity.record_commit(id, s.revision(), recorded);
                                if let Some(change) = appearance {
                                    self.content.appearance_committed(change, s.revision());
                                }
                                if let Some(target) = &mut self.content.image_reselect
                                    && target.source.0 == id
                                {
                                    target.revision = Some(s.revision());
                                    if let Some(g) = &mut self.content.image_drop
                                        && g.key == (id, revision, target.source.2)
                                    {
                                        g.committed = target.revision;
                                    }
                                }
                                if let Some(report) =
                                    recognition.as_ref().and_then(|p| p.take_result())
                                {
                                    self.ocr_result = Some(super::recognize::Results::new(
                                        id,
                                        tab.path
                                            .file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .into_owned(),
                                        report,
                                    ));
                                }
                                s.name_last_change(self.content.change_name);
                                s.set_change_focus(self.content.change_page, None);
                                tab.keep_stale = true;
                                self.editor.draft = None;
                                self.content.key = None;
                                if self.content.replacing_text {
                                    self.content.replacing_text = false;
                                    self.content.exit_text_tool = false;
                                    self.content.text_drop = self
                                        .content
                                        .existing
                                        .take()
                                        .filter(|draft| {
                                            draft.native_preview()
                                                && draft.key.0 == id
                                                && draft.key.1 == revision
                                        })
                                        .map(|draft| (s.revision(), draft));
                                    self.content.existing = self.content.next_existing.take();
                                    if let Some(next) = &mut self.content.existing
                                        && next.key.0 == id
                                    {
                                        next.key.1 = s.revision();
                                    }
                                    after_text = self.content.after_text.take();
                                    self.begin_add_after_existing();
                                } else if self.content.inserting_text {
                                    self.content.inserting_text = false;
                                    after_text = self.content.after_text.take();
                                    self.content.clear_new_text();
                                    self.content.new_placed = false;
                                    if self.content.exit_text_tool {
                                        self.content.add_target = None;
                                        self.content.exit_text_tool = false;
                                    }
                                    if let Some((next_id, page, point)) =
                                        self.content.next_text.take()
                                        && let Some(t) = self.tabs.iter().find(|t| t.id == next_id)
                                        && let Some(size) = t.pages.get(page)
                                    {
                                        self.content.place_text(next_id, page, point, *size);
                                    }
                                } else {
                                    self.content.add_target = None;
                                }
                                self.status = Some((
                                    note.unwrap_or_else(|| {
                                        "Changes applied • Undo is available • Save to keep them"
                                            .into()
                                    }),
                                    false,
                                ));
                            }
                            Err(e) => {
                                self.cancel_queued_edit(
                                    ctx,
                                    self.content.inserting_text || self.content.replacing_text,
                                );
                                self.status = Some((format!("{e:#}"), true));
                            }
                        }
                    }
                }
                Err(e) => {
                    if recognition.is_some() {
                        self.ocr_error = Some(e.clone());
                    }
                    self.cancel_queued_edit(
                        ctx,
                        self.content.inserting_text || self.content.replacing_text,
                    );
                    self.status = Some((e, true));
                }
            }
        }
        for inspection in self.content.inspect_rx.try_iter() {
            // A late inspection for a closed tab must not finish a new tab's work.
            if self.content.key.is_none() {
                self.content.loading = false;
            }
            if self.content.key == Some(inspection.key) {
                self.content.loading = false;
                if self.content.layout_guides
                    && let Some(tab) = self.tabs.iter_mut().find(|t| t.id == inspection.key.0)
                {
                    tab.placement_guides = Some((
                        inspection.key.1,
                        inspection.key.2,
                        inspection.guides.clone(),
                    ));
                }
                if let Some(target) = &mut self.content.image_reselect
                    && (target.source.0, target.revision, target.source.2)
                        == (inspection.key.0, Some(inspection.key.1), inspection.key.2)
                {
                    if let Ok(images) = &inspection.images {
                        // Place inserts PDF operators, so operator indices can change.
                        // Verify the same image occurrence at its committed bounds.
                        let matches = |image: &content::ImageObject| {
                            let same = if target.replaced {
                                image.index == target.index
                            } else {
                                image.name == target.name
                            };
                            same && image
                                .rect
                                .iter()
                                .zip(target.rect)
                                .all(|(a, b)| (a - b).abs() < 0.05)
                        };
                        let selected = images
                            .get(target.ordinal)
                            .filter(|image| matches(image))
                            .map(|_| target.ordinal)
                            .or_else(|| images.iter().position(matches));
                        if let Some(selected) = selected {
                            // Moving or resizing changes the operator index, but
                            // the pixels and the adjustment baseline stay the same.
                            if !target.replaced
                                && let Some(effects) = &mut self.content.image_effects
                                && effects.key == (target.source, target.index)
                            {
                                effects.key = (inspection.key, images[selected].index);
                            }
                            target.name.clone_from(&images[selected].name);
                            target.ordinal = selected;
                            target.resolved = true;
                            let rect = images[selected].rect;
                            self.content.selected = Some(selected);
                            self.content.rect =
                                [rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]];
                        } else {
                            self.content.image_reselect = None;
                            self.content.image_nudge_delta = [0.; 2];
                        }
                    } else {
                        self.content.image_reselect = None;
                        self.content.image_nudge_delta = [0.; 2];
                    }
                }
                self.content.inspection = Some(inspection);
            }
        }
        let outputs: Vec<_> = self.content.output_rx.try_iter().collect();
        for result in outputs {
            self.content.busy = false;
            match result {
                Ok((message, path)) => {
                    if let Some(path) = path {
                        self.open(path, ctx);
                    }
                    self.status = Some((message, false));
                }
                Err(e) => self.status = Some((e, true)),
            }
        }
        self.resume_image_nudge(ctx);
        if let Some(action) = after_text {
            match action {
                AfterText::Save(id, intent) => {
                    if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                        self.active = index;
                        self.save_intent = intent;
                        self.save_dialog(ctx);
                    }
                }
                AfterText::SaveBatch(purpose) => self.begin_save_batch(purpose, ctx),
                AfterText::Close(id) => self.request_close(id, ctx),
                AfterText::Undo(id, page) => self.undo_finished_text(id, page, ctx),
                AfterText::PasteImage(id, clip) => self.paste_after_text(ctx, id, clip),
            }
        }
    }
    /// Inspection can finish before the document worker re-enables editing.
    /// Retain queued key presses until both workers agree on the same revision.
    fn resume_image_nudge(&mut self, ctx: &egui::Context) {
        let Some(target) = &self.content.image_reselect else {
            return;
        };
        let active = self.tabs.get(self.active);
        let current = active.and_then(|tab| tab.session.as_ref());
        let valid = self.editor.mode == editing::Mode::Edit
            && self.content.image_mode
            && active.is_some_and(|tab| tab.id == target.source.0 && tab.page == target.source.2)
            && current.is_some_and(|session| {
                target
                    .revision
                    .is_none_or(|revision| revision == session.revision())
            });
        if !valid {
            self.content.image_reselect = None;
            self.content.image_nudge_delta = [0.; 2];
            return;
        }
        if self.content.busy || !target.resolved || !current.unwrap().editable {
            return;
        }
        let key = (target.source.0, target.revision.unwrap(), target.source.2);
        let selected_matches = self.content.selected == Some(target.ordinal)
            && self.content.inspection.as_ref().is_some_and(|inspection| {
                inspection.key == key
                    && inspection.images.as_ref().ok().is_some_and(|images| {
                        images.get(target.ordinal).is_some_and(|image| {
                            image.name == target.name
                                && image
                                    .rect
                                    .iter()
                                    .zip(target.rect)
                                    .all(|(a, b)| (a - b).abs() < 0.05)
                        })
                    })
            });
        self.content.image_reselect = None;
        let delta = std::mem::take(&mut self.content.image_nudge_delta);
        if selected_matches && delta != [0.; 2] {
            self.nudge_content_selection(ctx, delta);
        }
    }

    pub(super) fn content_change(&mut self, ctx: &egui::Context, edit: Edit) {
        let active = self.tabs.get(self.active).map(|tab| tab.id);
        if !matches!(
            &edit,
            Edit::DetachTable { .. }
                | Edit::TableWrite { .. }
                | Edit::TableDelete { .. }
                | Edit::TableCells { .. }
        ) && active.is_some()
            && self.pending_table(active)
        {
            self.inspector = true;
            self.status = Some((
                "Finish the table edit with Done or Cancel before changing other PDF content."
                    .into(),
                false,
            ));
            return;
        }
        if self.content.busy || self.organizer.busy || !self.apply_pending_annotation() {
            return;
        }
        self.content.change_page = self.tabs.get(self.active).map_or(0, |t| t.page);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(s) = &tab.session else { return };
        if !s.editable {
            return;
        }
        let (id, revision, source, annotations) = (
            tab.id,
            s.revision(),
            s.source.clone(),
            s.annotations.clone(),
        );
        let recording = self.productivity.recording_tab(id);
        // Never wait for a preview on the UI thread. The background is only
        // valid for the exact revision, source allocation, page and selection.
        let background = match &edit {
            Edit::Block { page, block, .. } if !recording && *page > 0 => {
                self.content.erased.as_mut().and_then(|e| {
                    e.take_background(
                        &source,
                        (id, revision, *page as usize - 1),
                        &block.selection,
                    )
                })
            }
            _ => None,
        };
        let tx = self.content.tx.clone();
        let wake = ctx.clone();
        self.content.change_name = match &edit {
            Edit::AddLink(_) => "Add link",
            Edit::Metadata(_) => "Edit document properties",
            Edit::AddText { .. } => "Add text",
            Edit::Text { .. } | Edit::Block { .. } => "Edit text",
            Edit::DetachTable { .. } => "Detach table as layer",
            Edit::TableWrite { .. } => "Edit table",
            Edit::TableDelete { .. } => "Delete table",
            Edit::TableCells { .. } => "Edit table cell",
            Edit::Image { .. } => "Edit image",
            Edit::ImageAppearance(_) => "Change image appearance",
            Edit::HeaderFooter(_) => "Add header or footer",
            Edit::RemoveHeaderFooter(_) => "Remove header or footer",
            Edit::Redact { .. } => "Redact content",
            Edit::Flatten { .. } => "Flatten PDF",
            Edit::Watermark(_) => "Add watermark",
            Edit::RemoveWatermarks => "Remove watermarks",
            Edit::ReduceSize(_) => "Reduce file size",
            Edit::RecognizeText(_) => "Recognize text",
            _ => "Edit form fields",
        };
        self.content.busy = true;
        self.content.recognition = match &edit {
            Edit::RecognizeText(progress) => Some(progress.clone()),
            _ => None,
        };
        self.ocr_progress = self.content.recognition.clone();
        let recognition = self.content.recognition.clone();
        self.status = Some(("Applying changes…".into(), false));
        std::thread::spawn(move || {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> anyhow::Result<_> {
                    if let Some(progress) = &recognition {
                        progress.cancellation.check()?;
                    }
                    // The worker owns an Arc for the entire transaction. Borrow the
                    // original PDF until an edit actually needs a writable copy.
                    let background = background.and_then(|pending| pending.recv().ok());
                    // The erased background includes pending annotations. An
                    // in-place edit needs them on the original page as well.
                    let in_place = matches!(edit, Edit::Block { original_operator: Some(_), .. });
                    let bytes = if revision == 0 || (background.is_some() && !in_place) || matches!(edit, Edit::ReduceSize(_)) {
                        std::borrow::Cow::Borrowed(source.as_ref())
                    } else {
                        std::borrow::Cow::Owned(mypdf_milestone0::annotations::export(&source, &annotations)?)
                    };
                    if let Some(progress) = &recognition {
                        progress.cancellation.check()?;
                    }
                    let mut note = None;
                    let mut field_input = None;
                    let mut appearance = None;
                    let recorded = if recording {
                        productivity::recorder::content_step(&edit, &bytes)
                    } else {
                        None
                    };
                    let result = match edit {
                        Edit::AddLink(link) => {
                            note = Some("Link added · Click it in Read mode to test it".into());
                            navigation::add_link(&bytes, &link)?
                        }
                        Edit::Metadata(metadata) => {
                            note = Some("Document properties updated • Save to keep changes • Undo is available".into());
                            mypdf_milestone0::properties::update(&bytes, &metadata)?
                        }
                        Edit::AddText {
                            spans,
                            page,
                            text,
                            rect,
                            size,
                            color,
                            format,
                        } => if mypdf_milestone0::text_layer::needed(&bytes, page)? {
                            mypdf_milestone0::text_layer::add(&bytes, page, &text, rect, size, color, &format, &spans)?
                        } else if spans.is_empty() {
                            content::add_text_styled(&bytes, page, &text, rect, size, color, &format)?
                        } else {
                            mypdf_milestone0::rich_text::add_aligned(&bytes, page, &text, rect, &spans, format.alignment)?
                        },
                        Edit::Text {
                            page,
                            ordinal,
                            original,
                            replacement,
                        } => {
                            anyhow::ensure!(!mypdf_milestone0::unicode_text::has_rtl(&original),
                                "Select a complete horizontal line to edit right-to-left text safely.");
                            let runs = document::text_runs(&bytes, page)?;
                            let run = runs
                                .get(ordinal)
                                .ok_or_else(|| anyhow::anyhow!("Text object no longer exists"))?;
                            let (bytes, families) = document::replace_text_object_reporting(
                                &bytes,
                                page,
                                run.operator_index,
                                &original,
                                &replacement,
                            )?;
                            if !families.is_empty() {
                                note = Some(format!(
                                    "This PDF’s font lacks some of these characters, so the text now uses {}.",
                                    families.join(", ")
                                ));
                            }
                            bytes
                        }
                        Edit::ImageAppearance(apply) => {
                            let key = apply.change.key;
                            anyhow::ensure!((key.0, key.1) == (id,revision), "This image has changed. Select it again.");
                            let (updated, change) = apply.write(&bytes)?;
                            appearance = Some(change);
                            updated
                        }
                        Edit::Image { page, index, edit } => {
                            content::edit_image(&bytes, page, index, &edit)?
                        }
                        Edit::Field { id, value } => {
                            let filled = forms::fill(&bytes, id, &value)?;
                            field_input = Some((id, value));
                            filled
                        }
                        Edit::AddField {
                            page,
                            rect,
                            kind,
                            properties,
                        } => {
                            note = Some(format!(
                                "{} added • Undo is available",
                                kind.label()
                            ));
                            form_design::add(&bytes, page, rect, kind, &properties)?.0
                        }
                        Edit::UpdateField {
                            field,
                            widget,
                            properties,
                        } => {
                            note = Some("Field updated • Undo is available".into());
                            form_design::update(&bytes, field, widget, &properties)?
                        }
                        Edit::PlaceField { widget, rect } => form_design::place(&bytes, widget, rect)?,
                        Edit::RemoveField { field, widget } => {
                            note = Some("Field deleted • Undo brings it back".into());
                            form_design::remove(&bytes, field, widget)?
                        }
                        Edit::FieldImage { field, image } => form_design::set_image(&bytes, field, &image)?,
                        Edit::ClearForm => {
                            let (bytes, n) = form_design::clear(&bytes)?;
                            note = Some(format!(
                                "Cleared {n} field{} • Undo is available",
                                if n == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::FlattenForm => {
                            let (bytes, n) = form_design::flatten(&bytes)?;
                            anyhow::ensure!(n > 0, "This PDF has no form fields to flatten");
                            note = Some(format!(
                                "Flattened {n} field{} into the page • Undo is available until you save",
                                if n == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::DetectFields => {
                            let found = mypdf_milestone0::form_detect::detect(&bytes)?;
                            anyhow::ensure!(
                                !found.is_empty(),
                                "No new fields found. Add fields with the tools in the toolbar."
                            );
                            let (bytes, n) =
                                mypdf_milestone0::form_detect::add_detected(&bytes, &found)?;
                            note = Some(format!(
                                "Found and added {n} field{} • Check their names and types, Undo removes them",
                                if n == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::TabOrder(order) => {
                            note = Some(format!(
                                "Tab order set {} • The numbers show the order",
                                match order {
                                    form_design::TabOrder::Rows => "row by row",
                                    form_design::TabOrder::Columns => "column by column",
                                }
                            ));
                            form_design::set_tab_order(&bytes, order)?
                        }
                        Edit::Watermark(watermark) => {
                            let (bytes, n) = mypdf_milestone0::watermark::apply(&bytes, &watermark)?;
                            note = Some(format!(
                                "Watermark added to {n} page{} • Undo removes it",
                                if n == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::RemoveWatermarks => {
                            let (bytes, n) = mypdf_milestone0::watermark::remove(&bytes)?;
                            note = Some(format!(
                                "Removed the watermark from {n} page{} • Undo brings it back",
                                if n == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::FillDetails(chosen) => {
                            let bytes = mypdf_milestone0::form_profile::fill(&bytes, &chosen)?;
                            note = Some(format!(
                                "Filled {} field{} with your details • Undo is available",
                                chosen.len(),
                                if chosen.len() == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::Navigation{bookmarks,labels} => {
                            let mut result = bytes.into_owned();
                            if let Some(b)=bookmarks {result=mypdf_milestone0::navigation_edit::set_bookmarks(&result,&b)?;}
                            if let Some(l)=labels {result=mypdf_milestone0::navigation_edit::set_labels(&result,&l)?;}
                            result
                        }
                        Edit::RecognizeText(progress) => {
                            let (bytes, r) = mypdf_milestone0::ocr::recognize_selected_cancellable(
                                &bytes,
                                progress.pages.as_deref(),
                                &progress.cancellation,
                                &|state| progress.update(state),
                            )?;
                            note = Some(format!(
                                "Text recognized on {} page{} • Search, select and copy now work{} • Save to keep it",
                                r.pages,
                                if r.pages == 1 { "" } else { "s" },
                                if r.skipped > 0 {
                                    format!(" • {} page{} already had text", r.skipped, if r.skipped == 1 { "" } else { "s" })
                                } else {
                                    String::new()
                                }
                            ));
                            progress.finish(r);
                            bytes
                        }
                        Edit::ReduceSize(prepared) => {
                            let (bytes, message) = prepared.apply((id, revision))?;
                            note = Some(message);
                            bytes
                        }
                        Edit::InsertLayout { page, rect, layout } => {
                            let (bytes, n) =
                                mypdf_milestone0::form_layout::insert(&bytes, page, rect, &layout)?;
                            note = Some(format!(
                                "{} added with {n} field{} • Undo removes it",
                                layout.title(),
                                if n == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::ImportFormData { data, format } => {
                            let (bytes, report) =
                                mypdf_milestone0::form_data::import(&bytes, &data, format)?;
                            let mut parts = vec![format!(
                                "Filled {} field{}",
                                report.filled,
                                if report.filled == 1 { "" } else { "s" }
                            )];
                            if !report.unknown.is_empty() {
                                parts.push(format!(
                                    "not in this form: {}",
                                    report.unknown.join(", ")
                                ));
                            }
                            for (name, reason) in &report.rejected {
                                parts.push(format!("{name}: {reason}"));
                            }
                            note = Some(parts.join(" • "));
                            bytes
                        }
                        Edit::DetachTable { page, table } => mypdf_milestone0::tables::detach(&bytes,page,&table)?,
                        Edit::TableWrite { page, table } => mypdf_milestone0::tables::write(&bytes, page, &table)?,
                        Edit::TableDelete {page,table} => mypdf_milestone0::tables::delete(&bytes,page,&table)?,
                        Edit::TableCells { page, table, base } => mypdf_milestone0::tables::edit_detected(&bytes,page,&table,&base)?,
                        Edit::Block { page, block, rotation, original_operator } => {
                            let document = if let Some(updated) = original_operator.and_then(|original| {
                                text_commit::replace_in_place(&bytes, page, original, &block)
                            }) {
                                PreparedDocument::from_bytes(updated)?
                            } else if let Some(clean) = background {
                                PreparedDocument::from_bytes(clean.replace(page, &block, rotation)?)?
                            } else {
                                text_block::prepare_change(&bytes, page, &block, rotation)?
                            };
                            return Ok(AppliedChange { id, revision, document, appearance, note, recorded, field_input });
                        }
                        Edit::Redact { areas, options } => {
                            let (bytes, r) =
                                mypdf_milestone0::redact::apply(&bytes, &areas, &options)?;
                            let mut parts = vec![];
                            for (n, what) in [
                                (r.glyphs, "character"),
                                (r.images, "image area"),
                                (r.annotations, "annotation"),
                                (r.flattened, "flattened page"),
                            ] {
                                if n > 0 {
                                    parts.push(format!("{n} {what}{}", if n == 1 { "" } else { "s" }));
                                }
                            }
                            anyhow::ensure!(!parts.is_empty(), "No content was removed. Check the marks or flatten the marked pages.");
                            note = Some(if r.shared_content {
                                "The original content is still used elsewhere in this PDF. Check all copies before sharing.".into()
                            } else {
                                format!("Redacted {} • Save and review the copy before sharing", parts.join(", "))
                            });
                            bytes
                        }
                        Edit::Flatten { dpi } => {
                            let (bytes, pages) =
                                mypdf_milestone0::redact::flatten_document(&bytes, dpi)?;
                            note = Some(format!(
                                "Flattened {pages} page{} into images • Save to keep it; it can still be signed",
                                if pages == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::HeaderFooter(stamp) => {
                            let (bytes, pages) =
                                mypdf_milestone0::header_footer::apply(&bytes, &stamp)?;
                            note = Some(format!(
                                "Added to {pages} page{} • Save to keep your changes",
                                if pages == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                        Edit::RemoveHeaderFooter(kinds) => {
                            let (bytes, pages) =
                                mypdf_milestone0::header_footer::remove(&bytes, &kinds)?;
                            anyhow::ensure!(
                                pages > 0,
                                "No header or footer text added by Ashina was found"
                            );
                            note = Some(format!(
                                "Removed from {pages} page{} • Undo restores it",
                                if pages == 1 { "" } else { "s" }
                            ));
                            bytes
                        }
                    };
                    Ok(AppliedChange {
                        id,
                        revision,
                        document: PreparedDocument::from_bytes(result)?,
                        appearance,
                        note,
                        recorded,
                        field_input,
                    })
                }))
                .map_err(|_| "The PDF could not be edited. Your document is unchanged.".into())
                .and_then(|r| r.map_err(|e| format!("{e:#}")));
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
    pub(super) fn inspect_content(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(s) = &tab.session else { return };
        let page = self
            .content
            .pending_text_hit
            .filter(|(key, _)| key.0 == tab.id && key.1 == s.revision())
            .map_or(tab.page, |(key, _)| key.2);
        let key = (tab.id, s.revision(), page);
        if self
            .content
            .image_reselect
            .as_ref()
            .is_some_and(|target| (target.source.0, target.source.2) != (key.0, key.2))
        {
            self.content.image_reselect = None;
            self.content.image_nudge_delta = [0.; 2];
        }
        if self.content.key == Some(key) || self.content.loading {
            return;
        }
        self.content.key = Some(key);
        self.content.selected = None;
        self.content.inspection = None;
        self.content.loading = true;
        let want_guides = self.content.layout_guides;
        let bytes = s.source.clone();
        let tx = self.content.inspect_tx.clone();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let run = || -> Inspection {
                let mut guides = if want_guides {
                    mypdf_milestone0::form_detect::placement_guides(&bytes, key.2)
                        .unwrap_or_default()
                } else {
                    Default::default()
                };
                let inspection = content::inspect_page(
                    &bytes,
                    key.2 as u32 + 1,
                    (!want_guides).then_some(&mut guides.segments),
                );
                let inspection = match inspection {
                    Ok(info) => info,
                    Err(error) => {
                        let reason = format!("{error:#}");
                        return Inspection {
                            key,
                            guides,
                            text: Err(reason.clone()),
                            images: Err(reason.clone()),
                            fields: Err(reason.clone()),
                            designed: Err(reason),
                        };
                    }
                };
                if want_guides && let Ok(runs) = &inspection.text {
                    for run in runs {
                        if let Some(layout) = &run.layout
                            && layout.direction[1].abs() < 0.02
                            && layout.origin[1].is_finite()
                            && guides.baselines.len() < 4000
                        {
                            guides.baselines.push(layout.origin[1]);
                        }
                    }
                }
                Inspection {
                    key,
                    guides,
                    text: inspection.text.map_err(|e| format!("{e:#}")),
                    images: inspection.images.map_err(|e| format!("{e:#}")),
                    fields: inspection.fields.map_err(|e| format!("{e:#}")),
                    designed: inspection.designed.map_err(|e| format!("{e:#}")),
                }
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                .unwrap_or_else(|_| Inspection {
                    key,
                    guides: Default::default(),
                    text: Err("Unsupported page content".into()),
                    images: Err("Unsupported images".into()),
                    fields: Err("Unsupported form structure".into()),
                    designed: Err("Unsupported form structure".into()),
                });
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
    pub(super) fn content_panel(&mut self, ctx: &egui::Context) {
        if self.editor.mode == editing::Mode::Edit && self.table_panel(ctx) {
            return;
        }
        let mode = self.editor.mode;
        if mode == editing::Mode::Convert {
            self.conversion_panel(ctx);
            return;
        }
        if mode != editing::Mode::Edit {
            return;
        }
        if self.content.existing.is_some() {
            self.existing_text_panel(ctx);
            return;
        }
        if self.content.add_target.is_some() {
            self.new_text_panel(ctx);
            return;
        }
        if self.content.existing.is_none()
            && self.tabs.get(self.active).is_some_and(|tab| {
                tab.selected_annotation.as_ref().is_some_and(|id| {
                    tab.session.as_ref().is_some_and(|s| {
                        s.annotations.iter().any(|a| {
                            &a.id == id
                                && !a.object.hidden
                                && !matches!(
                                    a.kind,
                                    mypdf_milestone0::annotations::Kind::Text { .. }
                                )
                        })
                    })
                })
            })
        {
            self.annotation_inspector(ctx);
            return;
        }
        self.inspect_content(ctx);
        if !self.content.image_mode {
            self.existing_text_panel(ctx);
            return;
        }
        let editable = self
            .tabs
            .get(self.active)
            .and_then(|t| t.session.as_ref())
            .is_some_and(|s| s.editable)
            && !self.content.busy
            && !self.organizer.busy;
        let page = self.tabs.get(self.active).map_or(0, |t| t.page);
        let mut change = None;
        let mut replace = None;
        let mut remove_background = None;
        if let (Some(info), Some(index), Some(session)) = (
            &self.content.inspection,
            self.content.selected,
            self.tabs.get(self.active).and_then(|t| t.session.as_ref()),
        ) && self.content.image_gesture.is_none()
            && self.content.image_drop.is_none()
            && let Ok(images) = &info.images
            && let Some(image) = images.get(index)
        {
            let index = image.index;
            let key = (info.key, index);
            if self
                .content
                .image_effects
                .as_ref()
                .is_none_or(|e| e.key != key)
            {
                self.content.image_effects = Some(image_effects::EmbeddedEffects::new(
                    ctx,
                    info.key,
                    image,
                    session.source.clone(),
                    self.content.adjustments.get(info.key.0, &image.name),
                ));
            }
        }

        panels::right("content_inspector", 310., 280.0..=380.0).frame(egui::Frame::new().fill(theme::paper()).inner_margin(18.)).show(ctx,|ui|{
            // A tap can deliver the pointer move and press in the same frame.
            // Only movement after contact should drag the inspector.
            let drag = ui.input(|i| !i.pointer.any_pressed() && !i.pointer.any_click());
            egui::ScrollArea::vertical()
                .scroll_source(egui::scroll_area::ScrollSource { drag, ..Default::default() })
                .id_salt("content_image_scroll").show(ui,|ui|{
            let height_id = ui.id().with("image_inspector_height");
            if self.content.loading && self.content.image_reselect.is_some()
                && let Some(height) = ui.data(|d| d.get_temp::<f32>(height_id)) {
                ui.set_min_height(height);
            }
            panels::heading(ui, "Image");ui.label(RichText::new(format!("Page {}",page+1)).small().color(theme::muted()));ui.add_space(12.);
            if ui.add_enabled(editable && !self.content.busy, ActionButton::new(Icon::Crop, "Copy region").selected(self.content.region.active)).on_hover_text("Draw a rectangle around any artwork, logo or scanned content to copy it into an editable image layer").clicked() {
                self.content.region.active = !self.content.region.active;
                self.content.region.drag = None;
                self.content.selected = None;
                self.content.region.key = self.tabs.get(self.active).and_then(|t| t.session.as_ref().map(|s| (t.id, s.revision(), t.page)));
            }
            if self.content.region.active { ui.label("Drag around the artwork on the page. Esc cancels."); }
            ui.add_space(8.);
            if self.content.loading {
                ui.spinner();ui.label("Inspecting page…");return;
            }
            let Some(info)=&self.content.inspection else{ui.label("Open a PDF to begin.");return};
            if !editable && !self.content.busy && self.content.image_reselect.is_none(){ui.label(RichText::new("This document is read-only.").color(theme::muted()));}
            {
                if self.content.image_mode{
                    match &info.images{Err(e)=>{ui.label(e);},Ok(images)=>{
                        ui.label(RichText::new("Select an image here or on the page.").small().color(theme::muted()));
                        egui::ScrollArea::vertical().id_salt("image_objects").max_height(205.).show(ui, |ui| {
                            for (i, image) in images.iter().enumerate() {
                                // Resource names can change on every Apply. Keep the row stable.
                                let label = format!("Image {}  ·  {} × {} px", i + 1, image.pixels[0], image.pixels[1]);
                                if ui.selectable_label(self.content.selected == Some(i), label).clicked() {
                                    self.content.selected = Some(i);
                                    let [x, y, right, bottom] = image.rect;
                                    self.content.rect = [x, y, right - x, bottom - y];
                                }
                            }
                        });
                        if images.is_empty(){ui.label("No separate image objects found. Use Copy region for logos, grouped artwork or scanned page details.");}
                        if let Some(image)=self.content.selected.and_then(|i|images.get(i)){
                            ui.separator();ui.label("Position & size · points");
                            ui.add_enabled_ui(editable,|ui|{egui::Grid::new("image_dimensions").num_columns(2).spacing([12.,10.]).show(ui,|ui|{for(label,v)in ["X","Y","Width","Height"].into_iter().zip(&mut self.content.rect){ui.label(label);ui.add(egui::DragValue::new(v).speed(1.).range(-99_999.0..=99_999.0));ui.end_row();}});ui.add_space(8.);
                                if ui.add(ActionButton::new(Icon::Select,"Apply position & size").primary()).clicked(){let [x,y,w,h]=self.content.rect;change=Some(Edit::Image{page:page as u32+1,index:image.index,edit:content::ImageEdit::Place([x,y,x+w,y+h])});}
                                if ui.add(ActionButton::new(Icon::Import,"Replace image…")).clicked(){replace=Some(image.index);}
                                if ui.add(ActionButton::new(Icon::FieldImage,"Remove background…")).clicked(){remove_background=Some(image.index);}
                                if let Some(effects) = &mut self.content.image_effects && effects.key == (info.key, image.index) {
                                    ui.separator();
                                    if let Some(apply) = effects.panel(ui) { change = Some(Edit::ImageAppearance(apply)); }
                                }
                                if ui.add(ActionButton::new(Icon::Trash,"Delete image")).clicked(){change=Some(Edit::Image{page:page as u32+1,index:image.index,edit:content::ImageEdit::Delete});}
                            });
                        }
                        ui.add_space(12.);ui.label(RichText::new("Page-level images only. Existing clipping paths remain in effect.").small().color(theme::muted()));
                    }}
                }else{
                    ui.label("Click text on the page to edit it.");
                }
            }
            let height = ui.min_rect().height();
            ui.data_mut(|d| d.insert_temp(height_id, height));
        });
        });
        if let Some(index) = remove_background {
            self.remove_content_image_background(index);
        }
        if let Some(index) = replace
            && let Some(path) = self.native_pick(
                rfd::FileDialog::new()
                    .set_title("Replace image • PNG or JPEG")
                    .add_filter("Images", &["png", "jpg", "jpeg"]),
            )
        {
            match convert::read_bounded(&path, 32 * 1024 * 1024) {
                Ok(bytes) => {
                    change = Some(Edit::Image {
                        page: page as u32 + 1,
                        index,
                        edit: content::ImageEdit::Replace(bytes),
                    })
                }
                Err(e) => self.status = Some((format!("{e:#}"), true)),
            }
        }
        if let Some(change) = change {
            self.content_change(ctx, change);
        }
    }
    pub(super) fn new_blank(&mut self, ctx: &egui::Context) {
        if !self.workspace.can_open(self.tabs.len()) {
            self.status = Some((self.workspace.limit_message(), true));
            return;
        }
        match convert::blank(
            mypdf_milestone0::pages::A4[0],
            mypdf_milestone0::pages::A4[1],
        ) {
            Ok(bytes) => {
                let path = PathBuf::from(format!("Untitled-{}.pdf", self.next_id + 1));
                self.open_memory(path, bytes, ctx);
                self.editor.mode = editing::Mode::Annotate;
                self.status = Some((
                    "New blank A4 PDF • Add text, artwork or pages • Save when ready".into(),
                    false,
                ));
            }
            Err(e) => self.status = Some((format!("{e:#}"), true)),
        }
    }
    pub(super) fn automatic_edit(&mut self, ctx: &egui::Context) {
        self.content.link = None;
        self.editor.mode = editing::Mode::Edit;
        self.redaction.active = false;
        self.content.area_mode = false;
        self.content.marquee = None;
        self.content.region.active = false;
        self.content.region.drag = None;
        self.content.image_mode = false;
        self.content.selected = None;
        if self.content.pending_text().is_some() {
            self.content.new_commit = true;
            self.content.exit_text_tool = true;
        } else {
            self.content.add_target = None;
            self.content.new_placed = false;
        }
        panels::reveal_tool_properties(ctx, &mut self.inspector);
    }

    fn start_text_insertion(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active).filter(|t| !t.pages.is_empty()) else {
            return;
        };
        let target = (tab.id, tab.page);
        self.content.link = None;
        self.redaction.active = false;
        self.content.area_mode = false;
        self.content.marquee = None;
        if self.content.existing.is_some() {
            self.content.new_commit = true;
            self.content.add_after_existing = Some(target);
        } else if self.content.pending_text().is_none() {
            self.content.arm_text_insertion(target);
        }
        panels::reveal_tool_properties(ctx, &mut self.inspector);
    }

    fn edit_insert_menu(&mut self, ui: &mut egui::Ui, text: bool, table: bool) {
        ui::menu_spacing(ui);
        let ctx = ui.ctx().clone();
        let width = 192.;
        let item = |icon, label| ui::MenuItem::new(icon, label).width(width);
        if ui
            .add(item(Icon::Text, "Text").selected(text).tooltip(if text {
                "Finish adding text"
            } else {
                "Click blank space to add text or click existing text to edit it"
            }))
            .clicked()
        {
            ui.close();
            if text {
                self.finish_content_selection(&ctx);
            } else {
                self.start_text_insertion(&ctx);
            }
        }
        if ui
            .add(
                item(Icon::Table, "Table")
                    .selected(table)
                    .tooltip(if table {
                        "Finish editing the table"
                    } else {
                        "Place a table or edit bordered tables on this page"
                    }),
            )
            .clicked()
        {
            ui.close();
            self.content.link = None;
            if table {
                self.finish_table_selection(&ctx);
            } else {
                self.redaction.active = false;
                self.choose_table();
            }
        }
        if ui
            .add(item(Icon::FieldImage, "Image"))
            .on_hover_text(format!(
                "Place a PNG or JPEG on this page (or paste one with {})",
                ui::shortcut_label(command::shortcut("paste").unwrap())
            ))
            .clicked()
        {
            ui.close();
            self.add_image_file(&ctx);
        }
        self.link_menu_item(ui, width);
        ui.separator();
        self.header_footer_menu(ui, width);
        if ui
            .add(
                item(Icon::Watermark, "Watermark")
                    .tooltip("Place text or an image across one or more pages"),
            )
            .clicked()
        {
            ui.close();
            self.open_watermark();
        }
    }

    pub(super) fn content_tools(&mut self, ctx: &egui::Context) {
        if self.editor.mode == editing::Mode::Convert {
            self.conversion_tools(ctx);
            return;
        }
        if self.editor.mode != editing::Mode::Edit {
            return;
        }
        if self.content.add_target.is_none() {
            self.inspect_content(ctx);
        }
        let editable = self
            .tabs
            .get(self.active)
            .and_then(|t| t.session.as_ref())
            .is_some_and(|s| s.editable)
            && !self.content.busy
            && !self.organizer.busy;
        egui::TopBottomPanel::top("edit_ribbon")
            .frame(
                egui::Frame::new()
                    .fill(theme::surface())
                    .inner_margin(egui::Margin::symmetric(16, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let text = self.content.add_target.is_some();
                    let table = self.table.chooser
                        || self.table.placing
                        || self
                            .tabs
                            .get(self.active)
                            .is_some_and(|tab| self.table.has_editor(tab.id));
                    let (icon, hint) = if self.content.link.is_some() {
                        (Icon::Link, "Link active · Click a word or drag an area")
                    } else if table {
                        (Icon::Table, "Table active · Choose Table again to finish")
                    } else if text {
                        (Icon::Text, "Text active · Choose Text again to finish")
                    } else {
                        (
                            Icon::Plus,
                            "Insert text, tables, images, links, headers, footers or watermarks",
                        )
                    };
                    let insert = ActionButton::new(icon, "Insert")
                        .selected(text || table || self.content.link.is_some())
                        .dropdown();
                    let redact =
                        ActionButton::new(Icon::Redact, "Redact").selected(self.redaction.active);
                    let gap = ui::control_gap(ui.spacing().item_spacing.x);
                    let width = insert.width(ui) + redact.width(ui) + 6. + 2. * gap;
                    ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                    let response = ui.add_enabled(editable, insert);
                    if editable
                        && egui::Popup::menu(&response)
                            .show(|ui| {
                                self.edit_insert_menu(ui, text, table);
                            })
                            .is_none()
                    {
                        response.on_hover_text(hint);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(editable, redact)
                        .on_hover_text("Mark text, images or areas and remove them for good")
                        .clicked()
                    {
                        if self.redaction.active {
                            self.redaction.active = false;
                        } else if self.content.pending_text().is_some() {
                            self.content.new_commit = true;
                            self.content.exit_text_tool = true;
                        } else {
                            self.start_redaction();
                        }
                    }
                });
            });
    }
    fn text_inspector_heading(&mut self, ui: &mut egui::Ui, title: &str) {
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        if panels::closable_heading(ui, title, "Hide text panel") {
            self.inspector = false;
        }
    }

    /// Keep the actions outside the properties scroll area. The two editors
    /// handle cancellation separately to preserve the active placement tool.
    fn text_edit_actions(&mut self, ui: &mut egui::Ui, enabled: bool) -> bool {
        let can_apply = self.content.existing.is_some() || !self.content.new_text.trim().is_empty();
        let warning = self
            .tabs
            .get(self.active)
            .and_then(|tab| self.content.text_warning(tab));
        let cancel = ui
            .horizontal(|ui| {
                if ui
                    .add_enabled(
                        enabled
                            && can_apply
                            && !warning.is_some_and(overflow::Warning::blocks_commit),
                        ActionButton::new(Icon::Check, "Done").primary(),
                    )
                    .on_hover_text("Apply this edit to the page")
                    .clicked()
                {
                    self.content.new_commit = true;
                }
                ui.add_enabled(enabled, ActionButton::new(Icon::Left, "Cancel"))
                    .on_hover_text("Discard this edit")
                    .clicked()
            })
            .inner;
        if let Some(warning) = warning {
            self.overflow_hint(ui, warning, enabled);
        } else {
            ui.label(
                RichText::new("Drag to move · Shift-drag to select")
                    .size(12.)
                    .color(theme::muted()),
            )
            .on_hover_text("Drag a side handle to wrap at a new width. Font sizes stay the same.");
        }
        ui.separator();
        cancel
    }

    fn new_text_panel(&mut self, ctx: &egui::Context) {
        self.content.sync_new_styles();
        let editable = !self.content.busy
            && !self.organizer.busy
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.session.as_ref().is_some_and(|s| s.editable));
        panels::right("new_text_panel", 270., 250.0..=340.0).frame(egui::Frame::new().fill(theme::paper()).inner_margin(16.)).show(ctx,|ui| {
            self.text_inspector_heading(ui, if self.content.new_placed { "New text" } else { "Add text" });
            if self.content.new_placed {
                if self.text_edit_actions(ui, editable) {
                    self.content.clear_new_text();
                    self.content.new_placed = false;
                    self.content.next_text = None;
                    self.content.add_target = None;
                    self.content.exit_text_tool = false;
                }
            } else {
                let (sample, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.), egui::Sense::hover());
                ui.painter().rect_filled(sample, 7., Color32::WHITE);
                ui.painter().rect_stroke(sample, 7., Stroke::new(1., theme::line()), egui::StrokeKind::Inside);
                let rgb = self.content.new_color;
                let color = Color32::from_rgb((rgb[0]*255.) as u8, (rgb[1]*255.) as u8, (rgb[2]*255.) as u8);
                ui.painter().text(sample.center(), egui::Align2::CENTER_CENTER, "Sample", self.content.text_font(self.content.new_size.clamp(18., 32.)), color);
                ui.label(RichText::new("Click blank space to add text or click existing text to edit it.").size(12.).color(theme::muted()));
            }
            if self.content.pending_text_hit.is_some() { ui.spinner(); ui.label("Detecting text…"); }
            egui::ScrollArea::vertical().id_salt("new_text_properties_scroll").show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8., 10.);
            ui.add_enabled_ui(editable,|ui| {
                formatting::panel(ui, &self.content.new_text, &mut self.content.new_spans, &self.content.new_selection,
                    &mut self.content.new_font, &mut self.content.new_size, &mut self.content.new_color, &mut self.content.new_alignment);
                ui.add_space(8.);
                if self.content.new_placed && ui.button("Match surrounding text").on_hover_text("Use the nearest text's size, color and closest installed font; affects this new text block").clicked() && !self.content.match_surrounding() {
                    self.status = Some(("No nearby editable text found on this page.".into(),false));
                }
                if self.content.new_placed {
                    egui::CollapsingHeader::new("Position & size").show(ui,|ui| {
                        if let Some(page) = self.tabs.get(self.active).and_then(|t| t.pages.get(t.page)) {
                            ui.weak(format!("Height: {:.1} pt · Auto", self.content.new_rect[3]));
                            for (index, name) in ["Left", "Top", "Width"].into_iter().enumerate() {
                                let max = match index { 0 => (page.width-self.content.new_rect[2]).max(0.), 1 => (page.height-self.content.new_rect[3]).max(0.), 2 => (page.width-self.content.new_rect[0]).max(10.), _ => (page.height-self.content.new_rect[1]).max(4.) };
                                editing::property_slider(ui, name, &mut self.content.new_rect[index], (if index == 2 {10.} else if index == 3 {4.} else {0.})..=max, " pt");
                            }
                        }
                    });
                }
            });
            if let Some(hint) = &self.content.selection_hint { ui.label(RichText::new(hint).small().color(theme::muted())); }
            });
        });
    }
    /// Escape ends an in-place edit by applying it; invalid edits remain visible.
    pub(super) fn finish_content_selection(&mut self, ctx: &egui::Context) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let id = tab.id;
        let page = self.content.interaction_page(id).unwrap_or(tab.page);
        let pending = self.content.pending_text() == Some(id);
        let selected = pending
            || self.content.add_target.is_some_and(|target| target.0 == id)
            || self.content.selected.is_some()
            || self.content.table_selection.is_some()
            || self.content.area_mode
            || self.content.region.active;
        if !selected {
            return false;
        }
        if self.content.busy {
            return true;
        }
        self.content.next_existing = None;
        self.content.add_after_existing = None;
        self.content.after_text = None;
        self.content.next_text = None;
        self.content.exit_text_tool = true;
        self.content.area_mode = false;
        self.content.marquee = None;
        self.content.region.active = false;
        self.content.region.drag = None;
        self.content.table_selection = None;
        self.content.selection_hint = None;
        self.content.selected = None;
        self.content.image_reselect = None;
        self.content.image_nudge_delta = [0.; 2];
        self.content.image_mode = false;
        self.content.context.select_after_text = None;
        self.content.context.area_after_table = None;
        if pending {
            self.content.new_commit = true;
            self.finish_new_text(ctx);
        } else {
            self.content.clear_new_text();
            self.content.new_placed = false;
            self.content.add_target = None;
            self.content.exit_text_tool = false;
        }
        if self.content.busy || self.content.pending_text() != Some(id) {
            ctx.memory_mut(|memory| {
                for name in ["inline_existing_text", "inline_new_text"] {
                    memory.surrender_focus(egui::Id::new((id, page, name)));
                }
            });
        }
        true
    }

    pub(super) fn focus_content_selection(&mut self) -> bool {
        if self.editor.mode != editing::Mode::Edit {
            return false;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        if let Some(draft) = self
            .content
            .existing
            .as_mut()
            .filter(|draft| draft.key.0 == tab.id && draft.key.2 == tab.page)
        {
            draft.focus = true;
            self.inspector = true;
            return true;
        }
        if self.content.new_placed && self.content.add_target == Some((tab.id, tab.page)) {
            self.content.focus_new_text = true;
            self.inspector = true;
            return true;
        }
        if self.content.image_mode && self.content.selected.is_some() {
            self.inspector = true;
            return true;
        }
        false
    }

    /// Text nudges remain one pending placement edit (including Undo and Save).
    /// Embedded images use the ordinary document worker and undo transaction.
    pub(super) fn nudge_content_selection(&mut self, ctx: &egui::Context, delta: [f32; 2]) -> bool {
        if self.editor.mode != editing::Mode::Edit {
            return false;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let Some(session) = &tab.session else {
            return false;
        };
        if !session.editable {
            return false;
        }
        let Some(page) = tab.pages.get(tab.page).copied() else {
            return false;
        };
        let key = (tab.id, session.revision(), tab.page);
        if let Some(draft) = self
            .content
            .existing
            .as_mut()
            .filter(|draft| draft.key == key)
        {
            if matches!(draft.target, InlineTarget::Annotation(_)) {
                // Annotation text uses the annotation transaction below.
                self.finish_existing_text(ctx);
                return self.content.existing.is_some();
            }
            if draft.geometry.as_ref().is_some_and(|geometry| {
                geometry.direction[0] < 0.999 || geometry.direction[1].abs() > 0.01
            }) {
                self.status = Some((
                    "This rotated text cannot be moved safely. Select its artwork instead.".into(),
                    false,
                ));
                return true;
            }
            if matches!(draft.target, InlineTarget::Run(_)) {
                let original = draft.original.clone();
                if let Some(mut block) = selected_block(vec![draft.clone()], draft.rect, page) {
                    block.original = original;
                    block.focus = false;
                    *draft = block;
                } else {
                    return true;
                }
            }
            draft.rect = moved_text_rect(draft.rect, vec2(delta[0], delta[1]), page);
            draft.focus = false;
            ctx.request_repaint();
            return true;
        }
        if self.content.new_placed && self.content.add_target == Some((key.0, key.2)) {
            let [x, y, width, height] = self.content.new_rect;
            let moved = moved_text_rect(
                [x, y, x + width, y + height],
                vec2(delta[0], delta[1]),
                page,
            );
            self.content.new_rect = [moved[0], moved[1], width, height];
            ctx.request_repaint();
            return true;
        }
        let image = self
            .content
            .inspection
            .as_ref()
            .filter(|inspection| inspection.key == key)
            .and_then(|inspection| inspection.images.as_ref().ok())
            .and_then(|images| images.get(self.content.selected?))
            .cloned();
        if self.content.image_mode
            && let Some(image) = image
        {
            let moved = moved_text_rect(image.rect, vec2(delta[0], delta[1]), page);
            if moved != image.rect {
                self.content.image_reselect = Some(ImageReselect {
                    source: key,
                    index: image.index,
                    revision: None,
                    resolved: false,
                    replaced: false,
                    ordinal: self.content.selected.unwrap(),
                    name: image.name.clone(),
                    rect: moved,
                });
                self.content_change(
                    ctx,
                    Edit::Image {
                        page: key.2 as u32 + 1,
                        index: image.index,
                        edit: content::ImageEdit::Place(moved),
                    },
                );
                if !self.content.busy {
                    self.content.image_reselect = None;
                    self.content.image_nudge_delta = [0.; 2];
                }
            }
            return true;
        }
        false
    }

    pub(super) fn finish_new_text(&mut self, ctx: &egui::Context) {
        if !self.content.new_commit || self.content.busy {
            return;
        }
        self.content.new_commit = false;
        if self.content.existing.is_some() {
            self.finish_existing_text(ctx);
            return;
        }
        let Some((id, page)) = self.content.add_target else {
            return;
        };
        if self.content.new_text.trim().is_empty() {
            return;
        }
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        if self.blocked_by_overflow(index, ctx) {
            return;
        }
        // A keyboard commit can precede the next canvas layout.
        if let Some(fit) = &self.content.new_fit
            && let Some(size) = self.tabs[index].pages.get(page)
        {
            self.content.new_rect[3] = self.content.new_rect[3]
                .max(fit.height)
                .min(size.height - self.content.new_rect[1]);
        }
        let edit = Edit::AddText {
            spans: self.content.new_spans.clone(),
            page: page as u32 + 1,
            text: self.content.new_text.clone(),
            rect: self.content.new_rect,
            size: self.content.new_size,
            color: self.content.new_color,
            format: TextFormat {
                font: text_style::fonts()
                    .get(self.content.new_font)
                    .map(|f| f.path.clone()),
                alignment: self.content.new_alignment,
            },
        };
        let previous = self.active;
        self.active = index;
        self.content_change(ctx, edit);
        self.content.inserting_text = self.content.busy;
        if !self.content.busy {
            self.content.after_text = None;
        }
        self.active = previous;
    }
    fn conversion_tools(&mut self, ctx: &egui::Context) {
        let ready = !self.content.busy
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| !tab.pages.is_empty());
        egui::TopBottomPanel::top("export_ribbon")
            .frame(
                egui::Frame::new()
                    .fill(theme::surface())
                    .inner_margin(egui::Margin::symmetric(16, 7)),
            )
            .show(ctx, |ui| {
                let formats = [
                    (
                        Format::Word,
                        Icon::Document,
                        "Word",
                        "Export text to Word (.docx)",
                    ),
                    (Format::Text, Icon::Text, "Text", "Export plain text (.txt)"),
                    (
                        Format::Markdown,
                        Icon::Note,
                        "Markdown",
                        "Export Markdown (.md)",
                    ),
                    (
                        self.content.image_format,
                        Icon::FieldImage,
                        "Image",
                        "Export pages as PNG or JPEG images",
                    ),
                ];
                let width = formats
                    .iter()
                    .map(|(_, icon, label, _)| ActionButton::new(*icon, label).width(ui))
                    .sum::<f32>()
                    + ui.spacing().item_spacing.x * (formats.len() - 1) as f32;
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                    for (format, icon, label, hint) in formats {
                        if ui
                            .add_enabled(
                                ready,
                                ActionButton::new(icon, label)
                                    .selected(self.content.format == format),
                            )
                            .on_hover_text(hint)
                            .clicked()
                        {
                            self.content.format = format;
                            self.inspector = true;
                        }
                    }
                });
            });
    }

    fn conversion_panel(&mut self, ctx: &egui::Context) {
        let mut action = "";
        let ready = self
            .tabs
            .get(self.active)
            .is_some_and(|t| !t.pages.is_empty());
        panels::fixed_right("conversion_panel", 310.)
            .frame(egui::Frame::new().fill(theme::paper()).inner_margin(18.))
            .show(ctx, |ui| {
                panels::heading(ui, "Export");
                ui.label(RichText::new("Local files. Fresh output copies.").small().color(theme::muted()));
                ui.add_space(14.);
                egui::ScrollArea::vertical().id_salt("export_options").show(ui, |ui| {
                    ui.add_enabled_ui(!self.content.busy, |ui| {
                        let (label, hint) = match self.content.format {
                            Format::Word => ("Word (.docx)", "Uses document text and basic paragraphs. Fonts, columns, tables and page layout are not reconstructed."),
                            Format::Text => ("Plain text (.txt)", "Extracts selectable document text without formatting."),
                            Format::Markdown => ("Markdown (.md)", "Uses document text and basic paragraphs, with a heading for each page. Page layout is not reconstructed."),
                            Format::Png | Format::Jpeg => ("Page images", "Includes the page appearance, annotations and form fields."),
                        };
                        ui.label(RichText::new(label).family(ui::semibold()));
                        ui.label(RichText::new(hint).small().color(theme::muted()));
                        ui.add_space(12.);
                        ui.add_enabled_ui(ready, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Pages");
                                if ui.small_button("All pages").clicked() && let Some(tab) = self.tabs.get(self.active) {
                                    self.content.range = format!("1-{}", tab.pages.len());
                                }
                            });
                            let response = ui.add(egui::TextEdit::singleline(&mut self.content.range).hint_text("1, 3-5").desired_width(f32::INFINITY));
                            self.editor.text_editing |= response.has_focus();
                            if matches!(self.content.format, Format::Png | Format::Jpeg) {
                                ui.add_space(10.);
                                egui::Grid::new("export_image_options").num_columns(2).spacing([12., 8.]).show(ui, |ui| {
                                    ui.label("Format");
                                    egui::ComboBox::from_id_salt("export_image_format").selected_text(if self.content.image_format == Format::Jpeg { "JPEG" } else { "PNG" }).width(120.).show_ui(ui, |ui| {
                                        for (format, label) in [(Format::Png, "PNG"), (Format::Jpeg, "JPEG")] {
                                            if ui.selectable_value(&mut self.content.image_format, format, label).changed() {
                                                self.content.format = format;
                                            }
                                        }
                                    });
                                    ui.end_row();
                                    ui.label("Resolution");
                                    ui.add(egui::DragValue::new(&mut self.content.dpi).range(72.0..=300.0).suffix(" DPI"));
                                    ui.end_row();
                                });
                            }
                            ui.add_space(14.);
                            if ui.add(ActionButton::new(Icon::Export, "Export…").primary()).clicked() {
                                action = "export";
                            }
                        });
                        if !matches!(self.content.format, Format::Png | Format::Jpeg) {
                            ui.add_space(8.);
                            ui.label(RichText::new("Scanned pages need Recognize Text first.").small().color(theme::muted()));
                        }
                        ui.add_space(16.);
                        ui.separator();
                        ui.add_space(8.);
                        if ui.add_enabled(ready, ActionButton::new(Icon::Check, "Document health…")).clicked() { action = "document_health"; }
                        if ui.add_enabled(ready, ActionButton::new(Icon::Shield, "Prepare for sharing…")).clicked() { action = "sharing"; }
                        ui.add_space(8.);
                        ui.collapsing("More PDF tools", |ui| {
                            ui.label(RichText::new("Create a PDF").family(ui::semibold()));
                            for (icon, label, key) in [(Icon::Plus, "New blank PDF", "blank"), (Icon::Import, "Images to PDF…", "images"), (Icon::Text, "Markdown / Word to PDF…", "document")] {
                                if ui.add(ActionButton::new(icon, label)).clicked() { action = key; }
                            }
                            ui.add_space(8.);
                            ui.separator();
                            for (icon, label, hint, key) in [
                                (Icon::Library, "Multiple pages per sheet…", "Arrange smaller pages on new sheets, with margins, headers and a watermark.", "nup"),
                                (Icon::Flatten, "Flatten PDF…", "Turn pages into images, burning in annotations and form fields. The result can still be signed.", "flatten"),
                                (Icon::Extract, "Reduce File Size…", "Make pictures and scans smaller. Text and drawings stay sharp.", "shrink"),
                                (Icon::Ocr, "Recognize Text…", "Make scanned pages searchable, selectable and copyable on this computer.", "ocr"),
                            ] {
                                if ui.add_enabled(ready, ActionButton::new(icon, label)).on_hover_text(hint).clicked() { action = key; }
                            }
                        });
                    });
                    if self.content.busy {
                        ui.spinner();
                        ui.label("Converting…");
                    }
                });
            });
        match action {
            "document_health" => self.open_health(ctx),
            "sharing" => self.request_sharing(),
            "shrink" => self.request_shrink(),
            "ocr" => self.request_ocr(),
            "blank" => self.new_blank(ctx),
            "images" | "document" => self.import_conversion(ctx, action == "images"),
            "export" => self.export_conversion(ctx),
            "nup" => self.open_nup(),
            "flatten" => self.request_flatten(),
            _ => {}
        }
    }
    pub(super) fn import_conversion(&mut self, ctx: &egui::Context, images: bool) {
        let paths = if images {
            self.native_picks(
                rfd::FileDialog::new()
                    .set_title("Images to PDF • one image per page at 144 DPI")
                    .add_filter("Images", &["png", "jpg", "jpeg"]),
            )
        } else {
            self.native_pick(
                rfd::FileDialog::new()
                    .set_title("Text document to PDF")
                    .add_filter("Text documents", &["md", "txt", "docx"]),
            )
            .map(|p| vec![p])
        };
        let Some(paths) = paths else { return };
        let Some(destination) = self.native_save(
            rfd::FileDialog::new()
                .set_title("Create PDF • choose a new filename")
                .add_filter("PDF", &["pdf"])
                .set_file_name("converted.pdf"),
        ) else {
            return;
        };
        let tx = self.content.output_tx.clone();
        let wake = ctx.clone();
        self.content.busy = true;
        std::thread::spawn(move || {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> anyhow::Result<_> {
                    let bytes = if images {
                        anyhow::ensure!(paths.len() <= 200, "Select at most 200 images");
                        let mut inputs = vec![];
                        let mut total = 0;
                        for p in &paths {
                            let input = convert::read_bounded(p, 32 * 1024 * 1024)?;
                            total += input.len();
                            anyhow::ensure!(
                                total <= 256 * 1024 * 1024,
                                "Combined images exceed 256 MB"
                            );
                            inputs.push(input);
                        }
                        convert::images_to_pdf(&inputs, 144.)?
                    } else {
                        let path = &paths[0];
                        let input = convert::read_bounded(path, 32 * 1024 * 1024)?;
                        let word = path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("docx"));
                        let text = if word {
                            convert::docx_text(&input)?
                        } else {
                            String::from_utf8(input)?
                        };
                        convert::text_to_pdf(
                            &text,
                            word || path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("md")),
                        )?
                    };
                    mypdf_milestone0::write_new(&destination, &bytes)?;
                    Ok((
                        format!("Created {}", destination.display()),
                        Some(destination),
                    ))
                }))
                .map_err(|_| "Conversion could not be completed. Inputs are unchanged.".into())
                .and_then(|r| r.map_err(|e| format!("{e:#}")));
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
    fn export_conversion(&mut self, ctx: &egui::Context) {
        if !self.apply_pending_annotation() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(session) = &tab.session else { return };
        let pages = match mypdf_milestone0::pages::parse_range(&self.content.range, tab.pages.len())
        {
            Ok(p) => p,
            Err(e) => {
                self.status = Some((format!("{e:#}"), true));
                return;
            }
        };
        let source = session.source.clone();
        let annotations = session.annotations.clone();
        let revision = session.revision();
        let format = self.content.format;
        let dpi = self.content.dpi;
        let stem = tab
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let destination = if matches!(format, Format::Png | Format::Jpeg) {
            menu::with_file_dialog(self._native_menu.as_ref(), || {
                rfd::FileDialog::new()
                    .set_title("Choose parent folder • creates a fresh image folder")
                    .pick_folder()
            })
            .map(|p| p.join(format!("{stem}-images-{:08x}", rand::random::<u32>())))
        } else {
            self.native_save(
                rfd::FileDialog::new()
                    .set_title("Export text • choose a new filename")
                    .set_file_name(format!("{stem}.{}", format.extension()))
                    .set_directory(tab.path.parent().unwrap_or(std::path::Path::new("."))),
            )
        };
        let Some(mut destination) = destination else {
            return;
        };
        if !matches!(format, Format::Png | Format::Jpeg) {
            match destination.extension() {
                None => {
                    destination.set_extension(format.extension());
                }
                Some(ext) if ext.eq_ignore_ascii_case(format.extension()) => {}
                _ => {
                    self.status = Some((
                        format!(
                            "Use a .{} filename for this conversion.",
                            format.extension()
                        ),
                        true,
                    ));
                    return;
                }
            }
        }
        let tx = self.content.output_tx.clone();
        let wake = ctx.clone();
        self.content.busy = true;
        std::thread::spawn(move || {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> anyhow::Result<_> {
                    let bytes = if revision == 0 {
                        source.to_vec()
                    } else {
                        mypdf_milestone0::annotations::export(&source, &annotations)?
                    };
                    if matches!(format, Format::Png | Format::Jpeg) {
                        convert::export_images(&bytes, &pages, format, dpi, &destination)?;
                    } else {
                        let out = convert::export_text(&bytes, &pages, format)?;
                        mypdf_milestone0::write_new(&destination, &out)?;
                    }
                    Ok((format!("Exported {}", destination.display()), None))
                }))
                .map_err(|_| "Conversion failed; source PDF is unchanged.".into())
                .and_then(|r| r.map_err(|e| format!("{e:#}")));
            let _ = tx.send(result);
            wake.request_repaint();
        });
    }
}

impl Viewer {
    pub(super) fn live_text_has_focus(&self, ctx: &egui::Context) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let focused = ctx.memory(|m| m.focused());
        ["inline_new_text", "inline_existing_text"]
            .iter()
            .any(|name| focused == Some(egui::Id::new((tab.id, tab.page, *name))))
    }

    pub(super) fn paste_image_over_text(&mut self, ctx: &egui::Context, clip: clipboard::Clip) {
        if self.content.busy || self.organizer.busy {
            return;
        }
        let Some(id) = self
            .tabs
            .get(self.active)
            .filter(|t| t.session.as_ref().is_some_and(|s| s.editable))
            .map(|t| t.id)
        else {
            return;
        };
        if self.content.pending_text() == Some(id) {
            self.content.after_text = Some(AfterText::PasteImage(id, clip));
            self.content.new_commit = true;
            self.finish_new_text(ctx);
        } else {
            // An untouched placeholder is not document content.
            self.content.clear_new_text();
            self.content.add_target = None;
            self.content.new_placed = false;
            self.paste_after_text(ctx, id, clip);
        }
    }

    fn paste_after_text(&mut self, ctx: &egui::Context, id: u64, clip: clipboard::Clip) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.active = index;
        self.content.add_target = None;
        self.content.new_placed = false;
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        self.paste_clip(ctx, clip);
    }

    pub(super) fn delete_live_text(&mut self, ctx: &egui::Context) {
        if self.content.busy
            || !self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.session.as_ref().is_some_and(|s| s.editable))
        {
            return;
        }
        self.content.next_existing = None;
        self.content.next_text = None;
        self.content.after_text = None;
        if let Some(draft) = &mut self.content.existing {
            // Use the existing content/annotation transaction so Undo restores it.
            draft.text.clear();
            self.content.new_commit = true;
            self.finish_new_text(ctx);
        } else {
            self.content.clear_new_text();
            self.content.add_target = None;
            self.content.new_placed = false;
            self.content.new_commit = false;
        }
    }

    fn begin_add_after_existing(&mut self) {
        if let Some(target) = self.content.add_after_existing.take() {
            self.content.arm_text_insertion(target);
        }
    }
    fn finish_existing_text(&mut self, ctx: &egui::Context) {
        if let Some(draft) = &mut self.content.existing {
            draft.fit_transformed_text(ctx);
        }
        let Some(draft) = &self.content.existing else {
            return;
        };
        let Some(index) = self.tabs.iter().position(|t| t.id == draft.key.0) else {
            return;
        };
        if self.blocked_by_overflow(index, ctx) {
            return;
        }
        let Some(mut draft) = self.content.existing.clone() else {
            return;
        };
        let tab = &mut self.tabs[index];
        let Some(session) = &mut tab.session else {
            return;
        };
        if session.revision() != draft.key.1 || !session.editable {
            self.content.after_text = None;
            self.content.next_existing = None;
            self.status = Some((
                "This document changed. Cancel the text edit and select it again.".into(),
                true,
            ));
            return;
        }
        if draft.changed() {
            let original_operator = draft.original_operator(self.content.inspection.as_ref());
            match draft.target {
                InlineTarget::Block(block) => {
                    // Include the writer's last line, but don't export extra
                    // caret padding beyond the page after a successful fit.
                    if block.rotation == 0.
                        && block.needs_layout(draft.text != draft.original, draft.rect)
                        && block.transformed.as_ref().is_none_or(|a| !a.flip_y)
                        && let Some(fit) = &block.fit
                        && let Some(size) = tab.pages.get(draft.key.2)
                    {
                        draft.rect[3] = draft.rect[3]
                            .max(draft.rect[1] + fit.height)
                            .min(size.height);
                    }
                    let previous = self.active;
                    self.active = index;
                    self.content_change(
                        ctx,
                        Edit::Block {
                            rotation: (block.rotation != block.initial_rotation)
                                .then_some(block.rotation),
                            original_operator,
                            page: draft.key.2 as u32 + 1,
                            block: block_replacement(
                                *block,
                                draft.text,
                                draft.rect,
                                draft.size,
                                draft.color,
                            ),
                        },
                    );
                    self.content.replacing_text = self.content.busy;
                    self.active = previous;
                    return;
                }
                InlineTarget::Run(operator) => {
                    let previous = self.active;
                    self.active = index;
                    self.content_change(
                        ctx,
                        Edit::Text {
                            page: draft.key.2 as u32 + 1,
                            ordinal: operator,
                            original: draft.original,
                            replacement: draft.text,
                        },
                    );
                    self.content.replacing_text = self.content.busy;
                    self.active = previous;
                    return;
                }
                InlineTarget::Annotation(id) => {
                    let mut annotations = session.annotations.clone();
                    let Some(a) = annotations.iter_mut().find(|a| a.id == id) else {
                        return;
                    };
                    if draft.text.is_empty() {
                        annotations.retain(|a| a.id != id);
                    } else {
                        let galley = ctx.fonts_mut(|f| {
                            f.layout(
                                draft.text.clone(),
                                FontId::new(
                                    a.style.font_size,
                                    egui::FontFamily::Name("annotation".into()),
                                ),
                                theme::ink(),
                                (a.rect[2] - a.rect[0] - 8.).max(1.),
                            )
                        });
                        let bottom = a.rect[1] + galley.size().y + 8.;
                        if bottom > tab.pages[draft.key.2].height {
                            self.status=Some(("The text would extend beyond the page. Shorten it or enlarge/move the text box.".into(),true));
                            self.content.after_text = None;
                            return;
                        }
                        a.rect[3] = a.rect[3].max(bottom);
                        a.kind = mypdf_milestone0::annotations::Kind::Text { text: draft.text };
                    }
                    if let Err(e) = session.commit(annotations) {
                        self.status = Some((format!("{e:#}"), true));
                        self.content.after_text = None;
                        return;
                    }
                    self.editor.draft = None;
                    self.status = Some(("Text updated • Save to keep your changes".into(), false));
                }
            }
        }
        self.content.existing = self.content.next_existing.take();
        self.content.exit_text_tool = false;
        if let Some(draft) = &mut self.content.existing {
            draft.key.1 = self.tabs[index].session.as_ref().unwrap().revision();
        }
        self.begin_add_after_existing();
        if let Some(action) = self.content.after_text.take() {
            match action {
                AfterText::Save(id, intent) => {
                    if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                        self.active = index;
                        self.save_intent = intent;
                        self.save_dialog(ctx);
                    }
                }
                AfterText::SaveBatch(purpose) => self.begin_save_batch(purpose, ctx),
                AfterText::Close(id) => self.request_close(id, ctx),
                AfterText::Undo(id, page) => self.undo_finished_text(id, page, ctx),
                AfterText::PasteImage(id, clip) => self.paste_after_text(ctx, id, clip),
            }
        }
    }
    // Use the same page, revision and text layers as canvas hit testing.
    // A scan may contain invisible OCR text, and notes belong to Annotate.
    pub(super) fn empty_page_hint(&self) -> Option<&'static str> {
        let tab = self.tabs.get(self.active)?;
        let session = tab.session.as_ref()?;
        let info = self.fresh_inspection().filter(|i| i.key.2 == tab.page)?;
        if !session.editable
            || info.text.as_ref().ok()?.iter().any(|r| r.rect.is_some())
            || session
                .annotations
                .iter()
                .any(|a| context::editable_layer(a, tab.page))
        {
            return None;
        }
        Some(
            if info.images.as_ref().is_ok_and(|images| !images.is_empty()) {
                "Choose Insert → Text to type over an image. To search a scan, use Recognize Text."
            } else {
                "Choose Insert → Text, then click where you want to type."
            },
        )
    }

    fn existing_text_panel(&mut self, ctx: &egui::Context) {
        let current = self.tabs.get(self.active).map(|t| (t.id, t.page));
        let empty_hint = self.empty_page_hint();
        let inspection = self
            .fresh_inspection()
            .filter(|i| current.is_some_and(|(_, page)| i.key.2 == page));
        let inspection_error = inspection
            .and_then(|info| info.text.as_ref().err())
            .cloned();
        let page_size = self
            .tabs
            .get(self.active)
            .and_then(|t| t.pages.get(t.page))
            .copied();
        let mut cancel = false;
        let mut add_text = false;
        let editable = self
            .tabs
            .get(self.active)
            .and_then(|t| t.session.as_ref())
            .is_some_and(|s| s.editable)
            && !self.content.busy
            && !self.organizer.busy;
        panels::right("content_inspector", 290., 270.0..=380.0)
            .frame(egui::Frame::new().fill(theme::paper()).inner_margin(18.))
            .show(ctx, |ui| {
                let editing = !self.content.replacing_text && self.content.existing.as_ref().is_some_and(|draft| current == Some((draft.key.0, draft.key.2)));
                if self.content.link.is_some() {
                    self.text_inspector_heading(ui, "Add link");
                    ui.add_space(8.);
                    ui.label("Click a word or drag over an area, then choose a website, email address or page.");
                    ui.weak("Press Esc to cancel.");
                    return;
                }
                self.text_inspector_heading(ui, if editing { "Edit text" } else { "Edit PDF" });
                if editing {
                    cancel = self.text_edit_actions(ui, !self.content.busy);
                }
                egui::ScrollArea::vertical().id_salt("text_inspector_scroll").show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 10.);
                    ui.add_space(12.);
                    if self.content.table_selection.is_some_and(|(key,_)|current==Some((key.0,key.2))) && ui.add_enabled(!self.content.busy,ActionButton::new(Icon::Table,"Detect table in selection")).clicked(){self.content.context.detect_table_area=true;}

                    if editing && let Some(draft) = &mut self.content.existing {
                        ui.label(RichText::new(format!("{} words · {} characters", draft.text.split_whitespace().count(), draft.text.chars().count())).small().color(theme::muted()));
                        if let InlineTarget::Block(block) = &mut draft.target {
                            ui.add_space(12.);
                            ui.add_enabled_ui(!self.content.busy, |ui| {
                                let old_alignment = block.alignment;
                                formatting::panel(ui, &draft.text, &mut block.spans, &block.selected_chars,
                                    &mut block.font, &mut draft.size, &mut draft.color, &mut block.alignment);
                                if old_alignment != block.alignment { block.preserve_layout = false; }
                                ui.add_space(12.);
                                text_rotation_controls(ui, &mut block.rotation);
                                ui.add_space(8.);
                                if ui.add_enabled(!block.layout.is_empty(), egui::Checkbox::new(&mut block.preserve_layout, "Preserve original line spacing")).changed() && block.preserve_layout {
                                    block.alignment = Alignment::Left;
                                }
                                ui.label(RichText::new("Keeps line breaks, indentation and paragraph gaps. Turn off for evenly spaced lines.").small().color(theme::muted()));
                                if block.preserve_layout && let Some(first) = block.layout.first_mut() {
                                    let maximum = (draft.rect[2] - draft.rect[0] - draft.size).max(0.);
                                    editing::property_slider(ui, "First line indent", &mut first.left, 0.0..=maximum, " pt");
                                }
                                if block.preserve_layout && block.layout.len() > 1 && let Some(page) = page_size {
                                    let first = block.layout[0].baseline;
                                    let last = block.layout.last().unwrap().baseline;
                                    let gaps = (block.layout.len() - 1) as f32;
                                    let mut spacing = (last - first) / gaps;
                                    let max = ((page.height - draft.rect[1] - first - draft.size * 0.3) / gaps).max(1.);
                                    let before = spacing;
                                    let maximum = max.min(144.).max(spacing);
                                    editing::property_slider(ui, "Line spacing", &mut spacing, 1.0..=maximum, " pt");
                                    if (spacing-before).abs() > 0.001 {
                                        scale_line_spacing(&mut block.layout, spacing);
                                        draft.rect[3] = (draft.rect[1] + block.layout.last().unwrap().baseline + draft.size * 0.3).min(page.height);
                                    }
                                    ui.weak("Adjusts all lines in this region; paragraph gaps stay proportional.");
                                }

                                ui.add_space(8.);
                                ui.separator();
                                ui::caption(ui, "Position & size");
                                if let Some(page) = page_size {
                                    let mut x = draft.rect[0];
                                    let mut y = draft.rect[1];
                                    let mut width = draft.rect[2] - x;
                                    let height = draft.rect[3] - y;
                                    let mut changed = false;
                                    for (label, value, maximum) in [("Left", &mut x, (page.width-width).max(0.)), ("Top", &mut y, (page.height-height).max(0.)), ("Width", &mut width, (page.width-draft.rect[0]).max(1.))] {
                                        let minimum = if label == "Width" {1.} else {0.};
                                        let old = *value;
                                        editing::property_slider(ui, label, value, minimum..=maximum, " pt");
                                        changed |= old != *value;
                                    }
                                    ui.weak(format!("Height: {height:.1} pt · Auto"));
                                    if changed { draft.rect = [x, y, (x+width).min(page.width), (y+height).min(page.height)]; }
                                }
                                ui.label(RichText::new("Narrower widths wrap long lines. Height grows and shrinks with the lines.").small().color(theme::muted()));
                                ui.add_space(8.);

                            });
                        } else {
                            ui.label(RichText::new(&draft.font).color(theme::muted()));
                            ui.label(RichText::new(format!("{:.1} pt", draft.size)).color(theme::muted()));
                            if draft.geometry.as_ref().is_some_and(|g|g.vertical) {
                                ui.weak("Vertical text · Keep the same character count to preserve column spacing.");
                            } else {
                            let mut rotation = 0.;
                            if text_rotation_controls(ui, &mut rotation) && let Some(page) = page_size
                                && let Some(mut replacement) = selected_block(vec![draft.clone()], draft.rect, page) {
                                if let InlineTarget::Block(block) = &mut replacement.target { block.rotation = rotation; }
                                replacement.focus = false;
                                *draft = replacement;
                            }
                            }
                        }
                    } else {
                        if self.content.loading {
                            ui.spinner();
                            ui.weak("Checking this page…");
                        } else if let Some(error) = &inspection_error {
                            ui.label(RichText::new(error).small().color(theme::muted()));
                        } else if let Some(hint) = empty_hint {
                            ui.label(RichText::new("No editable text on this page.").size(15.).color(theme::ink()));
                            ui.label(RichText::new(hint).color(theme::muted()));
                            add_text = ui.add_enabled(editable, ActionButton::new(Icon::Text, "Text").primary().tooltip("Add text to this page")).clicked();
                        } else if self.content.area_mode {
                            ui.label("Drag around the lines you want to edit together.");
                        } else if editable {
                            ui.label(RichText::new("Click text or an image to edit it.").size(15.).color(theme::ink()));
                            ui.add_space(12.);
                            ui.label(RichText::new("Drag around several lines to edit them together. Choose Insert → Text to add new text.").color(theme::muted()));
                        } else if !self.content.busy && !self.organizer.busy {
                            ui.weak("This PDF is read-only.");
                        }
                        if let Some(hint) = &self.content.selection_hint { ui.add_space(12.); ui.label(RichText::new(hint).color(theme::muted())); }
                    }
                    if self.content.busy { ui.spinner(); ui.label("Applying text…"); }
                });
            });
        if add_text {
            self.start_text_insertion(ctx);
            self.status = Some(("Click anywhere on the page to add text.".into(), false));
        }
        if cancel {
            self.content.existing = None;
            self.content.next_existing = None;
            self.content.after_text = None;
            self.content.add_after_existing = None;
        }
    }
}

fn pdf_preview_font(name: &str) -> egui::FontFamily {
    text_style::pdf_face_index(name)
        .and_then(|i| text_style::fonts().get(i))
        .map(|f| egui::FontFamily::Name(f.ui_name().into()))
        .unwrap_or(egui::FontFamily::Proportional)
}

fn annotation_candidate(a: &mypdf_milestone0::annotations::Annotation, key: Key) -> InlineText {
    let text = a.kind.text().unwrap_or_default().to_string();
    let target = if let Some(layer) = &a.object.text {
        let spans = layer.local_spans(&a.style);
        let font = spans
            .first()
            .and_then(|s| {
                text_style::fonts()
                    .iter()
                    .position(|f| Some(&f.path) == s.font.as_ref())
            })
            .unwrap_or(0);
        InlineTarget::Block(Box::new(BlockDraft {
            fit: None,
            rotation: a.rotation,
            initial_rotation: a.rotation,
            transformed: Some(a.clone()),
            selection: text_block::Selection {
                runs: vec![],
                annotations: vec![(a.id.clone(), text.clone())],
            },
            masks: vec![a.bounds()],
            initial_spans: spans.clone(),
            spans,
            styled_text: text.clone(),
            selected_chars: None,
            font,
            alignment: layer.alignment,
            initial_alignment: layer.alignment,
            initial: (font, a.style.font_size, a.style.color, a.rect[2], a.rect[3]),
            initial_origin: [a.rect[0], a.rect[1]],
            layout: vec![],
            initial_layout: vec![],
            preserve_layout: false,
        }))
    } else {
        InlineTarget::Annotation(a.id.clone())
    };
    InlineText {
        key,
        target,
        geometry: None,
        original: text.clone(),
        text,
        rect: if a.object.text.is_some() {
            a.rect
        } else {
            a.bounds()
        },
        size: a.style.font_size,
        color: a.style.color,
        font: "Text box".into(),
        focus: true,
    }
}

fn block_replacement(
    block: BlockDraft,
    text: String,
    rect: [f32; 4],
    size: f32,
    color: [f32; 3],
) -> text_block::Replacement {
    text_block::Replacement {
        layout: if block.preserve_layout && block.alignment == Alignment::Left {
            mypdf_milestone0::rich_text::edited_layout(
                &block.styled_text,
                &text,
                &block.layout,
                size * 1.3,
            )
        } else {
            vec![]
        },
        spans: mypdf_milestone0::rich_text::edited(&block.styled_text, &text, &block.spans),
        selection: block.selection,
        text,
        rect: [rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]],
        size,
        color,
        format: TextFormat {
            font: text_style::fonts().get(block.font).map(|f| f.path.clone()),
            alignment: block.alignment,
        },
    }
}

/// A click edits one visual line, including adjacent fragments with different
/// styles. Other lines are included only by the explicit rectangular selection.
fn line_at(clicked: InlineText, candidates: &[InlineText], page: PageSize) -> InlineText {
    if !matches!(clicked.target, InlineTarget::Run(_)) {
        return clicked;
    }
    if clicked.geometry.as_ref().is_some_and(|g| g.vertical) {
        return clicked;
    }
    let mut selected = vec![clicked.clone()];
    loop {
        let next = candidates
            .iter()
            .find(|candidate| {
                matches!(candidate.target, InlineTarget::Run(_))
                    && !selected.iter().any(|a| a.target == candidate.target)
                    && clicked.geometry.is_some()
                    && candidate.geometry.is_some()
                    && same_text_baseline(&clicked, candidate)
                    && selected.iter().any(|a| {
                        let gap =
                            (candidate.rect[0] - a.rect[2]).max(a.rect[0] - candidate.rect[2]);
                        gap < a.size.max(candidate.size) * 1.5
                    })
            })
            .cloned();
        let Some(next) = next else { break };
        selected.push(next);
        if selected.len() >= 200 {
            break;
        }
    }
    let area = clicked.rect;
    selected_block(selected, area, page).unwrap_or(clicked)
}

fn same_text_baseline(a: &InlineText, b: &InlineText) -> bool {
    if let (Some(a_layout), Some(b_layout)) = (&a.geometry, &b.geometry) {
        same_run_baseline(a_layout, a.size, b_layout, b.size)
    } else {
        // Missing font metrics: require strong vertical overlap, never infer a
        // paragraph from similar font sizes or left edges.
        let overlap = a.rect[3].min(b.rect[3]) - a.rect[1].max(b.rect[1]);
        overlap > (a.rect[3] - a.rect[1]).min(b.rect[3] - b.rect[1]) * 0.6
    }
}

fn same_run_baseline(
    a_layout: &document::RunLayout,
    a_size: f32,
    b_layout: &document::RunLayout,
    b_size: f32,
) -> bool {
    let direction = a_layout.direction;
    let parallel = direction[0] * b_layout.direction[0] + direction[1] * b_layout.direction[1];
    let dx = b_layout.origin[0] - a_layout.origin[0];
    let dy = b_layout.origin[1] - a_layout.origin[1];
    // A shaper can position two nonspacing marks on opposite sides of
    // the same baseline. Each can be a quarter em from its base. Allow
    // their combined offset only within one marked-content span.
    let mark = |run: &document::RunLayout| {
        run.origin == run.end
            && !run.text.is_empty()
            && run
                .text
                .chars()
                .all(|c| unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::NSM)
    };
    let paired_marks = mark(a_layout)
        && mark(b_layout)
        && a_layout
            .actual_text
            .as_ref()
            .zip(b_layout.actual_text.as_ref())
            .is_some_and(|(x, y)| std::sync::Arc::ptr_eq(x, y));
    let tolerance = if paired_marks { 0.5 } else { 0.25 };
    parallel > 0.99
        && (dx * direction[1] - dy * direction[0]).abs() < a_size.min(b_size) * tolerance
}

fn selected_block(
    mut items: Vec<InlineText>,
    area: [f32; 4],
    page_size: PageSize,
) -> Option<InlineText> {
    if items.is_empty()
        || items.iter().any(|item| {
            item.transformed_preview().is_some()
                || item.geometry.as_ref().is_some_and(|g| {
                    g.vertical || g.direction[0] < 0.999 || g.direction[1].abs() > 0.01
                })
        })
    {
        // The positioned editor works in horizontal page coordinates. Keep
        // affine text in its original PDF font/matrix through the run editor.
        return None;
    }
    items.sort_by(|a, b| {
        a.geometry
            .as_ref()
            .map_or(a.rect[1] + a.size * 0.8, |g| g.origin[1])
            .total_cmp(
                &b.geometry
                    .as_ref()
                    .map_or(b.rect[1] + b.size * 0.8, |g| g.origin[1]),
            )
            .then(a.rect[0].total_cmp(&b.rect[0]))
    });
    // Reassemble fragments from a visual line, then order lines top to bottom.
    let mut lines: Vec<Vec<InlineText>> = Vec::new();
    for item in items {
        if let Some(line) = lines.last_mut()
            && line.first().is_some_and(|a| same_text_baseline(a, &item))
        {
            line.push(item);
        } else {
            lines.push(vec![item]);
        }
    }
    for line in &mut lines {
        line.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    }
    let first = lines.first()?.first()?.clone();
    let mut selection = text_block::Selection {
        runs: vec![],
        annotations: vec![],
    };
    let mut masks = Vec::new();
    let mut paragraphs = Vec::new();
    let mut spans = Vec::new();
    let mut byte_offset = 0;
    let mut layout = Vec::new();
    for line in lines {
        let first = &line[0];
        let origin = first
            .geometry
            .as_ref()
            .map(|g| g.origin)
            .unwrap_or([first.rect[0], first.rect[1] + first.size * 0.8]);
        layout.push(mypdf_milestone0::rich_text::LineLayout {
            start: byte_offset,
            left: origin[0],
            baseline: origin[1],
        });
        let mut text = String::new();
        let span_start = spans.len();
        let rtl = line.iter().any(|item| {
            matches!(item.target, InlineTarget::Run(_)) && text_order::contains_rtl(&item.text)
        });
        let mut previous: Option<&InlineText> = None;
        for item in &line {
            if let Some(prev) = previous
                && !text.ends_with(char::is_whitespace)
                && item.geometry.as_ref().is_none_or(|g| g.origin != g.end)
                && !item.text.starts_with(char::is_whitespace)
                && prev
                    .geometry
                    .as_ref()
                    .zip(item.geometry.as_ref())
                    .is_some_and(|(previous, next)| previous.needs_space_before(next))
            {
                text.push(' ');
            }
            let start = byte_offset + text.len();
            let font =
                text_style::pdf_face_index(&item.font).map(|i| text_style::fonts()[i].path.clone());
            // Spaces between fragments inherit the preceding face.
            if let Some(previous) = spans.last_mut() {
                let previous: &mut mypdf_milestone0::rich_text::Span = previous;
                previous.range.end = start;
            }
            let display_text = if item.text == item.original {
                item.geometry
                    .as_ref()
                    .map_or(item.text.as_str(), |g| g.text.as_str())
            } else {
                item.text.as_str()
            };
            // Some producers paint a separate space on top of an existing
            // gap in a TJ array. Keep its operator in the removal transaction.
            let overlaid_space = rtl
                && display_text.trim().is_empty()
                && previous.is_some_and(|prev| {
                    prev.geometry
                        .as_ref()
                        .zip(item.geometry.as_ref())
                        .is_some_and(|(a, b)| {
                            b.origin[0] < a.end[0] - item.size * 0.2 && a.text.contains(' ')
                        })
                });
            if !overlaid_space {
                text.push_str(display_text);
            }
            spans.push(mypdf_milestone0::rich_text::Span {
                range: start..byte_offset + text.len(),
                font,
                size: item.size.clamp(4., 144.),
                color: item.color,
            });
            match &item.target {
                InlineTarget::Run(i) => selection.runs.push((*i, item.original.clone())),
                InlineTarget::Annotation(id) => selection
                    .annotations
                    .push((id.clone(), item.original.clone())),
                InlineTarget::Block(_) => return None,
            }
            masks.push(item.rect);
            if !overlaid_space && item.geometry.as_ref().is_none_or(|g| g.origin != g.end) {
                previous = Some(item);
            }
        }
        if rtl {
            let first_rtl = line
                .iter()
                .filter_map(|item| match item.target {
                    InlineTarget::Run(i) => Some((i, text_order::strong_rtl(&item.text)?)),
                    _ => None,
                })
                .min_by_key(|p| p.0)
                .map(|p| p.1);
            let hint = line
                .iter()
                .find_map(|item| item.geometry.as_ref()?.actual_text.as_deref());
            let ordered = text_order::logical(&text, hint, first_rtl)?;
            let physical = spans.split_off(span_start);
            let mut last = None;
            for (range, source) in ordered.clusters {
                let style = physical.partition_point(|s| s.range.end <= byte_offset + source);
                if last == Some(style) {
                    spans.last_mut()?.range.end = byte_offset + range.end;
                } else {
                    let mut span = physical.get(style)?.clone();
                    span.range = byte_offset + range.start..byte_offset + range.end;
                    spans.push(span);
                    last = Some(style);
                }
            }
            text = ordered.text;
        }
        byte_offset += text.len() + 1;
        paragraphs.push(text);
    }
    let text = paragraphs.join("\n");
    let font = text_style::pdf_face_index(&first.font).unwrap_or(0);
    let size = first.size.clamp(4., 144.);
    let x = masks
        .iter()
        .map(|r| r[0])
        .chain(layout.iter().map(|line| line.left))
        .fold(f32::INFINITY, f32::min)
        .max(0.);
    let y = (masks.iter().map(|r| r[1]).fold(f32::INFINITY, f32::min) - size * 0.2).max(0.);
    let right = (masks.iter().map(|r| r[2]).fold(area[2], f32::max) + 8.)
        .max(x + 80.)
        .min(page_size.width);
    let bottom = masks
        .iter()
        .map(|r| r[3])
        .fold(area[3], f32::max)
        .max(
            layout
                .iter()
                .map(|line| line.baseline + size * 0.3)
                .fold(y, f32::max),
        )
        .min(page_size.height);
    if layout.len() != text.split('\n').count() {
        // A legacy multiline annotation already owns its wrapping. Retain its
        // hard breaks through the normal editor rather than inventing origins.
        layout.clear();
    }
    let preserve_layout = !layout.is_empty();
    for line in &mut layout {
        line.left -= x;
        line.baseline -= y;
    }
    Some(InlineText {
        key: first.key,
        geometry: None,
        target: InlineTarget::Block(Box::new(BlockDraft {
            fit: None,
            rotation: 0.,
            initial_rotation: 0.,
            transformed: None,
            selection,
            masks,
            initial_spans: spans.clone(),
            spans,
            styled_text: text.clone(),
            selected_chars: None,
            font,
            alignment: Alignment::Left,
            initial_alignment: Alignment::Left,
            initial: (font, size, first.color, right, bottom),
            initial_origin: [x, y],
            initial_layout: layout.clone(),
            layout,
            preserve_layout,
        })),
        original: text.clone(),
        text,
        rect: [x, y, right, bottom],
        size,
        color: first.color,
        font: first.font,
        focus: true,
    })
}

/// Keep indentation and paragraph-gap proportions when changing baseline spacing.
fn scale_line_spacing(layout: &mut [mypdf_milestone0::rich_text::LineLayout], spacing: f32) {
    if layout.len() < 2 || !spacing.is_finite() || spacing <= 0. {
        return;
    }
    let first = layout[0].baseline;
    let old = (layout.last().unwrap().baseline - first) / (layout.len() - 1) as f32;
    if old <= 0. {
        return;
    }
    for line in layout {
        line.baseline = first + (line.baseline - first) * spacing / old;
    }
}

/// Start or finish rendering the page without a block's words; the texture once ready.
fn erased_page(
    erased: &mut Option<Erased>,
    key: Key,
    block: &BlockDraft,
    session: &mypdf_milestone0::annotations::Session,
    ui: &egui::Ui,
    scale: f32,
) -> Option<([f32; 4], egui::TextureId)> {
    if erased
        .as_ref()
        .is_none_or(|e| e.key != key || e.masks != block.masks)
    {
        let (tx, rx) = mpsc::channel();
        let source = session.source.clone();
        let selection = block.selection.clone();
        let bounds = text_commit::mask_bounds(&block.masks, scale);
        let scale = scale * ui.ctx().pixels_per_point();
        let wake = ui.ctx().clone();
        let (prepared, send) = text_commit::Prepared::start(session, key, &selection).unzip();
        // Use the same annotation snapshot as content_change on later edits.
        let marks = (send.is_some() && key.1 != 0).then(|| session.annotations.clone());
        std::thread::spawn(move || {
            let image = std::panic::catch_unwind(|| {
                let exported;
                let bytes = if let Some(marks) = marks {
                    exported = mypdf_milestone0::annotations::export(&source, &marks).ok()?;
                    &exported[..]
                } else {
                    &source[..]
                };
                text_commit::render_background(
                    bytes,
                    key.2 as u32 + 1,
                    selection,
                    scale,
                    bounds,
                    send,
                )
                .ok()
            })
            .ok()
            .flatten();
            let _ = tx.send(image);
            wake.request_repaint();
        });
        *erased = Some(Erased {
            prepared,
            key,
            masks: block.masks.clone(),
            rx: Some(rx),
            texture: None,
        });
    }
    erased.as_mut()?.texture(ui.ctx())
}

/// Reuse the page already on screen for immediate feedback during a native
/// edit, even while a sharper raster or a new revision is loading.
fn displayed_texture(tab: &Tab, page: usize, pixels_per_unit: f32) -> Option<egui::TextureId> {
    let wanted = viewer::raster_key(page, tab.pages[page], pixels_per_unit, false);
    tab.rasters
        .get(&wanted)
        .or_else(|| {
            tab.rasters
                .iter()
                .filter(|(k, _)| k.page == page && !k.thumbnail)
                .min_by_key(|(k, _)| k.scale.abs_diff(wanted.scale))
                .map(|(_, r)| r)
        })
        .or_else(|| tab.stale.get(&page))
        .map(|r| r.texture.id())
}

/// Until the clean raster arrives, the PDF itself already displays the words.
/// Decide after TextEdit handles input so even a first-frame edit is visible.
fn pending_text_ink(
    painter: &egui::Painter,
    (slot, texture): (egui::layers::ShapeIdx, egui::TextureId),
    draft: &InlineText,
    page: Rect,
    screen: impl Fn([f32; 4]) -> Rect,
) -> bool {
    if !draft.changed() {
        // Suppress only this editor's glyphs. Keep the native caret, selection,
        // focus and IME live, including across mixed-font runs.
        painter.ctx().graphics_mut(|graphics| {
            let list = graphics.entry(painter.layer_id());
            for i in slot.0 + 1..list.next_idx().0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), |shape| {
                    if let egui::Shape::Text(text) = &mut shape.shape {
                        text.override_text_color = Some(Color32::TRANSPARENT);
                    }
                });
            }
        });
        return false;
    }
    // An early edit needs an immediate backdrop. Sample the paper just
    // outside each word from the displayed texture, without a white flash
    // or GPU readback. The precise background replaces it when ready.
    if let InlineTarget::Block(block) = &draft.target {
        let mut mesh = egui::Mesh::with_texture(texture);
        for mask in &block.masks {
            let r = screen(*mask).expand(2.).intersect(page);
            if r.is_positive() {
                let sample = ((r.min - page.min) / page.size()).to_pos2();
                mesh.add_rect_with_uv(r, Rect::from_min_max(sample, sample), Color32::WHITE);
            }
        }
        painter.set(slot, egui::Shape::mesh(mesh));
    }
    true
}

#[derive(Clone, Copy)]
struct TextMoveGesture {
    rect: [f32; 4],
    pointer: egui::Pos2,
}

fn primary_press(input: &egui::InputState) -> Option<egui::Pos2> {
    input.events.iter().find_map(|event| match event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            ..
        } => Some(*pos),
        _ => None,
    })
}

/// egui clears press_origin/total_drag_delta on release. Keep our own origin,
/// including a fast press/move/release delivered together between paint frames.
fn text_move_start(ui: &egui::Ui, response: &egui::Response) -> Option<egui::Pos2> {
    let (press, released, origin) = ui.input(|input| {
        (
            primary_press(input),
            input.pointer.primary_released(),
            input.pointer.press_origin(),
        )
    });
    if response.drag_started() {
        return origin.or(press);
    }
    // A whole drag within one frame never enters egui's persistent drag state.
    // Only accept the handle's visible area in the top interactive layer.
    press.filter(|press| {
        released
            && ui.is_enabled()
            && response.rect.contains(*press)
            && ui.clip_rect().contains(*press)
            && ui.ctx().layer_id_at(*press) == Some(response.layer_id)
    })
}

#[derive(Clone, Copy)]
struct TextBodyGesture {
    origin: egui::Pos2,
    dragging: bool,
}

/// A click still places the caret. A deliberate body drag moves the box;
/// Shift-drag retains character selection in the inline editor.
fn text_body_move(
    ui: &egui::Ui,
    id: egui::Id,
    rect: Rect,
    can_start: bool,
) -> Option<(egui::Pos2, bool)> {
    let (press, origin, pointer, down, released, shift) = ui.input(|i| {
        (
            primary_press(i),
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.modifiers.shift,
        )
    });
    let mut gesture = ui.data(|d| d.get_temp::<TextBodyGesture>(id));
    if press.is_some() {
        gesture = None;
    }
    if gesture.is_none()
        && can_start
        && !shift
        && (down || released)
        && !egui::Popup::is_any_open(ui.ctx())
        && let Some(origin) = press.or(origin)
        && rect.contains(origin)
        && ui.clip_rect().contains(origin)
        && ui.is_enabled()
        && ui.ctx().layer_id_at(origin) == Some(ui.layer_id())
    {
        gesture = Some(TextBodyGesture {
            origin,
            dragging: false,
        });
    }
    let result = gesture.as_mut().and_then(|g| {
        let started = !g.dragging && pointer.is_some_and(|p| p.distance(g.origin) >= 4.);
        g.dragging |= started;
        g.dragging.then_some((g.origin, started))
    });
    ui.data_mut(|d| {
        if down && let Some(g) = gesture {
            d.insert_temp(id, g);
        } else {
            d.remove::<TextBodyGesture>(id);
        }
    });
    result
}

fn cached_text_height(
    cache: &mut Option<TextFit>,
    text: &str,
    spans: &[mypdf_milestone0::rich_text::Span],
    width: f32,
    origins: &[mypdf_milestone0::rich_text::LineLayout],
) -> f32 {
    if cache.as_ref().is_none_or(|fit| {
        fit.layout.is_some()
            || fit.origins != origins
            || fit.text != text
            || fit.spans != spans
            || (fit.width - width).abs() > 0.001
    }) {
        *cache = Some(TextFit::measure(text, width, spans, origins, cache.take()));
    }
    cache.as_ref().map_or(0., |fit| fit.height)
}

#[derive(Clone)]
struct TextWidthGesture {
    original: mypdf_milestone0::annotations::Annotation,
    pointer: egui::Pos2,
}

fn text_width_centers(
    a: &mypdf_milestone0::annotations::Annotation,
    page: Rect,
    scale: f32,
) -> [egui::Pos2; 2] {
    [a.rect[0], a.rect[2]].map(|x| {
        let p = a.rotated([x, (a.rect[1] + a.rect[3]) / 2.]);
        page.min + vec2(p[0], p[1]) * scale
    })
}

fn resized_text_width(
    a: &mypdf_milestone0::annotations::Annotation,
    delta: egui::Vec2,
    edge: usize,
    max_width: f32,
) -> [f32; 4] {
    let (sin, cos) = a.rotation.to_radians().sin_cos();
    let dx = (delta.x * cos + delta.y * sin) * if a.flip_x { -1. } else { 1. };
    let width =
        ((a.rect[2] - a.rect[0]) + if edge == 0 { -dx } else { dx }).clamp(10., max_width.max(10.));
    let fixed_x = if edge == 0 { a.rect[2] } else { a.rect[0] };
    let anchor = a.rotated([fixed_x, a.rect[1]]);
    let mut out = a.clone();
    out.rect[2] = out.rect[0] + width;
    let fixed_x = if edge == 0 { out.rect[2] } else { out.rect[0] };
    let next = out.rotated([fixed_x, out.rect[1]]);
    for i in 0..4 {
        out.rect[i] += anchor[i % 2] - next[i % 2];
    }
    out.rect
}

fn text_width_cursor(rotation: f32) -> egui::CursorIcon {
    let angle = rotation.rem_euclid(180.);
    if !(22.5..157.5).contains(&angle) {
        egui::CursorIcon::ResizeHorizontal
    } else if angle < 67.5 {
        egui::CursorIcon::ResizeNwSe
    } else if angle < 112.5 {
        egui::CursorIcon::ResizeVertical
    } else {
        egui::CursorIcon::ResizeNeSw
    }
}

fn text_width_target(center: egui::Pos2) -> Rect {
    Rect::from_center_size(center, egui::Vec2::splat(ui::target_size(18.)))
}

fn text_width_interaction(
    ui: &egui::Ui,
    a: &mypdf_milestone0::annotations::Annotation,
    page: Rect,
    scale: f32,
    id: egui::Id,
) -> (Option<[f32; 4]>, bool) {
    let mut result = None;
    let mut owns = false;
    let cursor = text_width_cursor(a.rotation);
    for (edge, center) in text_width_centers(a, page, scale).into_iter().enumerate() {
        let id = id.with(edge);
        let response = ui
            .interact(text_width_target(center), id, egui::Sense::drag())
            .on_hover_cursor(cursor)
            .on_hover_text("Resize text width; height follows the lines");
        let press = ui.input(primary_press);
        let over = |p: egui::Pos2| {
            response.rect.contains(p)
                && ui.clip_rect().contains(p)
                && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
        };
        let (down, hover_pos) = ui.input(|i| (i.pointer.primary_down(), i.pointer.hover_pos()));
        let hover = !down && hover_pos.is_some_and(over);
        let begin = press.filter(|p| {
            over(*p)
                && ui.is_enabled()
                && !ui.input(|i| i.modifiers.shift)
                && !egui::Popup::is_any_open(ui.ctx())
        });
        if let Some(pointer) = begin {
            ui.ctx().set_dragged_id(id);
            ui.data_mut(|d| {
                d.insert_temp(
                    id,
                    TextWidthGesture {
                        original: a.clone(),
                        pointer,
                    },
                )
            });
        }
        owns |= hover || begin.is_some();
        if hover {
            ui.ctx().set_cursor_icon(cursor);
        }
        if let Some(gesture) = ui.data(|d| d.get_temp::<TextWidthGesture>(id))
            && let Some(pointer) = ui.input(|i| i.pointer.interact_pos())
        {
            result = Some(resized_text_width(
                &gesture.original,
                (pointer - gesture.pointer) / scale,
                edge,
                page.width().hypot(page.height()) / scale,
            ));
            owns = true;
            ui.ctx().set_cursor_icon(cursor);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            ui.data_mut(|d| d.remove::<TextWidthGesture>(id));
        }
    }
    (result, owns)
}

fn paint_text_width_handles(
    painter: &egui::Painter,
    a: &mypdf_milestone0::annotations::Annotation,
    page: Rect,
    scale: f32,
) {
    for center in text_width_centers(a, page, scale) {
        painter.circle_filled(center, theme::handle_radius(5.), Color32::WHITE);
        painter.circle_stroke(
            center,
            theme::handle_radius(5.),
            Stroke::new(1.5, theme::accent()),
        );
    }
}

fn paint_text_bounds(
    painter: &egui::Painter,
    a: &mypdf_milestone0::annotations::Annotation,
    page: Rect,
    scale: f32,
    color: Color32,
) {
    let [x, y, r, b] = a.rect;
    let points = [[x, y], [r, y], [r, b], [x, b], [x, y]].map(|p| {
        let p = a.rotated(p);
        page.min + vec2(p[0], p[1]) * scale
    });
    painter.extend(egui::Shape::dashed_line(
        &points,
        Stroke::new(1., color),
        5.,
        4.,
    ));
    paint_text_width_handles(painter, a, page, scale);
}

fn text_body_hit(
    ui: &egui::Ui,
    a: &mypdf_milestone0::annotations::Annotation,
    page: Rect,
    scale: f32,
) -> bool {
    ui.input(|i| {
        primary_press(i)
            .or(i.pointer.press_origin())
            .or(i.pointer.interact_pos())
    })
    .is_some_and(|p| {
        let q = (p - page.min) / scale;
        a.contains([q.x, q.y])
            && text_width_centers(a, page, scale)
                .into_iter()
                .all(|c| !text_width_target(c).contains(p))
    })
}

/// Include unrounded PDF line advances and trailing blank lines, not only
/// the screen glyph bounds. At reduced zoom those can be shorter than export.
fn text_layout_height(galley: &egui::Galley, scale: f32, size: f32) -> f32 {
    let first_line = galley.job.sections.first().map_or(size * scale * 1.3, |s| {
        s.format.line_height.unwrap_or(s.format.font_id.size * 1.3)
    });
    let logical_height: f32 = galley
        .rows
        .iter()
        .map(|row| {
            row.glyphs
                .iter()
                .map(|glyph| glyph.line_height)
                .fold(first_line, f32::max)
        })
        .sum();
    (galley.size().y.max(logical_height) / scale * 64.).ceil() / 64.
}

fn text_rotation_controls(ui: &mut egui::Ui, rotation: &mut f32) -> bool {
    let before = *rotation;
    ui::caption(ui, "Rotation");
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(rotation)
                .speed(1.)
                .range(-180.0..=180.0)
                .suffix("°"),
        )
        .widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, "Text rotation angle")
        });
        for (label, delta) in [("−15°", -15.), ("+15°", 15.)] {
            if ui.button(label).clicked() {
                *rotation = (*rotation + delta + 180.).rem_euclid(360.) - 180.;
            }
        }
        if ui
            .add_enabled(
                *rotation != 0.,
                ActionButton::new(Icon::RotateLeft, "Reset rotation").compact(),
            )
            .clicked()
        {
            *rotation = 0.;
        }
    });
    *rotation != before
}

/// TextEdit owns keyboard/clipboard/undo; pointer hit-testing and its visible
/// caret use the text's actual rotation/reflection rather than its outer bounds.
#[allow(clippy::too_many_arguments)]
fn transformed_text_input(
    ui: &mut egui::Ui,
    draft: &mut InlineText,
    a: &mypdf_milestone0::annotations::Annotation,
    page: Rect,
    scale: f32,
    id: egui::Id,
    dragging: bool,
) -> egui::text_edit::TextEditOutput {
    let resolution = annotation_render::text_resolution(scale);
    let b = a.bounds();
    let rect = Rect::from_min_max(
        page.min + vec2(b[0], b[1]) * scale,
        page.min + vec2(b[2], b[3]) * scale,
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(page).intersect(ui.clip_rect()));
    child.set_opacity(0.);
    // Suppress only TextEdit's axis-aligned pointer mapping. Restore the exact
    // original pointer before the rest of the page handles input this frame.
    let pointer = ui.input_mut(|i| std::mem::take(&mut i.pointer));
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _width: f32| {
        annotation_render::layer_layout(ui.ctx(), a, text.as_str(), resolution)
    };
    let mut output = egui::TextEdit::multiline(&mut draft.text)
        .id(id)
        .frame(false)
        .margin(0.)
        .desired_width(rect.width())
        .min_size(rect.size())
        .char_limit(32768)
        .layouter(&mut layouter)
        .show(&mut child);
    ui.input_mut(|i| i.pointer = pointer);
    if !dragging && let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
        let p = (pos - page.min) / scale;
        let mut p = mypdf_milestone0::annotations::rotate([p.x, p.y], a.rect, -a.rotation);
        if a.flip_x {
            p[0] = a.rect[0] + a.rect[2] - p[0];
        }
        if a.flip_y {
            p[1] = a.rect[1] + a.rect[3] - p[1];
        }
        let cursor = output.galley.cursor_from_pos(
            vec2(p[0] - a.rect[0], p[1] - a.rect[1]) * resolution
                + vec2(output.galley.rect.min.x, 0.),
        );
        let selecting = ui.input(|i| i.modifiers.shift && i.pointer.primary_down())
            && ui.ctx().is_being_dragged(id);
        if output.state.cursor.pointer_interaction(
            ui,
            &output.response,
            cursor,
            &output.galley,
            selecting,
        ) {
            output.cursor_range = output.state.cursor.char_range();
            output.state.clone().store(ui.ctx(), id);
            output.response.request_focus();
        }
    }
    if draft.focus && !dragging {
        output.response.request_focus();
        draft.focus = false;
    }
    output
}

fn paint_transformed_cursor(
    _ui: &egui::Ui,
    painter: &egui::Painter,
    a: &mypdf_milestone0::annotations::Annotation,
    output: &egui::text_edit::TextEditOutput,
    page: Rect,
    scale: f32,
) {
    if !output.response.has_focus() {
        return;
    }
    let Some(range) = output
        .cursor_range
        .or_else(|| output.state.cursor.char_range())
    else {
        return;
    };
    let resolution = annotation_render::text_resolution(scale);
    let point = |p: egui::Pos2| {
        let p = a.rotated([
            a.rect[0] + (p.x - output.galley.rect.min.x) / resolution,
            a.rect[1] + p.y / resolution,
        ]);
        page.min + vec2(p[0], p[1]) * scale
    };
    let [lo, hi] = range.sorted_cursors();
    if lo.index != hi.index {
        let mut rows: Vec<Rect> = vec![];
        for index in lo.index..hi.index {
            let start = output
                .galley
                .pos_from_cursor(egui::text::CCursor::new(index));
            let end = output
                .galley
                .pos_from_cursor(egui::text::CCursor::new(index + 1));
            let rect = Rect::from_min_max(
                start.min,
                pos2(
                    if (start.top() - end.top()).abs() < 0.1 {
                        end.left().max(start.left() + 1.)
                    } else {
                        start.left() + 3.
                    },
                    start.bottom(),
                ),
            );
            if let Some(last) = rows.last_mut()
                && (last.top() - rect.top()).abs() < 0.1
            {
                *last = last.union(rect);
            } else {
                rows.push(rect);
            }
        }
        for row in rows {
            painter.add(egui::Shape::convex_polygon(
                [
                    row.left_top(),
                    row.right_top(),
                    row.right_bottom(),
                    row.left_bottom(),
                ]
                .map(point)
                .to_vec(),
                theme::accent().gamma_multiply(0.25),
                Stroke::NONE,
            ));
        }
    }
    let caret = output.galley.pos_from_cursor(range.primary);
    painter.line_segment(
        [point(caret.left_top()), point(caret.left_bottom())],
        Stroke::new(1.5, theme::accent()),
    );
}

/// Match the direct manipulation gesture without obscuring resize cursors.
fn text_grab_cursor(ui: &egui::Ui, rect: Rect, dragging: bool) {
    if dragging && ui.input(|i| i.pointer.primary_down()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if !ui.input(|i| i.modifiers.shift)
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.rect_contains_pointer(rect)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
}

/// Move in PDF coordinates from the gesture's start, retaining the block size.
fn moved_text_rect(original: [f32; 4], delta: egui::Vec2, page: PageSize) -> [f32; 4] {
    let width = original[2] - original[0];
    let height = original[3] - original[1];
    let x = (original[0] + delta.x).clamp(0., (page.width - width).max(0.));
    let y = (original[1] + delta.y).clamp(0., (page.height - height).max(0.));
    [x, y, x + width, y + height]
}

/// Resolve text before placement, including a click while page inspection is loading.
fn open_text_at(state: &mut ContentState, tab: &Tab, page: usize, point: [f32; 2], scale: f32) {
    let Some(session) = &tab.session else { return };
    let key = (tab.id, session.revision(), page);
    let hits = context::text_hits(key, state.inspection.as_ref(), &session.annotations);
    if let Some(hit) = hits.rev().find(|hit| {
        let [left, top, right, bottom] = hit.bounds();
        Rect::from_min_max(pos2(left, top), pos2(right, bottom))
            .expand(3. / scale)
            .contains(pos2(point[0], point[1]))
    }) {
        state.existing = Some(hit.line(key, state.inspection.as_ref(), tab.pages[page]));
        state.image_mode = false;
        state.show_text_inspector = true;
        state.pending_text_hit = None;
    } else if let Some(info) = state.inspection.as_ref().filter(|info| info.key == key) {
        if info.text.is_ok() {
            state.place_text(tab.id, page, point, tab.pages[page]);
        } else {
            state.selection_hint = Some("This page's text could not be inspected. Try reopening the document before adding text.".into());
        }
    } else {
        state.pending_text_hit = Some((key, point));
    }
}

fn existing_overlay(
    state: &mut ContentState,
    tab: &Tab,
    ui: &mut egui::Ui,
    page: usize,
    page_rect: Rect,
    scale: f32,
) {
    let Some(session) = tab.session.as_ref().filter(|s| s.editable) else {
        return;
    };
    let key = (tab.id, session.revision(), page);
    let screen = |r: [f32; 4]| {
        Rect::from_min_max(
            page_rect.min + vec2(r[0], r[1]) * scale,
            page_rect.min + vec2(r[2], r[3]) * scale,
        )
    };
    let body_move_id = egui::Id::new((tab.id, page, "existing_text_body_move"));
    let needs_hit_test = !state.text_owns_pointer
        && state.existing.as_ref().is_none_or(|draft| {
            draft.key != key
                || state.area_mode
                || ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
                    && ui.data(|data| data.get_temp::<TextBodyGesture>(body_move_id).is_none())
        });
    if let Some((pending_key, point)) = state.pending_text_hit
        && pending_key == key
        && state
            .inspection
            .as_ref()
            .is_some_and(|info| info.key == key)
    {
        state.pending_text_hit = None;
        if state.add_target.is_some()
            && state.existing.is_none()
            && !state.new_placed
            && !state.busy
        {
            open_text_at(state, tab, page, point, scale);
        }
    }
    // Keystrokes and a captured drag only affect the open draft.
    let candidates = needs_hit_test
        .then(|| context::text_hits(key, state.inspection.as_ref(), &session.annotations))
        .into_iter()
        .flatten();
    // Dragging across the page selects an area directly.
    let background = ui.interact(
        page_rect,
        egui::Id::new((tab.id, page, "text_page_background")),
        egui::Sense::click_and_drag(),
    );
    if !state.busy
        && !state.loading
        && !state.text_owns_pointer
        && state.marquee.is_none()
        && let Some(origin) = text_move_start(ui, &background)
        && (background.drag_started()
            || ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|pos| pos.distance(origin) >= 4.)
            }))
        && (state.area_mode
            || !candidates
                .clone()
                .any(|d| screen(d.bounds()).expand(3.).contains(origin)))
        && (state.area_mode
            || state.existing.as_ref().is_none_or(|draft| {
                draft.key != key || !screen(draft.bounds()).expand(8.).contains(origin)
            }))
    {
        if state
            .existing
            .as_ref()
            .is_some_and(|e| e.key.0 == tab.id && e.changed())
        {
            state.new_commit = true;
        } else {
            state.existing = None;
            state.next_existing = None;
            state.marquee = Some((key, origin));
            state.selection_hint = None;
        }
    }
    let selecting = state.marquee.is_some_and(|(k, _)| k == key)
        || (state.area_mode && state.existing.is_none());
    let painter = ui
        .painter()
        .with_clip_rect(page_rect.intersect(ui.clip_rect()));
    if selecting {
        if background.hovered() && state.area_mode {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            state.marquee = None;
            state.area_mode = false;
            return;
        }
        if let Some((start_key, start)) = state.marquee
            && start_key == key
            && let Some(end) = ui.input(|i| i.pointer.interact_pos())
        {
            let r = Rect::from_two_pos(start, end).intersect(page_rect);
            painter.rect_filled(r, 2., theme::accent().gamma_multiply(0.08));
            painter.rect_stroke(
                r,
                2.,
                Stroke::new(1., theme::accent()),
                egui::StrokeKind::Inside,
            );
            let released = background.drag_stopped() || ui.input(|i| i.pointer.primary_released());
            let mut selected = Vec::new();
            let mut bytes = 0;
            for hit in candidates {
                let bounds = screen(hit.bounds());
                if !r.contains(bounds.center()) {
                    continue;
                }
                painter.rect_filled(bounds.expand(2.), 1., theme::accent().gamma_multiply(0.17));
                if released {
                    bytes += hit.label().len() + 1;
                    selected.push(hit);
                }
            }
            if released {
                let a = (r.min - page_rect.min) / scale;
                let b = (r.max - page_rect.min) / scale;
                state.table_selection = Some((key, [a.x, a.y, b.x, b.y]));
                if selected.len() > 2000 || bytes > 32_768 {
                    state.selection_hint = Some(
                        "Select a smaller block (up to 2,000 objects or 32 KB of text).".into(),
                    );
                } else {
                    let drafts = selected.into_iter().map(|hit| hit.draft(key)).collect();
                    state.existing = selected_block(drafts, [a.x, a.y, b.x, b.y], tab.pages[page]);
                    if state.existing.is_none() {
                        state.selection_hint = Some("No supported text block in that area. Select horizontal text; rotated text can be edited one run at a time. Scanned text needs OCR.".into());
                    }
                }
                state.marquee = None;
                state.area_mode = false;
                ui.ctx().request_repaint();
            }
        }
        // Render the new text area on the next frame, after releasing the drag.
        return;
    }
    if state.existing.is_none()
        && let Some((selected_key, area)) = state.table_selection
        && selected_key == key
    {
        painter.rect_stroke(
            screen(area),
            2.,
            Stroke::new(1., theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    let mut clicked = None;
    let active_block = state
        .existing
        .as_ref()
        .filter(|e| e.key == key && needs_hit_test)
        .and_then(|active| {
            let InlineTarget::Block(block) = &active.target else {
                return None;
            };
            Some((screen(active.bounds()), block))
        });
    let visible = page_rect.intersect(ui.clip_rect());
    let shift = ui.input(|i| i.modifiers.shift);
    for (i, hit) in candidates.enumerate() {
        let bounds = screen(hit.bounds());
        let r = bounds.expand(3.).intersect(page_rect);
        // Enumerate before clipping to keep IDs stable while scrolling.
        if !r.is_positive() || !visible.intersects(r) {
            continue;
        }
        if let Some((active_bounds, block)) = active_block
            && (active_bounds.intersects(bounds)
                || match hit {
                    context::TextHit::Run(i, ..) => block
                        .selection
                        .runs
                        .iter()
                        .any(|(ordinal, _)| *ordinal == i),
                    context::TextHit::Layer(_) => true,
                })
        {
            continue;
        }
        if let context::TextHit::Run(ordinal, ..) = hit
            && state.existing.as_ref().is_some_and(|e| {
                e.key.0 == tab.id && e.key.2 == page && e.target == InlineTarget::Run(ordinal)
            })
        {
            continue;
        }
        let response = ui
            .interact(
                r,
                egui::Id::new((tab.id, page, "existing_text", i)),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(if shift {
                egui::CursorIcon::Text
            } else {
                egui::CursorIcon::Grab
            });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                !state.busy,
                format!(
                    "Edit text: {}",
                    hit.label().chars().take(64).collect::<String>()
                ),
            )
        });
        if response.hovered() && !state.hide_guides {
            painter.rect_stroke(
                r,
                2.,
                Stroke::new(1., theme::accent()),
                egui::StrokeKind::Outside,
            );
        }
        let body_drag = text_move_start(ui, &response).is_some_and(|origin| {
            ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|p| p.distance(origin) >= 4.)
            })
        });
        if (response.clicked() || body_drag) && !state.busy {
            clicked = Some(hit);
        }
    }
    if let Some(hit) = clicked {
        if state.existing.is_some() {
            state.new_commit = true;
            // The first outside click only finishes the current editor.
            state.next_existing = None;
        } else {
            state.existing = Some(hit.line(key, state.inspection.as_ref(), tab.pages[page]));
            state.image_mode = false;
            state.show_text_inspector = true;
        }
    } else if background.clicked() {
        if state.existing.is_some() {
            state.click_outside(tab.id);
        } else if state.add_target.is_some()
            && !state.busy
            && let Some(pos) = background.interact_pointer_pos()
        {
            let p = (pos - page_rect.min) / scale;
            open_text_at(state, tab, page, [p.x, p.y], scale);
        } else if background.interact_pointer_pos().is_some_and(|pos| {
            let p = (pos - page_rect.min) / scale;
            editing::hit_annotation(tab, page, [p.x, p.y], scale, editing::Mode::Edit).is_none()
        }) {
            state.click_outside(tab.id);
        }
    }
    let Some(draft) = state
        .existing
        .as_mut()
        .filter(|e| e.key.0 == tab.id && e.key.2 == page)
    else {
        return;
    };
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) && !state.busy {
        state.existing = None;
        state.next_existing = None;
        state.after_text = None;
        state.table_selection = None;
        state.selection_hint = None;
        return;
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) && !state.busy {
        state.new_commit = true;
    }
    draft.fit_transformed_text(ui.ctx());
    let mut resizing = false;
    let mut width_hover = false;
    let placement = (!state.busy).then(|| draft.layer_preview()).flatten();
    if let Some(a) = &placement {
        let (rect, owns) = text_width_interaction(
            ui,
            a,
            page_rect,
            scale,
            egui::Id::new((tab.id, page, "resize_existing_block")),
        );
        resizing = rect.is_some();
        width_hover = owns;
        if let Some(rect) = rect {
            draft.rect = rect;
            draft.fit_transformed_text(ui.ctx());
        }
    }
    // Process placement before painting the text, selection outline and handle.
    // A single-run editor retains its existing-font replacement until it is
    // actually moved; moving requires the same safe block rewrite as area edits.
    let movable = !matches!(draft.target, InlineTarget::Annotation(_))
        && !draft
            .geometry
            .as_ref()
            .is_some_and(|g| g.vertical || g.direction[0] < 0.999 || g.direction[1].abs() > 0.01);
    let body_move = (movable && !state.busy)
        .then(|| {
            text_body_move(
                ui,
                body_move_id,
                screen(draft.bounds()),
                !resizing
                    && placement
                        .as_ref()
                        .is_none_or(|a| text_body_hit(ui, a, page_rect, scale)),
            )
        })
        .flatten();
    if movable && !state.busy {
        let move_id = egui::Id::new((tab.id, page, "move_existing_block"));
        let started = body_move
            .filter(|(_, started)| *started)
            .map(|(origin, _)| origin);
        if let Some(pointer) = started {
            if matches!(draft.target, InlineTarget::Run(_)) {
                let original = draft.original.clone();
                // A run editor can grow beyond its original glyph bounds while
                // typing. Retain that visible width when it becomes movable.
                let font = FontId::new(
                    (draft.size * scale).clamp(4., 800.),
                    pdf_preview_font(&draft.font),
                );
                let width = ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(draft.text.clone(), font, theme::ink())
                        .size()
                        .x
                }) / scale;
                let mut area = draft.rect;
                area[2] = area[2].max(area[0] + width).min(tab.pages[page].width);
                if let Some(mut block) = selected_block(vec![draft.clone()], area, tab.pages[page])
                {
                    block.original = original;
                    block.focus = false;
                    *draft = block;
                }
            }
            ui.data_mut(|data| {
                data.insert_temp(
                    move_id,
                    TextMoveGesture {
                        rect: draft.rect,
                        pointer,
                    },
                )
            });
        }
        if body_move.is_some()
            && let Some(gesture) = ui.data(|data| data.get_temp::<TextMoveGesture>(move_id))
            && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
        {
            let delta = (pointer - gesture.pointer) / scale;
            draft.rect = if let Some(mut a) = draft.transformed_preview() {
                a.rect = gesture.rect;
                let bounds = a.bounds();
                let moved = moved_text_rect(bounds, delta, tab.pages[page]);
                let dx = moved[0] - bounds[0];
                let dy = moved[1] - bounds[1];
                [
                    a.rect[0] + dx,
                    a.rect[1] + dy,
                    a.rect[2] + dx,
                    a.rect[3] + dy,
                ]
            } else {
                moved_text_rect(gesture.rect, delta, tab.pages[page])
            };
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            ui.data_mut(|data| data.remove::<TextMoveGesture>(move_id));
        }
    }
    let original = screen(draft.bounds());
    let annotation = matches!(draft.target, InlineTarget::Annotation(_));
    let block = matches!(draft.target, InlineTarget::Block(_));
    let family = if let InlineTarget::Block(block) = &draft.target {
        text_style::fonts()
            .get(block.font)
            .map(|f| egui::FontFamily::Name(f.ui_name().into()))
            .unwrap_or(egui::FontFamily::Proportional)
    } else if annotation {
        egui::FontFamily::Name("annotation".into())
    } else {
        pdf_preview_font(&draft.font)
    };
    let color = Color32::from_rgb(
        (draft.color[0] * 255.) as u8,
        (draft.color[1] * 255.) as u8,
        (draft.color[2] * 255.) as u8,
    );
    let origin = original.min
        + if annotation {
            vec2(4., 4.) * scale
        } else if block {
            vec2(0., 0.)
        } else {
            vec2(0., -draft.size * 0.2) * scale
        };
    // A single run grows with its text, like the PDF it will become.
    let vertical = draft.geometry.as_ref().is_some_and(|g| g.vertical);
    let text_width = if annotation || block || vertical {
        original.width()
    } else {
        let font = FontId::new((draft.size * scale).clamp(4., 800.), family.clone());
        ui.fonts_mut(|f| f.layout_no_wrap(draft.text.clone(), font, color).size().x) + 2.
    };
    let width = original
        .width()
        .max(text_width)
        .max(10.)
        .min((page_rect.right() - origin.x).max(10.));
    let rect = if vertical {
        Rect::from_center_size(
            original.center(),
            vec2(
                width.max(draft.size * scale),
                original.height().max(draft.size * scale),
            ),
        )
    } else {
        Rect::from_min_size(
            origin,
            vec2(width, original.height().max(draft.size * 1.25 * scale)),
        )
    };
    // Switch the background and foreground in the same frame.
    let mut pending = None;
    if let InlineTarget::Block(block) = &draft.target
        && block.transformed.is_none()
    {
        if let Some(texture) = erased_page(
            &mut state.erased,
            draft.key,
            block,
            session,
            ui,
            page_rect.width() / tab.pages[page].width,
        ) {
            text_commit::paint_masks(&painter, texture, &block.masks, screen);
        } else if let Some(texture) =
            displayed_texture(tab, page, scale * ui.ctx().pixels_per_point())
        {
            pending = Some((painter.add(egui::Shape::Noop), texture));
        }
    }
    if let InlineTarget::Block(block) = &draft.target
        && let Some(original) = &block.transformed
        && let Some(fill) = original.style.fill
        && let Some(a) = draft.layer_preview()
    {
        let [left, top, right, bottom] = a.rect;
        let points = [[left, top], [right, top], [right, bottom], [left, bottom]].map(|point| {
            let p = a.rotated(point);
            page_rect.min + vec2(p[0], p[1]) * scale
        });
        annotation_geometry::paint_fill(&painter, &points, editing::color(fill, a.style.opacity));
    }
    if let Some(a) = draft.transformed_preview() {
        let text_id = egui::Id::new((tab.id, page, "inline_existing_text"));
        let mut output = transformed_text_input(
            ui,
            draft,
            &a,
            page_rect,
            scale,
            text_id,
            body_move.is_some() || resizing || state.busy,
        );
        if let Some(background) = pending {
            pending_text_ink(&painter, background, draft, page_rect, screen);
        }
        context::text_menu(
            &mut output,
            &mut draft.text,
            &mut state.new_commit,
            &mut state.show_text_inspector,
            &mut state.context,
        );
        if let InlineTarget::Block(block) = &mut draft.target {
            formatting::capture(&draft.text, &mut block.selected_chars, output.cursor_range);
            block.spans =
                mypdf_milestone0::rich_text::edited(&block.styled_text, &draft.text, &block.spans);
            block.styled_text = draft.text.clone();
        }
        draft.fit_transformed_text(ui.ctx());
        let a = draft.transformed_preview().unwrap();
        paint_transformed_cursor(ui, &painter, &a, &output, page_rect, scale);
        for primitive in mypdf_milestone0::annotations::primitives(&a) {
            if matches!(
                primitive,
                mypdf_milestone0::annotations::Primitive::Text { .. }
            ) {
                annotation_render::paint_text(ui.ctx(), &painter, &a, page_rect, scale, primitive);
            }
        }
        if !state.hide_guides {
            paint_text_bounds(&painter, &a, page_rect, scale, state.text_outline(tab));
        }
        if width_hover {
            ui.ctx().set_cursor_icon(text_width_cursor(a.rotation));
        } else {
            text_grab_cursor(ui, screen(a.bounds()).shrink(8.), body_move.is_some());
        }
        return;
    }
    if !block {
        painter.rect_filled(original.expand(1.5), 0., Color32::WHITE);
    }
    let outline = rect.expand2(vec2(5., 3.));
    if !block && !state.hide_guides {
        ui::dashed_rect(&painter, outline, theme::accent());
    }
    if !block && !vertical && !state.hide_guides {
        for center in [outline.left_center(), outline.right_center()] {
            painter.circle_filled(center, theme::handle_radius(4.5), Color32::WHITE);
            painter.circle_stroke(
                center,
                theme::handle_radius(4.5),
                Stroke::new(1.5, theme::accent()),
            );
        }
    }
    let rich = if let InlineTarget::Block(b) = &draft.target {
        Some(b.spans.clone())
    } else {
        None
    };
    let source_text = if let InlineTarget::Block(b) = &draft.target {
        b.styled_text.clone()
    } else {
        draft.original.clone()
    };
    let alignment = if let InlineTarget::Block(b) = &draft.target {
        b.alignment
    } else {
        Alignment::Left
    };
    let line_layout = if let InlineTarget::Block(b) = &draft.target {
        if b.preserve_layout && b.alignment == Alignment::Left {
            b.layout.clone()
        } else {
            vec![]
        }
    } else {
        vec![]
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(page_rect.intersect(ui.clip_rect()));
        ui.add_enabled_ui(!state.busy, |ui| {
            let font = FontId::new(draft.size * scale, family);
            let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                formatting::layout_positioned(
                    ui,
                    text.as_str(),
                    &source_text,
                    rich.as_deref().unwrap_or(&[]),
                    font.clone(),
                    color,
                    width,
                    scale,
                    alignment,
                    &line_layout,
                )
            };
            let preview = script_preview::build(ui.ctx(), draft, rect, scale);
            let edit = if annotation || block {
                egui::TextEdit::multiline(&mut draft.text).margin(ui::FIELD_MARGIN)
            } else {
                egui::TextEdit::singleline(&mut draft.text).margin(ui::FIELD_MARGIN)
            };
            let text_id = egui::Id::new((tab.id, page, "inline_existing_text"));
            let retained_selection = context::secondary_selection(ui.ctx(), text_id);
            let mut child = preview.as_ref().map(|_| {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                child.set_opacity(0.);
                child
            });
            let mut output = edit
                .interactive(
                    !resizing && (body_move.is_none() || ui.input(|i| !i.pointer.primary_down())),
                )
                .id(text_id)
                .font(font.clone())
                .text_color(color)
                .frame(false)
                .margin(0.)
                .desired_width(rect.width())
                .min_size(rect.size())
                .char_limit(32768)
                .layouter(&mut layouter)
                .show(child.as_mut().unwrap_or(ui));
            let paint_ink = pending.is_none_or(|background| {
                pending_text_ink(&painter, background, draft, page_rect, screen)
            });
            if let Some(preview) = &preview
                && !state.busy
                && !resizing
                && body_move.is_none()
            {
                preview.interact(ui, &mut output);
            }
            context::restore_secondary_selection(&mut output, retained_selection);
            context::text_menu(
                &mut output,
                &mut draft.text,
                &mut state.new_commit,
                &mut state.show_text_inspector,
                &mut state.context,
            );
            let mut shaped_height = 0.;
            if preview.is_some() {
                let current = if output.response.changed() {
                    script_preview::build(ui.ctx(), draft, rect, scale)
                } else {
                    preview
                };
                if let Some(current) = current {
                    shaped_height = current.height();
                    current.paint(&painter, &output, paint_ink);
                } else {
                    ui.ctx().request_repaint();
                }
            }
            if let InlineTarget::Block(b) = &mut draft.target {
                formatting::capture(&draft.text, &mut b.selected_chars, output.cursor_range);
            }
            let response = output.response;
            if response.changed()
                && let InlineTarget::Block(b) = &mut draft.target
            {
                b.layout = mypdf_milestone0::rich_text::edited_layout(
                    &b.styled_text,
                    &draft.text,
                    &b.layout,
                    draft.size * 1.3,
                );
                b.spans =
                    mypdf_milestone0::rich_text::edited(&b.styled_text, &draft.text, &b.spans);
                b.styled_text = draft.text.clone();
            }
            if let InlineTarget::Block(b) = &mut draft.target
                && b.preserve_layout
                && (response.changed()
                    || resizing
                    || b.needs_layout(draft.text != draft.original, draft.rect))
            {
                // Retained paragraph gaps and indentation also contribute to height.
                let pdf_height = shaped_height.max(cached_text_height(
                    &mut b.fit,
                    &draft.text,
                    &b.spans,
                    draft.rect[2] - draft.rect[0],
                    &b.layout,
                ));
                let height = text_layout_height(&output.galley, scale, draft.size)
                    .max(output.galley.size().y / scale + draft.size * 0.3)
                    .max(pdf_height);
                draft.rect[3] = draft.rect[1] + height;
            } else {
                draft.fit_transformed_text(ui.ctx());
            }
            if body_move.is_some() {
                draft.focus = true;
            }
            if draft.focus && (body_move.is_none() || ui.input(|i| !i.pointer.primary_down())) {
                response.request_focus();
                draft.focus = false;
            }
            if !annotation
                && !block
                && response.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                state.new_commit = true;
            }
        });
    });
    if movable && !state.busy && !width_hover {
        text_grab_cursor(ui, screen(draft.bounds()).shrink(8.), body_move.is_some());
    }
    if block
        && !state.hide_guides
        && let Some(a) = draft.layer_preview()
    {
        paint_text_bounds(&painter, &a, page_rect, scale, state.text_outline(tab));
    }
}

/// Artwork uses the same manipulation controls in Edit as in Draw. Text and
/// region tools retain priority, even when an image covers the entire page.
#[allow(clippy::too_many_arguments)]
pub(super) fn artwork_overlay(
    state: &ContentState,
    editor: &mut editing::EditorState,
    tab: &mut Tab,
    ui: &mut egui::Ui,
    page: usize,
    page_rect: Rect,
    scale: f32,
    status: &mut Option<(String, bool)>,
) -> bool {
    if editor.mode != editing::Mode::Edit
        || state.busy
        || state.add_target.is_some()
        || state.existing.is_some()
        || state.area_mode
        || state.region.active
        || state.image_mode
    {
        return false;
    }
    let selected = tab.selected_annotation.as_ref().is_some_and(|id| {
        tab.session.as_ref().is_some_and(|s| {
            s.annotations.iter().any(|a| {
                &a.id == id
                    && a.page == page
                    && !a.object.hidden
                    && !matches!(a.kind, mypdf_milestone0::annotations::Kind::Text { .. })
            })
        })
    });
    let hit = ui.ctx().pointer_interact_pos().and_then(|pos| {
        let p = (pos - page_rect.min) / scale;
        editing::hit_annotation(tab, page, [p.x, p.y], scale, editing::Mode::Edit)
    });
    if hit
        .as_ref()
        .is_some_and(|a| matches!(a.kind, mypdf_milestone0::annotations::Kind::Text { .. }))
    {
        return false;
    }
    if !selected && hit.is_none() {
        return false;
    }
    // Reuse the established move/resize/rotate gestures without changing the
    // user's workspace or drawing tool. Selection handles are essential here,
    // even when passive PDF editing guides have been hidden.
    let previous = (editor.mode, editor.tool, editor.hide_guides);
    editor.tool = editing::Tool::Select;
    editor.hide_guides = false;
    editing::page_object_interaction(editor, tab, ui, page, page_rect, scale, status, None);
    (editor.mode, editor.tool, editor.hide_guides) = previous;
    true
}

pub(super) fn overlay(
    state: &mut ContentState,
    mode: editing::Mode,
    tab: &Tab,
    ui: &mut egui::Ui,
    page: usize,
    page_rect: Rect,
    scale: f32,
) {
    if mode != editing::Mode::Edit || state.paused {
        return;
    }
    // A finished edit can still be showing its temporary preview. Keep the
    // Text tool's next click, but resolve it only against the new revision.
    if state.paint_text_commit(tab, ui, page, page_rect, scale) {
        if !state.busy
            && !state.new_placed
            && state.add_target.is_some_and(|(id, _)| id == tab.id)
            && let Some((revision, _)) = &state.text_drop
        {
            let response = ui.interact(
                page_rect,
                egui::Id::new((tab.id, page, "text_page_background")),
                egui::Sense::click_and_drag(),
            );
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                state.pending_text_hit = None;
            } else if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                let point = (pos - page_rect.min) / scale;
                state.pending_text_hit = Some(((tab.id, *revision, page), [point.x, point.y]));
            }
        }
        return;
    }
    if let Some(g) = &state.image_drop
        && g.key.0 == tab.id
        && g.key.2 == page
    {
        let painter = ui
            .painter()
            .with_clip_rect(page_rect.intersect(ui.clip_rect()));
        let [x, y, x1, y1] = g.rect;
        let rect = Rect::from_min_max(
            page_rect.min + vec2(x, y) * scale,
            page_rect.min + vec2(x1, y1) * scale,
        );
        image_outline(&painter, rect, g.rotation, false, page_rect);
        return;
    }
    if state.image_mode && state.region.active {
        region::overlay(&mut state.region, tab, ui, page, page_rect, scale);
        return;
    }
    if state.pending_text_hit.is_some_and(|(key, _)| {
        state.add_target.is_none()
            || key.0 != tab.id
            || tab.session.as_ref().is_none_or(|s| s.revision() != key.1)
    }) {
        state.pending_text_hit = None;
    }
    if state.add_target.is_some()
        && state.existing.is_none()
        && !state.busy
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.clear_new_text();
        state.new_placed = false;
        state.next_text = None;
        state.pending_text_hit = None;
        state.add_target = None;
        state.image_mode = false;
        return;
    }
    let mut placed_now = false;
    if state.add_target.is_some() && !state.new_placed && !state.busy {
        existing_overlay(state, tab, ui, page, page_rect, scale);
        if !state.new_placed {
            return;
        }
        placed_now = true;
    }
    if state.add_target.is_some()
        && state.new_placed
        && !state.busy
        && tab.session.as_ref().is_some_and(|s| s.editable)
    {
        let response = ui
            .interact(
                page_rect,
                egui::Id::new((tab.id, page, "text_page_background")),
                egui::Sense::click(),
            )
            .on_hover_cursor(if ui.input(|i| i.modifiers.shift) {
                egui::CursorIcon::Text
            } else {
                egui::CursorIcon::Grab
            });
        if response.clicked() && !placed_now {
            state.click_outside(tab.id);
        }
        if state.new_placed && state.add_target == Some((tab.id, page)) {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
                state.new_commit = true;
            }
            state.sync_new_styles();
            let font = state.text_font(state.new_size * scale);
            let rgb = state.new_color;
            let color = Color32::from_rgb(
                (rgb[0] * 255.) as u8,
                (rgb[1] * 255.) as u8,
                (rgb[2] * 255.) as u8,
            );
            let [x, y, w, h] = state.new_rect;
            let mut a = mypdf_milestone0::annotations::Annotation::new(
                page,
                [x, y, x + w, y + h],
                mypdf_milestone0::annotations::Kind::Text {
                    text: String::new(),
                },
                Default::default(),
            );
            let (resized, width_hover) = if placed_now {
                (None, false)
            } else {
                text_width_interaction(
                    ui,
                    &a,
                    page_rect,
                    scale,
                    egui::Id::new((tab.id, page, "resize_text_block")),
                )
            };
            let resizing = resized.is_some();
            if let Some([left, top, right, bottom]) = resized {
                state.new_initial_rect.get_or_insert(state.new_rect);
                state.new_rect = [left, top, right - left, bottom - top];
            }
            // Measure before positioning the editor, including pasted text,
            // wrapping and changes made in the font/size inspector.
            let measured = formatting::layout(
                ui,
                &state.new_text,
                &state.new_styled_text,
                &state.new_spans,
                font.clone(),
                color,
                state.new_rect[2] * scale,
                scale,
                state.new_alignment,
            );
            state.fit_new_text_height(&measured, scale, tab.pages[page].height);
            let [x, y, w, h] = state.new_rect;
            let r = Rect::from_min_size(page_rect.min + vec2(x, y) * scale, vec2(w, h) * scale);
            let painter = ui
                .painter()
                .with_clip_rect(page_rect.intersect(ui.clip_rect()));
            let body_move = text_body_move(
                ui,
                egui::Id::new((tab.id, page, "new_text_body_move")),
                r,
                !placed_now && !resizing && {
                    a.rect = [x, y, x + w, y + h];
                    text_body_hit(ui, &a, page_rect, scale)
                },
            );
            let move_id = egui::Id::new((tab.id, page, "move_text_block"));
            let p = &tab.pages[page];
            let started = body_move
                .filter(|(_, started)| *started)
                .map(|(origin, _)| origin);
            if let Some(pointer) = started {
                state.new_initial_rect.get_or_insert(state.new_rect);
                ui.data_mut(|data| {
                    data.insert_temp(
                        move_id,
                        TextMoveGesture {
                            rect: state.new_rect,
                            pointer,
                        },
                    )
                });
            }
            if body_move.is_some()
                && let Some(gesture) = ui.data(|data| data.get_temp::<TextMoveGesture>(move_id))
                && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
            {
                let d = (pointer - gesture.pointer) / scale;
                state.new_rect[0] = (gesture.rect[0] + d.x).clamp(0., (p.width - w).max(0.));
                state.new_rect[1] = (gesture.rect[1] + d.y).clamp(0., (p.height - h).max(0.));
            }
            if state.layout_guides
                && !ui.input(|i| i.modifiers.alt)
                && body_move.is_some()
                && let Some(info) = &state.inspection
                && info.key
                    == (
                        tab.id,
                        tab.session.as_ref().map_or(0, |s| s.revision()),
                        page,
                    )
            {
                let nearest = |values: &[f32], anchors: &[f32]| {
                    values
                        .iter()
                        .flat_map(|v| anchors.iter().map(move |a| (*v - *a, *v)))
                        .filter(|(d, _)| d.abs() <= 6. / scale)
                        .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
                };
                let [x, y, w, h] = state.new_rect;
                let sx = nearest(&info.guides.xs, &[x, x + w]);
                let sy = nearest(&info.guides.ys, &[y, y + h]);
                let baseline = nearest(&info.guides.baselines, &[y + state.new_size]);
                let sy = baseline
                    .into_iter()
                    .chain(sy)
                    .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
                if !ui.input(|i| i.pointer.primary_down())
                    && let Some((dx, _)) = sx
                {
                    state.new_rect[0] = (x + dx).clamp(0., (p.width - w).max(0.));
                }
                if !ui.input(|i| i.pointer.primary_down())
                    && let Some((dy, _)) = sy
                {
                    state.new_rect[1] = (y + dy).clamp(0., (p.height - h).max(0.));
                }
                manipulation::Guides {
                    x: sx.map(|v| v.1),
                    y: sy.map(|v| v.1),
                }
                .paint(&painter, page_rect, scale);
            }
            if !ui.input(|input| input.pointer.primary_down()) {
                ui.data_mut(|data| data.remove::<TextMoveGesture>(move_id));
            }
            let [x, y, w, h] = state.new_rect;
            let r = Rect::from_min_size(page_rect.min + vec2(x, y) * scale, vec2(w, h) * scale);
            let spans = state.new_spans.clone();
            let source_text = state.new_styled_text.clone();
            let alignment = state.new_alignment;
            let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                formatting::layout(
                    ui,
                    text.as_str(),
                    &source_text,
                    &spans,
                    font.clone(),
                    color,
                    width,
                    scale,
                    alignment,
                )
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                ui.set_clip_rect(
                    Rect::from_min_max(r.min, pos2(r.right(), page_rect.bottom()))
                        .intersect(page_rect)
                        .intersect(ui.clip_rect()),
                );
                let text_id = egui::Id::new((tab.id, page, "inline_new_text"));
                let retained_selection = context::secondary_selection(ui.ctx(), text_id);
                let preview = script_preview::new_text(ui.ctx(), state, r, scale);
                let mut child = preview.as_ref().map(|_| {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    child.set_opacity(0.);
                    child
                });
                let mut edit = egui::TextEdit::multiline(&mut state.new_text)
                    .interactive(
                        !resizing
                            && (body_move.is_none() || ui.input(|i| !i.pointer.primary_down())),
                    )
                    .font(font.clone())
                    .id(text_id)
                    .text_color(color)
                    .frame(false)
                    .margin(0.)
                    .desired_rows(1)
                    .desired_width(r.width())
                    .min_size(r.size())
                    .char_limit(32768)
                    .hint_text("Type here")
                    .layouter(&mut layouter)
                    .show(child.as_mut().unwrap_or(ui));
                if let Some(preview) = &preview
                    && !resizing
                    && body_move.is_none()
                {
                    preview.interact(ui, &mut edit);
                }
                #[cfg(test)]
                if let Some(row) = edit.galley.rows.first() {
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            egui::Id::new("new_text_first_line_center"),
                            edit.galley_pos.y + row.rect().center().y,
                        )
                    });
                }
                context::restore_secondary_selection(&mut edit, retained_selection);
                context::text_menu(
                    &mut edit,
                    &mut state.new_text,
                    &mut state.new_commit,
                    &mut state.show_text_inspector,
                    &mut state.context,
                );
                formatting::capture(&state.new_text, &mut state.new_selection, edit.cursor_range);
                if edit.response.changed() {
                    let fallback = formatting::span(
                        state.new_font,
                        state.new_size,
                        state.new_color,
                        state.new_text.len(),
                    );
                    formatting::sync(
                        &state.new_text,
                        &mut state.new_styled_text,
                        &mut state.new_spans,
                        fallback,
                    );
                }
                if body_move.is_some() {
                    state.focus_new_text = true;
                }
                if state.focus_new_text
                    && (body_move.is_none() || ui.input(|i| !i.pointer.primary_down()))
                {
                    edit.response.request_focus();
                    state.focus_new_text = false;
                }
                if preview.is_some() {
                    let current = if edit.response.changed() {
                        script_preview::new_text(ui.ctx(), state, r, scale)
                    } else {
                        preview
                    };
                    if let Some(current) = current {
                        current.paint(&painter, &edit, true);
                    } else {
                        ui.ctx().request_repaint();
                    }
                }
                state.fit_new_text_height(&edit.galley, scale, p.height);
            });
            // Paint the bounds after TextEdit processes this frame's keystrokes,
            // so the border follows new/deleted lines immediately.
            let r = Rect::from_min_size(r.min, vec2(w, state.new_rect[3]) * scale);
            if !state.hide_guides {
                ui::dashed_rect(&painter, r.expand(2.), state.text_outline(tab));
            }
            if width_hover {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            } else {
                text_grab_cursor(ui, r.shrink(8.), body_move.is_some());
            }
            if !state.hide_guides {
                a.rect = [x, y, x + w, y + state.new_rect[3]];
                paint_text_width_handles(&painter, &a, page_rect, scale);
            }
        }
        return;
    }
    if !state.image_mode {
        existing_overlay(state, tab, ui, page, page_rect, scale);
        return;
    }
    embedded_image_overlay(state, tab, ui, page, page_rect, scale);
}

fn embedded_image_overlay(
    state: &mut ContentState,
    tab: &Tab,
    ui: &mut egui::Ui,
    page: usize,
    page_rect: Rect,
    scale: f32,
) {
    let Some(session) = &tab.session else { return };
    let key = (tab.id, session.revision(), page);
    let Some(images) = state
        .inspection
        .as_ref()
        .filter(|i| i.key == key)
        .and_then(|i| i.images.as_ref().ok())
    else {
        return;
    };
    let screen = |r: [f32; 4]| {
        Rect::from_min_max(
            page_rect.min + vec2(r[0], r[1]) * scale,
            page_rect.min + vec2(r[2], r[3]) * scale,
        )
    };
    let painter = ui
        .painter()
        .with_clip_rect(page_rect.intersect(ui.clip_rect()));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.image_gesture = None;
        state.image_layers = None;
        state.selected = None;
        state.image_mode = false;
        return;
    }
    let press = ui.input(|i| {
        i.events.iter().find_map(|event| {
            if let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } = event
            {
                Some(*pos)
            } else {
                None
            }
        })
    });
    for (ordinal, image) in images.iter().enumerate() {
        let selected = state.selected == Some(ordinal);
        let r = screen(image.rect);
        let rotation = pos2(r.center().x, (r.top() - 25.).max(page_rect.top() + 12.));
        let area = if selected {
            r.expand(theme::handle_hit_radius(10.))
                .union(Rect::from_center_size(rotation, vec2(22., 22.)))
        } else {
            r
        };
        let response = ui.interact(
            area.intersect(page_rect),
            egui::Id::new((tab.id, page, "content", ordinal)),
            egui::Sense::click_and_drag(),
        );
        if response.clicked() && !state.busy && state.image_gesture.is_none() {
            state.selected = Some(ordinal);
            state.rect = [
                image.rect[0],
                image.rect[1],
                image.rect[2] - image.rect[0],
                image.rect[3] - image.rect[1],
            ];
        }
        let corners = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ];
        let handle_at = |p: egui::Pos2| {
            if selected && p.distance(rotation) < theme::handle_hit_radius(11.) {
                4
            } else {
                corners
                    .iter()
                    .position(|c| selected && p.distance(*c) < theme::handle_hit_radius(11.))
                    .map_or(-1, |i| i as i8)
            }
        };
        if response.hovered() && !state.busy {
            let handle = response.hover_pos().map_or(-1, handle_at);
            ui.ctx().set_cursor_icon(match handle {
                0 | 2 => egui::CursorIcon::ResizeNwSe,
                1 | 3 => egui::CursorIcon::ResizeNeSw,
                _ => egui::CursorIcon::Grab,
            });
        }
        let press = press.filter(|p| {
            area.intersect(page_rect)
                .intersect(ui.clip_rect())
                .contains(*p)
                && ui.ctx().layer_id_at(*p) == Some(ui.layer_id())
        });
        if !state.busy
            && session.editable
            && state.image_gesture.is_none()
            // Smart selection resolves overlapping images in paint order.
            && (selected || state.selected.is_none())
            && let Some(start) = press.or_else(|| {
                response
                    .drag_started()
                    .then(|| ui.input(|i| i.pointer.press_origin()))
                    .flatten()
            })
        {
            state.selected = Some(ordinal);
            // A click followed by a drag can reuse the already separated layers.
            if state
                .image_layers
                .as_ref()
                .is_none_or(|l| l.key != (key, ordinal))
            {
                state.image_layers = Some(image_drag::Layers::start(
                    ui.ctx(),
                    session.source.clone(),
                    (key, ordinal),
                    image,
                    scale,
                ));
            }
            state.image_gesture = Some(ImageGesture {
                key,
                ordinal,
                start,
                original: image.rect,
                rect: image.rect,
                rotation: 0.,
                handle: handle_at(start),
                committed: None,
            });
        }
        let mut visible = image.rect;
        let mut angle = 0.;
        if let Some(g) = state
            .image_gesture
            .as_mut()
            .filter(|g| g.key == key && g.ordinal == ordinal)
        {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if g.handle == 4 {
                    let center = screen(g.original).center();
                    let from = g.start - center;
                    let to = pos - center;
                    g.rotation = (to.y.atan2(to.x) - from.y.atan2(from.x)).to_degrees();
                    if ui.input(|i| i.modifiers.shift) {
                        g.rotation = (g.rotation / 15.).round() * 15.;
                    }
                } else if g.handle >= 0 {
                    let p = (pos - page_rect.min) / scale;
                    g.rect = editing::resized(
                        g.original,
                        g.handle as usize,
                        [p.x, p.y],
                        !ui.input(|i| i.modifiers.shift),
                    );
                } else {
                    let delta = (pos - g.start) / scale;
                    g.rect =
                        editing::moved_image_rect(g.original, [delta.x, delta.y], tab.pages[page]);
                }
                visible = g.rect;
                angle = g.rotation;
                state.rect = [
                    visible[0],
                    visible[1],
                    visible[2] - visible[0],
                    visible[3] - visible[1],
                ];
            }
            if ui.input(|i| i.pointer.primary_released()) {
                let g = state.image_gesture.take().unwrap();
                if g.changed() {
                    state.image_transform = Some((
                        key,
                        ordinal,
                        if g.handle == 4 {
                            content::ImageEdit::Rotate(g.rotation)
                        } else {
                            content::ImageEdit::Place(g.rect)
                        },
                    ));
                    state.image_drop = Some(g);
                    ui.ctx().request_repaint();
                }
            } else if g.handle < 0 {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        let selected = state.selected == Some(ordinal);
        if selected
            || response.hovered() && state.image_gesture.is_none() && state.image_drop.is_none()
        {
            let handles = selected && session.editable && state.image_drop.is_none();
            image_outline(&painter, screen(visible), angle, handles, page_rect);
        }
    }
}

fn image_outline(painter: &egui::Painter, frame: Rect, angle: f32, handles: bool, page_rect: Rect) {
    let mut points = vec![
        frame.left_top(),
        frame.right_top(),
        frame.right_bottom(),
        frame.left_bottom(),
    ];
    if angle != 0. {
        let center = frame.center();
        let rot = egui::emath::Rot2::from_angle(angle.to_radians());
        for p in &mut points {
            *p = center + rot * (*p - center);
        }
    }
    painter.add(egui::Shape::closed_line(
        points.clone(),
        Stroke::new(1.5, theme::accent()),
    ));
    if handles {
        for p in points {
            painter.circle_filled(p, theme::handle_radius(4.5), Color32::WHITE);
            painter.circle_stroke(
                p,
                theme::handle_radius(4.5),
                Stroke::new(1.5, theme::accent()),
            );
        }
        let mut rotation = pos2(
            frame.center().x,
            (frame.top() - 25.).max(page_rect.top() + 12.),
        );
        let mut anchor = frame.center_top();
        if angle != 0. {
            let rot = egui::emath::Rot2::from_angle(angle.to_radians());
            rotation = frame.center() + rot * (rotation - frame.center());
            anchor = frame.center() + rot * (anchor - frame.center());
        }
        painter.line_segment([anchor, rotation], Stroke::new(1., theme::accent()));
        painter.circle_filled(rotation, theme::handle_radius(7.), theme::paper());
        ui::draw_icon(
            painter,
            Rect::from_center_size(rotation, vec2(13., 13.)),
            Icon::RotateRight,
            theme::accent(),
        );
    }
}

#[cfg(test)]
#[path = "edit_benchmark.rs"]
pub(super) mod edit_benchmark;

#[cfg(test)]
mod tests {
    #[test]
    fn inserted_image_handles_outside_the_page_resize_and_rotate() {
        use mypdf_milestone0::{annotations, import_files, pages};
        let (mut app, ctx, _) = keyboard_fixture();
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("portrait.png");
        std::fs::write(
            &image,
            clipboard::png(2, 4, &[40, 120, 200, 255].repeat(8)).unwrap(),
        )
        .unwrap();
        let source = import_files::insert(
            None,
            &[image],
            import_files::Placement::Pages {
                at: 0,
                replace_blank: false,
            },
        )
        .unwrap();
        let marks = annotations::load(&lopdf::Document::load_mem(&source).unwrap());
        let original = marks[0].clone();
        app.tabs[0].pages = vec![PageSize {
            width: pages::A4[0],
            height: pages::A4[1],
        }];
        let scale = 0.75;
        let page_rect =
            Rect::from_min_size(pos2(60., 80.), vec2(pages::A4[0], pages::A4[1]) * scale);
        let frame = |app: &mut Viewer, p: egui::Pos2, down: Option<bool>| {
            let mut events = vec![egui::Event::PointerMoved(p)];
            if let Some(pressed) = down {
                events.push(egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if !artwork_overlay(
                            &app.content,
                            &mut app.editor,
                            &mut app.tabs[0],
                            ui,
                            0,
                            page_rect,
                            scale,
                            &mut app.status,
                        ) {
                            editing::page_interaction(
                                &mut app.editor,
                                &mut app.tabs[0],
                                ui,
                                0,
                                page_rect,
                                scale,
                                &mut app.status,
                            );
                        }
                    });
                },
            )
        };
        for mode in [
            editing::Mode::Draw,
            editing::Mode::Annotate,
            editing::Mode::Edit,
        ] {
            for handle in 0..5 {
                app.content = ContentState::new();
                app.editor = editing::EditorState::new();
                app.editor.mode = mode;
                app.editor.tool = editing::Tool::Select;
                app.editor.hide_guides = false;
                app.editor.snapping = false;
                app.tabs[0].group.clear();
                app.tabs[0].selected_annotation = Some(original.id.clone());
                app.tabs[0].session = Some(annotations::Session::new(
                    source.clone().into(),
                    marks.clone(),
                    true,
                ));
                let b = original.bounds();
                let bounds = Rect::from_min_max(
                    page_rect.min + vec2(b[0], b[1]) * scale,
                    page_rect.min + vec2(b[2], b[3]) * scale,
                )
                .expand(3.);
                let rotation = manipulation::rotation_handle(&original, scale).unwrap();
                let start = [
                    bounds.left_top(),
                    bounds.right_top(),
                    bounds.right_bottom(),
                    bounds.left_bottom(),
                    page_rect.min + vec2(rotation[0], rotation[1]) * scale,
                ][handle];
                if handle < 4 {
                    assert!(
                        !page_rect.contains(start),
                        "test must grab outside the sheet"
                    );
                }
                frame(&mut app, start, None);
                let output = frame(&mut app, start, None);
                for shape in output.shapes.iter().filter(|s| {
                    matches!(&s.shape,
                    egui::Shape::Circle(c) if c.stroke.color == theme::accent())
                }) {
                    assert!(
                        shape
                            .clip_rect
                            .contains_rect(shape.shape.visual_bounding_rect()),
                        "a page-edge handle must not be clipped"
                    );
                }
                let end = if handle == 4 {
                    start + vec2(50., 10.)
                } else {
                    start + (bounds.center() - start) * 0.2
                };
                frame(&mut app, start, Some(true));
                frame(&mut app, start.lerp(end, 0.5), None);
                frame(&mut app, end, Some(false));
                let session = app.tabs[0].session.as_mut().unwrap();
                let changed = &session.annotations[0];
                if handle == 4 {
                    assert!(
                        changed.rotation.abs() > 1.,
                        "outside rotation handle must work"
                    );
                } else {
                    assert!(
                        changed.rect[2] - changed.rect[0] < b[2] - b[0] - 20.,
                        "outside corner {handle} must resize the fitted image: {:?}",
                        changed.rect
                    );
                    assert!(
                        ((changed.rect[2] - changed.rect[0]) / (changed.rect[3] - changed.rect[1])
                            - 0.5)
                            .abs()
                            < 0.001
                    );
                }
                session.undo();
                assert_eq!(session.annotations, marks, "one undo restores the image");
            }
        }
    }

    #[test]
    fn embedded_full_page_image_has_mouse_controls_and_accepts_text() {
        let (mut app, ctx, _) = keyboard_fixture();
        let png = clipboard::png(2, 2, &[30, 100, 200, 255].repeat(4)).unwrap();
        let source = content::add_image(
            &convert::blank(300., 400.).unwrap(),
            1,
            [0., 0., 300., 400.],
            &png,
        )
        .unwrap();
        app.tabs[0].session = Some(mypdf_milestone0::annotations::Session::new(
            source.into(),
            vec![],
            true,
        ));
        app.tabs[0].pages[0] = PageSize {
            width: 300.,
            height: 400.,
        };
        app.editor.mode = editing::Mode::Edit;
        let refresh = |app: &mut Viewer| {
            let s = app.tabs[0].session.as_ref().unwrap();
            let key = (app.tabs[0].id, s.revision(), 0);
            app.content.key = Some(key);
            app.content.inspection = Some(Inspection {
                key,
                guides: Default::default(),
                text: Ok(vec![]),
                images: Ok(content::images(&s.source, 1).unwrap()),
                fields: Ok(vec![]),
                designed: Ok(vec![]),
            });
            app.content.image_mode = true;
            app.content.selected = Some(0);
        };
        refresh(&mut app);
        let rect = Rect::from_min_size(pos2(30., 80.), vec2(300., 400.));
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        smart_select(
                            &mut app.content,
                            &mut app.editor,
                            &mut app.tabs[0],
                            ui,
                            0,
                            rect,
                            1.,
                            &mut app.inspector,
                        );
                        overlay(
                            &mut app.content,
                            editing::Mode::Edit,
                            &app.tabs[0],
                            ui,
                            0,
                            rect,
                            1.,
                        );
                    });
                },
            )
        };
        let pointer = |app: &mut Viewer, p: [f32; 2], pressed: Option<bool>| {
            let pos = rect.min + vec2(p[0], p[1]);
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            frame(app, events)
        };
        let apply = |app: &mut Viewer| {
            assert!(app.content.image_transform.is_some());
            app.content_events(&ctx);
            keyboard_wait(app, &ctx);
            app.content
                .check_image_drag(app.tabs.first(), app.editor.mode);
            refresh(app);
        };
        frame(&mut app, vec![]);
        pointer(&mut app, [120., 150.], None);
        // An interrupted drag must never enqueue a document edit on release.
        pointer(&mut app, [120., 150.], Some(true));
        pointer(&mut app, [130., 160.], None);
        assert!(app.content.image_gesture.is_some());
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        pointer(&mut app, [130., 160.], Some(false));
        assert!(app.content.image_gesture.is_none() && app.content.image_layers.is_none());
        assert!(app.content.image_transform.is_none() && app.content.image_drop.is_none());
        refresh(&mut app);
        let start = rect.min + vec2(120., 150.);
        let end = rect.min + vec2(140., 170.);
        frame(
            &mut app,
            vec![
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerMoved(end),
                egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        apply(&mut app);
        let image = app
            .content
            .inspection
            .as_ref()
            .unwrap()
            .images
            .as_ref()
            .unwrap()[0]
            .clone();
        assert!(
            (image.rect[0] - 20.).abs() < 0.1 && (image.rect[1] - 20.).abs() < 0.1,
            "full-page images must move: {:?}",
            image.rect
        );
        // Resize from the visible top-left corner, retaining the opposite one.
        pointer(&mut app, [20., 20.], None);
        pointer(&mut app, [20., 20.], Some(true));
        pointer(&mut app, [45., 50.], None);
        pointer(&mut app, [70., 80.], Some(false));
        apply(&mut app);
        let image = app
            .content
            .inspection
            .as_ref()
            .unwrap()
            .images
            .as_ref()
            .unwrap()[0]
            .clone();
        assert!(image.rect[0] > 50. && image.rect[1] > 60.);
        let handle = [
            (image.rect[0] + image.rect[2]) / 2.,
            (image.rect[1] - 25.).max(12.),
        ];
        pointer(&mut app, handle, None);
        pointer(&mut app, handle, Some(true));
        pointer(&mut app, [handle[0] + 15., handle[1] + 2.], None);
        pointer(&mut app, [handle[0] + 30., handle[1] + 6.], Some(false));
        apply(&mut app);
        let rotated = app
            .content
            .inspection
            .as_ref()
            .unwrap()
            .images
            .as_ref()
            .unwrap()[0]
            .clone();
        assert_ne!(image.matrix, rotated.matrix);
        app.content.add_target = Some((app.tabs[0].id, 0));
        frame(&mut app, vec![]);
        pointer(&mut app, [100., 140.], None);
        pointer(&mut app, [100., 140.], Some(true));
        pointer(&mut app, [100., 140.], Some(false));
        assert!(app.content.new_placed);
        frame(
            &mut app,
            vec![egui::Event::Text("Text on embedded image".into())],
        );
        assert_eq!(app.content.new_text, "Text on embedded image");
        app.content.click_outside(app.tabs[0].id);
        app.finish_new_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        let source = &app.tabs[0].session.as_ref().unwrap().source;
        assert_eq!(
            content::images(source, 1).unwrap()[0].matrix,
            rotated.matrix
        );
        let extracted = lopdf::Document::load_mem(source)
            .unwrap()
            .extract_text(&[1])
            .unwrap();
        assert!(
            extracted
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .contains("Text on embedded image"),
            "text={extracted:?}, status={:?}",
            app.status
        );
    }

    #[test]
    fn edit_mode_moves_resizes_rotates_large_image_and_types_above_it() {
        use mypdf_milestone0::annotations::{Annotation, Kind, Style};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(400, 500, image::Rgb([50, 140, 220]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let mark = Annotation::new(
            0,
            [20., 40., 280., 350.],
            Kind::Image {
                png: png.into_inner().into(),
            },
            Style::default(),
        );
        let source = mypdf_milestone0::annotations::export(
            &convert::blank(300., 400.).unwrap(),
            std::slice::from_ref(&mark),
        )
        .unwrap();
        app.open_memory(PathBuf::from("Large image edit.pdf"), source, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.editor.mode = editing::Mode::Edit;
        app.editor.hide_guides = true;
        let page_rect = Rect::from_min_size(pos2(30., 80.), vec2(300., 400.));
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 800.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        smart_select(
                            &mut app.content,
                            &mut app.editor,
                            &mut app.tabs[0],
                            ui,
                            0,
                            page_rect,
                            1.,
                            &mut app.inspector,
                        );
                        let owns = artwork_overlay(
                            &app.content,
                            &mut app.editor,
                            &mut app.tabs[0],
                            ui,
                            0,
                            page_rect,
                            1.,
                            &mut app.status,
                        );
                        if !owns {
                            editing::page_interaction(
                                &mut app.editor,
                                &mut app.tabs[0],
                                ui,
                                0,
                                page_rect,
                                1.,
                                &mut app.status,
                            );
                        }
                        app.content.paused = owns;
                        overlay(
                            &mut app.content,
                            app.editor.mode,
                            &app.tabs[0],
                            ui,
                            0,
                            page_rect,
                            1.,
                        );
                    });
                },
            )
        };
        let pointer = |app: &mut Viewer, p: [f32; 2], pressed: Option<bool>| {
            let pos = page_rect.min + vec2(p[0], p[1]);
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            frame(app, events)
        };
        frame(&mut app, vec![]);
        pointer(&mut app, [120., 150.], None);
        pointer(&mut app, [120., 150.], Some(true));
        pointer(&mut app, [120., 150.], Some(false));
        assert_eq!(
            app.tabs[0].selected_annotation.as_deref(),
            Some(mark.id.as_str())
        );
        let output = frame(&mut app, vec![]);
        assert!(
            output
                .shapes
                .iter()
                .filter(|s| matches!(s.shape, egui::epaint::Shape::Circle(_)))
                .count()
                >= 4,
            "selection handles must remain visible when guides are hidden"
        );
        pointer(&mut app, [120., 150.], Some(true));
        let dragging = pointer(&mut app, [125., 155.], None);
        let target = page_rect.min + vec2(25., 45.);
        assert!(dragging.shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Mesh(m) if m.calc_bounds().min.distance(target) < 0.1)
        ), "an inserted image must also follow the pointer before release");
        pointer(&mut app, [130., 160.], Some(false));
        let moved = app.tabs[0].session.as_ref().unwrap().annotations[0].clone();
        assert!((moved.rect[0] - 30.).abs() < 0.1, "{:?}", moved.rect);
        assert!(moved.rect[1] > mark.rect[1] + 4., "{:?}", moved.rect);
        pointer(&mut app, [moved.rect[2], moved.rect[3]], None);
        pointer(&mut app, [moved.rect[2], moved.rect[3]], Some(true));
        pointer(&mut app, [moved.rect[2] - 20., moved.rect[3] - 20.], None);
        pointer(
            &mut app,
            [moved.rect[2] - 40., moved.rect[3] - 40.],
            Some(false),
        );
        let resized = app.tabs[0].session.as_ref().unwrap().annotations[0].clone();
        assert!(resized.rect[2] < moved.rect[2] - 20., "{:?}", resized.rect);
        let handle = [
            (resized.rect[0] + resized.rect[2]) / 2.,
            resized.rect[1] - 25.,
        ];
        pointer(&mut app, handle, None);
        pointer(&mut app, handle, Some(true));
        pointer(&mut app, [handle[0] + 20., handle[1] + 5.], None);
        pointer(&mut app, [handle[0] + 35., handle[1] + 10.], Some(false));
        let rotated = app.tabs[0].session.as_ref().unwrap().annotations[0].clone();
        assert!(
            rotated.rotation.abs() > 1.,
            "rotation handle must work in Edit"
        );
        assert!(app.editor.mode == editing::Mode::Edit && app.editor.hide_guides);
        // The selected image must not intercept the text tool's click or typing.
        let session = app.tabs[0].session.as_ref().unwrap();
        app.content.inspection = Some(Inspection {
            key: (app.tabs[0].id, session.revision(), 0),
            text: Ok(mypdf_milestone0::text_geometry::runs(&session.source, 1).unwrap()),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
            guides: Default::default(),
        });
        app.content.add_target = Some((app.tabs[0].id, 0));
        frame(&mut app, vec![]);
        pointer(&mut app, [90., 140.], None);
        pointer(&mut app, [90., 140.], Some(true));
        pointer(&mut app, [90., 140.], Some(false));
        assert!(app.content.new_placed);
        frame(&mut app, vec![egui::Event::Text("Over the image".into())]);
        assert_eq!(app.content.new_text, "Over the image");
        pointer(&mut app, [210., 230.], Some(true));
        pointer(&mut app, [210., 230.], Some(false));
        assert!(app.content.new_commit);
        app.finish_new_text(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let marks = &app.tabs[0].session.as_ref().unwrap().annotations;
        assert_eq!(marks[0], rotated);
        assert_eq!(marks[1].kind.text(), Some("Over the image"));
    }

    #[test]
    fn click_away_keeps_new_text_above_image_and_reopens_with_formatting() {
        use eframe::App;
        use mypdf_milestone0::annotations::{Annotation, Kind, Style};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(100, 100, image::Rgb([25, 120, 210]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = Annotation::new(
            0,
            [20., 20., 280., 200.],
            Kind::Image {
                png: png.into_inner().into(),
            },
            Style::default(),
        );
        let source = mypdf_milestone0::annotations::export(
            &convert::blank(300., 240.).unwrap(),
            std::slice::from_ref(&image),
        )
        .unwrap();
        app.open_memory(PathBuf::from("Text over image.pdf"), source, &ctx);
        let frame = |app: &mut Viewer| {
            let _ = ctx.run(
                egui::RawInput {
                    max_texture_side: Some(8192),
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 820.))),
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        let wait = |app: &mut Viewer| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                frame(app);
                if !app.content.busy && app.tabs[0].session.as_ref().is_some_and(|s| s.editable) {
                    break;
                }
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        wait(&mut app);
        app.editor.mode = editing::Mode::Edit;
        let id = app.tabs[0].id;
        app.content
            .place_text(id, 0, [40., 50.], app.tabs[0].pages[0]);
        app.content.new_text = "Text above image".into();
        app.content.new_alignment = Alignment::Center;
        app.content.click_outside(id);
        assert!(app.content.new_commit);
        app.finish_new_text(&ctx);
        wait(&mut app);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(session.annotations.len(), 2);
        assert_eq!(session.annotations[0], image);
        let text = session.annotations[1].clone();
        assert_eq!(text.kind.text(), Some("Text above image"));
        let mut draft = annotation_candidate(&text, (id, session.revision(), 0));
        assert!(
            !draft.changed(),
            "Opening centered text must not rewrite it"
        );
        assert!(matches!(&draft.target,InlineTarget::Block(b) if b.alignment==Alignment::Center));
        draft.text.push('!');
        app.content.existing = Some(draft);
        app.content.new_commit = true;
        app.finish_new_text(&ctx);
        wait(&mut app);
        let session = app.tabs[0].session.as_mut().unwrap();
        assert_eq!(session.annotations[1].id, text.id);
        assert_eq!(
            session.annotations[1].kind.text(),
            Some("Text above image!")
        );
        assert_eq!(session.annotations[0], image);
        session.undo();
        assert_eq!(session.annotations[1].kind.text(), Some("Text above image"));
        session.redo();
        assert_eq!(
            session.annotations[1].kind.text(),
            Some("Text above image!")
        );
    }

    #[test]
    fn nearby_style_is_explicit_and_matches_only_the_new_block() {
        let pdf = mypdf_milestone0::content::add_text(
            &convert::blank(300., 400.).unwrap(),
            1,
            "Nearby",
            [30., 40., 200., 60.],
            12.,
            [0.2, 0.4, 0.6],
        )
        .unwrap();
        let runs = mypdf_milestone0::text_geometry::runs(&pdf, 1).unwrap();
        let mut state = ContentState::new();
        state.place_text(
            9,
            0,
            [32., 80.],
            PageSize {
                width: 300.,
                height: 400.,
            },
        );
        state.new_text = "New words".into();
        let original = state.new_size;
        state.inspection = Some(Inspection {
            key: (9, 0, 0),
            guides: Default::default(),
            text: Ok(runs),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        assert_eq!(state.new_size, original);
        assert!(state.match_surrounding());
        assert_eq!(state.new_size, 12.);
        assert_eq!(state.new_color, [0.2, 0.4, 0.6]);
        assert_eq!(state.new_text, "New words");
        assert_eq!(state.new_spans.len(), 1);
        state.add_target = Some((10, 0));
        assert!(!state.match_surrounding());
    }

    use super::*;
    #[test]
    fn complete_table_selection_preserves_partial_selections_and_pending_edits() {
        let key = (1, 0, 0);
        let rect = [40., 80., 440., 200.];
        let item = InlineText {
            key,
            target: InlineTarget::Run(0),
            geometry: None,
            original: "Cell".into(),
            text: "Cell".into(),
            rect: [50., 90., 100., 110.],
            size: 12.,
            color: [0.; 3],
            font: "Helvetica".into(),
            focus: true,
        };
        let mut state = ContentState::new();
        state.table_selection = Some((key, rect));
        state.existing = selected_block(
            vec![item],
            rect,
            PageSize {
                width: 500.,
                height: 600.,
            },
        );
        assert!(state.selects_complete_table(key, rect));
        assert!(!state.selects_complete_table((1, 1, 0), rect));
        assert!(!state.selects_complete_table(key, [40., 80., 460., 200.]));
        assert!(!state.selects_complete_table(key, [120., 80., 440., 200.]));
        state.existing.as_mut().unwrap().text.push('!');
        assert!(!state.selects_complete_table(key, rect));
    }

    #[test]
    fn spacing_adjustment_preserves_indents_and_is_written_to_pdf() {
        use mypdf_milestone0::{
            rich_text::{self, LineLayout},
            text_geometry,
        };
        let text = "First line\nSecond line\nThird line";
        let mut layout = vec![
            LineLayout {
                start: 0,
                left: 0.,
                baseline: 20.,
            },
            LineLayout {
                start: 11,
                left: 12.,
                baseline: 40.,
            },
            LineLayout {
                start: 23,
                left: 0.,
                baseline: 80.,
            },
        ];
        scale_line_spacing(&mut layout, 45.);
        assert_eq!(
            layout.iter().map(|l| l.baseline).collect::<Vec<_>>(),
            vec![20., 50., 110.]
        );
        assert_eq!(layout[1].left, 12.);
        let spans = vec![formatting::span(0, 12., [0.; 3], text.len())];
        let pdf = rich_text::add_positioned(
            &convert::blank(595., 842.).unwrap(),
            1,
            text,
            [40., 60., 400., 150.],
            &spans,
            &layout,
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("spacing.pdf");
        std::fs::write(&path, pdf).unwrap();
        let reopened = text_geometry::runs(&std::fs::read(path).unwrap(), 1).unwrap();
        for (run, expected) in reopened.iter().zip([80., 110., 170.]) {
            assert!((run.layout.as_ref().unwrap().origin[1] - expected).abs() < 0.1);
        }
        assert_eq!(reopened.len(), 3);
    }

    #[test]
    fn translation_selection_is_scoped_to_its_inline_document_page_and_revision() {
        use egui::text::{CCursor, CCursorRange};
        let ctx = egui::Context::default();
        let mut content = ContentState::new();
        let selection = |id| {
            let mut state = egui::text_edit::TextEditState::default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::two(CCursor::new(6), CCursor::new(14))));
            state.store(&ctx, id);
        };
        content.existing = Some(InlineText {
            key: (11, 3, 2),
            target: InlineTarget::Run(0),
            geometry: None,
            original: "First İstanbul last".into(),
            text: "First İstanbul last".into(),
            rect: [10., 10., 200., 40.],
            size: 18.,
            color: [0.; 3],
            font: "Helvetica".into(),
            focus: false,
        });
        selection(egui::Id::new((11_u64, 2_usize, "inline_existing_text")));
        assert_eq!(
            content
                .selected_translation_text(&ctx, (11, 3, 2))
                .as_deref(),
            Some("İstanbul")
        );
        assert_eq!(
            content.translation_anchor(&ctx, (11, 3, 2)),
            Some([10., 10., 200., 40.])
        );
        assert!(
            content
                .translation_source_object(&ctx, (11, 3, 2))
                .is_none()
        );
        for key in [(12, 3, 2), (11, 3, 1), (11, 4, 2)] {
            assert!(content.selected_translation_text(&ctx, key).is_none());
            assert!(content.translation_anchor(&ctx, key).is_none());
        }
        content.existing.as_mut().unwrap().target =
            InlineTarget::Annotation("source-object".into());
        assert_eq!(
            content
                .translation_source_object(&ctx, (11, 3, 2))
                .as_deref(),
            Some("source-object")
        );
        assert_eq!(
            content.existing.as_ref().unwrap().text,
            "First İstanbul last"
        );

        content.existing = None;
        content.new_placed = true;
        content.add_target = Some((11, 2));
        content.new_text = "First İstanbul last".into();
        content.new_rect = [30., 40., 200., 50.];
        selection(egui::Id::new((11_u64, 2_usize, "inline_new_text")));
        assert_eq!(
            content
                .selected_translation_text(&ctx, (11, 3, 2))
                .as_deref(),
            Some("İstanbul")
        );
        assert_eq!(
            content.translation_anchor(&ctx, (11, 3, 2)),
            Some([30., 40., 230., 90.])
        );
        for key in [(12, 3, 2), (11, 3, 1)] {
            assert!(content.selected_translation_text(&ctx, key).is_none());
        }
        assert_eq!(content.new_text, "First İstanbul last");
        assert!(!content.new_commit);
    }

    #[test]
    fn cancelled_ocr_discards_even_an_already_completed_worker_result() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let original = convert::blank(200., 200.).unwrap();
        app.open_memory(PathBuf::from("Cancel scan.pdf"), original.clone(), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        let progress = Arc::new(super::super::recognize::Progress::default());
        app.content.busy = true;
        app.content.recognition = Some(progress.clone());
        app.ocr_progress = Some(progress.clone());
        app.content
            .tx
            .send(Ok(AppliedChange {
                id: app.tabs[0].id,
                revision,
                document: PreparedDocument::from_bytes(convert::blank(400., 400.).unwrap())
                    .unwrap(),
                appearance: None,
                note: None,
                recorded: None,
                field_input: None,
            }))
            .unwrap();
        progress.cancellation.cancel();
        app.content_events(&ctx);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(session.source.as_ref(), original);
        assert_eq!(session.revision(), revision);
        assert!(!session.can_undo());
        assert!(!app.content.busy);
        assert!(app.ocr_progress.is_none());
        assert_eq!(
            Arc::strong_count(&progress),
            1,
            "the UI releases the completed job"
        );
        assert!(
            app.status
                .as_ref()
                .is_some_and(|(message, error)| !error && message.contains("cancelled"))
        );
    }

    #[test]
    fn dropping_content_cancels_its_ocr_worker() {
        let progress = Arc::new(super::super::recognize::Progress::default());
        let mut state = ContentState::new();
        state.recognition = Some(progress.clone());
        drop(state);
        assert!(progress.cancellation.is_cancelled());
        assert_eq!(Arc::strong_count(&progress), 1);
    }

    #[test]
    fn block_alignment_and_position_are_saved_without_changing_words() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = content::add_text(
            &convert::blank(595., 842.).unwrap(),
            1,
            "Keep these words",
            [50., 70., 400., 100.],
            18.,
            [0.; 3],
        )
        .unwrap();
        app.open_memory(PathBuf::from("Text layout.pdf"), source.clone(), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let run = mypdf_milestone0::text_geometry::runs(&source, 1)
            .unwrap()
            .remove(0);
        let item = InlineText {
            key: (app.tabs[0].id, 0, 0),
            target: InlineTarget::Run(0),
            geometry: run.layout.clone(),
            original: run.text.clone(),
            text: run.text,
            rect: run.rect.unwrap(),
            size: run.size,
            color: run.color,
            font: run.base_font,
            focus: false,
        };
        let mut draft =
            selected_block(vec![item], [50., 70., 450., 170.], app.tabs[0].pages[0]).unwrap();
        assert!(!draft.changed());
        draft.rect = [80., 200., 480., 300.];
        let InlineTarget::Block(block) = &mut draft.target else {
            panic!()
        };
        block.alignment = Alignment::Right;
        assert!(draft.changed());
        app.content.existing = Some(draft);
        app.finish_existing_text(&ctx);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let bytes = &app.tabs[0].session.as_ref().unwrap().source;
        let runs = mypdf_milestone0::text_geometry::runs(bytes, 1).unwrap();
        let run = runs.iter().find(|r| r.text == "Keep these words").unwrap();
        let rect = run.rect.unwrap();
        assert!(
            rect[0] > 250. && rect[1] > 195. && rect[2] < 482.,
            "{rect:?}"
        );
        assert!(app.content.existing.is_none());
    }

    #[test]
    fn edited_pdf_text_drag_moves_preview_and_commits_one_undoable_change() {
        // Exercise interior drags for single-run and area editors.
        for area in [false, true] {
            let ctx = egui::Context::default();
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            let selected_text = if area {
                "Move me\nSecond line"
            } else {
                "Move me"
            };
            let source = content::add_text(
                &content::add_text(
                    &convert::blank(595., 842.).unwrap(),
                    1,
                    selected_text,
                    [50., 70., 300., 100.],
                    18.,
                    [0.; 3],
                )
                .unwrap(),
                1,
                "Unselected neighbor",
                [370., 70., 220., 100.],
                14.,
                [0.; 3],
            )
            .unwrap();
            app.open_memory(PathBuf::from("Movable text.pdf"), source.clone(), &ctx);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while app.tabs[0].session.is_none() {
                app.events(&ctx);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let runs = mypdf_milestone0::text_geometry::runs(&source, 1).unwrap();
            let neighbor = runs
                .iter()
                .find(|r| r.text == "Unselected neighbor")
                .unwrap()
                .rect;
            let items: Vec<_> = runs
                .into_iter()
                .enumerate()
                .filter(|(_, run)| run.text != "Unselected neighbor")
                .map(|(ordinal, run)| InlineText {
                    key: (app.tabs[0].id, 0, 0),
                    target: InlineTarget::Run(ordinal),
                    geometry: run.layout.clone(),
                    original: run.text.clone(),
                    text: run.text,
                    rect: run.rect.unwrap(),
                    size: run.size,
                    color: run.color,
                    font: run.base_font,
                    focus: true,
                })
                .collect();
            app.content.existing = if area {
                selected_block(items, [50., 70., 350., 170.], app.tabs[0].pages[0])
            } else {
                items.into_iter().next()
            };
            let page_rect = Rect::from_min_size(pos2(20., 20.), vec2(595., 842.) * 1.25);
            let frame = |app: &mut Viewer, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 1200.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            overlay(
                                &mut app.content,
                                editing::Mode::Edit,
                                &app.tabs[0],
                                ui,
                                0,
                                page_rect,
                                1.25,
                            );
                        });
                    },
                )
            };
            let pointer = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let key = |key, modifiers| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            let _ = frame(&mut app, vec![]);
            let _ = frame(&mut app, vec![]);
            let _ = frame(
                &mut app,
                vec![
                    key(egui::Key::A, egui::Modifiers::COMMAND),
                    egui::Event::Text("Moved words".into()),
                ],
            );
            let r = app.content.existing.as_ref().unwrap().rect;
            let start = page_rect.min + vec2((r[0] + r[2]) / 2., (r[1] + r[3]) / 2.) * 1.25;
            let _ = frame(
                &mut app,
                vec![egui::Event::PointerMoved(start), pointer(start, true)],
            );
            // Keep the clean page pending through this drag frame, regardless
            // of how fast the render worker finishes on the test machine.
            let (_send, receive) = mpsc::channel();
            if let Some(erased) = &mut app.content.erased {
                erased.texture = None;
                erased.rx = Some(receive);
            }
            let end = start + vec2(65., 110.) * 1.25;
            let output = frame(&mut app, vec![egui::Event::PointerMoved(end)]);
            assert_eq!(
                output.platform_output.cursor_icon,
                egui::CursorIcon::Grabbing
            );
            let draft = app
                .content
                .existing
                .as_ref()
                .expect("drag keeps the text editor open");
            let InlineTarget::Block(block) = &draft.target else {
                panic!("moving a run promotes it to a safe replacement block")
            };
            let moved = draft.rect;
            assert!(
                (moved[0] - (block.initial_origin[0] + 65.)).abs() < 0.01,
                "{moved:?}"
            );
            assert!(
                (moved[1] - (block.initial_origin[1] + 110.)).abs() < 0.01,
                "{moved:?}"
            );
            assert!(
                block.masks.iter().all(|r| r[1] < moved[1]),
                "original masks do not travel with the editor"
            );
            for mask in &block.masks {
                let target = Rect::from_min_max(
                    page_rect.min + vec2(mask[0], mask[1]) * 1.25,
                    page_rect.min + vec2(mask[2], mask[3]) * 1.25,
                )
                .expand(2.);
                assert!(
                    !output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Rect(rect) if rect.fill == Color32::WHITE && rect.rect == target)),
                    "a pending preview must leave the original page background visible"
                );
            }
            let expected = page_rect.min + vec2(moved[0], moved[1]) * 1.25;
            let text_position = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == "Moved words" => {
                        Some(text.pos)
                    }
                    _ => None,
                })
                .expect("edited words are painted");
            assert!(
                (text_position - expected).length() < 1.,
                "text is painted at the moved position during this drag frame: {text_position:?} vs {expected:?}"
            );
            assert!(
                output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == theme::accent() && (points[0] - expected).length() < 0.01)),
                "selection outline is painted at the same new position in this frame"
            );
            assert_eq!(
                &*app.tabs[0].session.as_ref().unwrap().source,
                &source,
                "dragging previews the whole draft without mutating the PDF"
            );
            let output = frame(&mut app, vec![pointer(end, false)]);
            assert_eq!(output.platform_output.cursor_icon, egui::CursorIcon::Grab);
            assert!(
                ctx.wants_keyboard_input(),
                "moving must not route typing Undo to a previous document change"
            );
            assert_eq!(app.content.existing.as_ref().unwrap().text, "Moved words");
            let pending = app.content.existing.clone();
            let _ = frame(
                &mut app,
                vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
            );
            assert!(app.content.existing.is_none());
            assert_eq!(
                &*app.tabs[0].session.as_ref().unwrap().source,
                &source,
                "Escape cancels the move and typing without creating history"
            );
            assert!(!app.tabs[0].session.as_ref().unwrap().can_undo());
            app.content.existing = pending;
            app.finish_existing_text(&ctx);
            while app.content.busy {
                app.content_events(&ctx);
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(app.content.existing.is_none(), "{:?}", app.status);
            let committed = app.tabs[0].session.as_ref().unwrap().source.clone();
            let runs = mypdf_milestone0::text_geometry::runs(&committed, 1).unwrap();
            let edited: Vec<_> = runs
                .iter()
                .filter(|run| !run.text.is_empty() && run.text != "Unselected neighbor")
                .collect();
            assert_eq!(
                edited
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
                "Moved words"
            );
            assert!(
                !runs
                    .iter()
                    .any(|r| r.text.contains("Move me") || r.text.contains("Second line"))
            );
            let actual = edited[0].rect.unwrap();
            assert!(
                (actual[0] - moved[0]).abs() < 4. && (actual[1] - moved[1]).abs() < 20.,
                "{actual:?} vs {moved:?}"
            );
            assert_eq!(
                runs.iter()
                    .find(|r| r.text == "Unselected neighbor")
                    .unwrap()
                    .rect,
                neighbor
            );
            app.editor_undo(false);
            let session = app.tabs[0].session.as_ref().unwrap();
            assert_eq!(
                &*session.source, &source,
                "one Undo restores original content and position"
            );
            assert!(
                !session.can_undo(),
                "movement and typing are one atomic edit"
            );
            app.editor_undo(true);
            assert_eq!(
                &*app.tabs[0].session.as_ref().unwrap().source,
                &*committed,
                "Redo restores the exact edited-and-moved PDF"
            );
        }
    }

    #[test]
    fn add_text_click_centers_the_first_line_at_every_zoom() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let id = app.tabs[0].id;
        for scale in [0.75, 1., 2.] {
            for size in [12., 24.] {
                app.content = ContentState::new();
                app.content.inspection = Some(Inspection {
                    key: (id, app.tabs[0].session.as_ref().unwrap().revision(), 0),
                    text: Ok(vec![]),
                    images: Ok(vec![]),
                    fields: Ok(vec![]),
                    designed: Ok(vec![]),
                    guides: Default::default(),
                });
                app.content.new_size = size;
                app.content.add_target = Some((id, 0));
                let page_rect = Rect::from_min_size(pos2(30., 40.), vec2(595., 842.) * scale);
                let click = page_rect.min + vec2(70., 120.) * scale;
                let frame = |app: &mut Viewer, events| {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                pos2(0., 0.),
                                vec2(1500., 1900.),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                overlay(
                                    &mut app.content,
                                    editing::Mode::Edit,
                                    &app.tabs[0],
                                    ui,
                                    0,
                                    page_rect,
                                    scale,
                                );
                            });
                        },
                    );
                };
                frame(&mut app, vec![]);
                for pressed in [true, false] {
                    frame(
                        &mut app,
                        vec![
                            egui::Event::PointerMoved(click),
                            egui::Event::PointerButton {
                                pos: click,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                    );
                }
                assert!(app.content.new_placed);
                frame(&mut app, vec![]);
                let center = || {
                    ctx.data(|data| {
                        data.get_temp::<f32>(egui::Id::new("new_text_first_line_center"))
                            .unwrap()
                    })
                };
                assert!(
                    (center() - click.y).abs() <= 2.,
                    "empty: size={size}, zoom={scale}: {} vs {}",
                    center(),
                    click.y
                );
                frame(&mut app, vec![egui::Event::Text("Hello".into())]);
                frame(&mut app, vec![]);
                assert_eq!(app.content.new_text, "Hello");
                assert!(
                    (center() - click.y).abs() <= 2.,
                    "typed: size={size}, zoom={scale}: {} vs {}",
                    center(),
                    click.y
                );
                assert!((app.content.new_rect[0] - 70.).abs() < 0.1);
                let rect = app.content.new_rect;
                let committed = content::add_text(
                    &app.tabs[0].session.as_ref().unwrap().source,
                    1,
                    "Hello",
                    rect,
                    size,
                    [0.; 3],
                )
                .unwrap();
                let run = mypdf_milestone0::text_geometry::runs(&committed, 1)
                    .unwrap()
                    .remove(0);
                let bounds = run.rect.unwrap();
                assert!(
                    bounds[1] < 120. && bounds[3] > 120.,
                    "saved line must straddle the click: {bounds:?}"
                );
                let single_height = app.content.new_rect[3];
                assert!((single_height - size * 1.3).abs() < 1., "{single_height}");
                frame(&mut app, vec![egui::Event::Text("\nSecond line".into())]);
                assert_eq!(app.content.new_text, "Hello\nSecond line");
                let two_lines = app.content.new_rect[3];
                assert!((two_lines - size * 2.6).abs() < 1., "{two_lines}");
                content::add_text(
                    &app.tabs[0].session.as_ref().unwrap().source,
                    1,
                    &app.content.new_text,
                    app.content.new_rect,
                    size,
                    [0.; 3],
                )
                .expect("the fitted two-line box must also save");
                app.content.new_rect[2] = 60.;
                frame(&mut app, vec![]);
                assert!(
                    app.content.new_rect[3] > two_lines,
                    "wrapping grows the box"
                );
                app.content.new_rect[2] = 240.;
                frame(&mut app, vec![]);
                assert!((app.content.new_rect[3] - two_lines).abs() < 0.1);
                // Exercise real deletion: the empty placeholder returns to one row.
                frame(
                    &mut app,
                    vec![egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    }],
                );
                frame(
                    &mut app,
                    vec![egui::Event::Key {
                        key: egui::Key::Backspace,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
                assert!(app.content.new_text.is_empty());
                assert!(
                    (app.content.new_rect[3] - single_height).abs() < 0.1,
                    "empty {} vs typed {single_height}; size={size}, zoom={scale}",
                    app.content.new_rect[3]
                );
                app.content.new_size *= 2.;
                frame(&mut app, vec![]);
                assert!((app.content.new_rect[3] - size * 2.6).abs() < 1.);
            }
        }
        app.content
            .place_text(id, 0, [2., 0.], app.tabs[0].pages[0]);
        assert_eq!(app.content.new_rect[1], 0.);
    }

    #[test]
    fn text_drag_keeps_final_release_position_for_coalesced_input() {
        for new_text in [false, true] {
            for event_mode in 0..3 {
                let ctx = egui::Context::default();
                let mut app =
                    Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
                app.new_blank(&ctx);
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while app.tabs[0].pages.is_empty() {
                    app.events(&ctx);
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let id = app.tabs[0].id;
                if new_text {
                    app.content
                        .place_text(id, 0, [50., 70.], app.tabs[0].pages[0]);
                    app.content.new_text = "Move text".into();
                } else {
                    app.content.existing = Some(InlineText {
                        key: (id, 0, 0),
                        target: InlineTarget::Run(0),
                        geometry: None,
                        original: "Move text".into(),
                        text: "Move text".into(),
                        rect: [50., 70., 170., 90.],
                        size: 18.,
                        color: [0.; 3],
                        font: "Helvetica".into(),
                        focus: false,
                    });
                }
                let frame = |app: &mut Viewer, events| {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 1000.))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                overlay(
                                    &mut app.content,
                                    editing::Mode::Edit,
                                    &app.tabs[0],
                                    ui,
                                    0,
                                    Rect::from_min_size(pos2(20., 20.), vec2(595., 842.)),
                                    1.,
                                );
                            });
                        },
                    );
                };
                let button = |pos, pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(&mut app, vec![]);
                frame(&mut app, vec![]);
                let start = if new_text {
                    let [x, y, w, h] = app.content.new_rect;
                    pos2(20. + x + w / 2., 20. + y + h / 2.)
                } else {
                    let r = app.content.existing.as_ref().unwrap().rect;
                    pos2(20. + (r[0] + r[2]) / 2., 20. + (r[1] + r[3]) / 2.)
                };
                let end = start + vec2(130., 95.);
                if event_mode == 2 {
                    frame(
                        &mut app,
                        vec![
                            egui::Event::PointerMoved(start),
                            button(start, true),
                            egui::Event::PointerMoved(end),
                            button(end, false),
                        ],
                    );
                } else {
                    frame(
                        &mut app,
                        vec![egui::Event::PointerMoved(start), button(start, true)],
                    );
                    if event_mode == 0 {
                        frame(
                            &mut app,
                            vec![egui::Event::PointerMoved(start + vec2(40., 30.))],
                        );
                    }
                    frame(
                        &mut app,
                        vec![egui::Event::PointerMoved(end), button(end, false)],
                    );
                }
                let (actual, initial) = if new_text {
                    (
                        app.content.new_rect,
                        [50., 70. - app.content.new_size * 1.3 / 2.],
                    )
                } else {
                    let draft = app.content.existing.as_ref().expect("drag keeps editor");
                    let InlineTarget::Block(block) = &draft.target else {
                        panic!("fast drag promotes run: mode {event_mode}")
                    };
                    (draft.rect, block.initial_origin)
                };
                assert!(
                    (actual[0] - initial[0] - 130.).abs() < 0.01
                        && (actual[1] - initial[1] - 95.).abs() < 0.01,
                    "new={new_text} mode={event_mode}: {actual:?} vs {initial:?}"
                );
                frame(&mut app, vec![]);
                let retained = if new_text {
                    app.content.new_rect
                } else {
                    app.content.existing.as_ref().unwrap().rect
                };
                assert_eq!(actual, retained, "final placement remains after release");
            }
        }
    }

    #[test]
    fn transformed_document_text_keeps_geometry_preview_and_dragged_save() {
        use mypdf_milestone0::{annotations, text_layer};
        for (rotation, flip_x, flip_y) in
            [(27.8, false, false), (0., true, false), (-18., false, true)]
        {
            let ctx = egui::Context::default();
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            let source = text_layer::add(
                &convert::blank(595., 842.).unwrap(),
                1,
                "Rotated document text",
                [120., 100., 220., 60.],
                18.,
                [0.1, 0.2, 0.3],
                &TextFormat::default(),
                &[],
            )
            .unwrap();
            let mut marks = annotations::load(&lopdf::Document::load_mem(&source).unwrap());
            marks[0].rotation = rotation;
            marks[0].flip_x = flip_x;
            marks[0].flip_y = flip_y;
            let original = marks[0].clone();
            let source = annotations::export(&source, &marks).unwrap();
            app.open_memory(PathBuf::from("Rotated text.pdf"), source.clone(), &ctx);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while app.tabs[0].session.is_none() {
                app.events(&ctx);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            app.content.existing = Some(annotation_candidate(&original, (app.tabs[0].id, 0, 0)));
            let draft = app.content.existing.as_ref().unwrap();
            assert!(
                !draft.changed(),
                "selecting rotated text must not alter its dimensions"
            );
            assert_eq!(draft.rect, original.rect);
            let InlineTarget::Block(block) = &draft.target else {
                panic!()
            };
            assert_eq!(
                block.masks,
                vec![original.bounds()],
                "erase the entire rotated original"
            );
            let page_rect = Rect::from_min_size(pos2(20., 20.), vec2(595., 842.));
            let frame = |app: &mut Viewer, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 1000.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            overlay(
                                &mut app.content,
                                editing::Mode::Edit,
                                &app.tabs[0],
                                ui,
                                0,
                                page_rect,
                                1.,
                            );
                        });
                    },
                )
            };
            let _ = frame(&mut app, vec![]);
            let output = frame(&mut app, vec![]);
            assert!(!app.content.existing.as_ref().unwrap().changed());
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == original.kind.text().unwrap() =>
                    {
                        Some(text)
                    }
                    _ => None,
                })
                .collect();
            if !flip_x && !flip_y {
                assert_eq!(texts.len(), 1, "only the rotated preview is painted");
                assert!((texts[0].angle - rotation.to_radians()).abs() < 0.001);
            } else {
                assert!(
                    texts.is_empty(),
                    "mirrored text uses transformed meshes, not a horizontal editor"
                );
            }
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            // Click a character in its rotated/mirrored on-page location and type.
            let galley =
                annotation_render::layer_layout(&ctx, &original, original.kind.text().unwrap(), 1.);
            let caret = galley.pos_from_cursor(egui::text::CCursor::new(3)).center();
            let p = original.rotated([
                original.rect[0] + caret.x - galley.rect.min.x,
                original.rect[1] + caret.y,
            ]);
            let caret = page_rect.min + vec2(p[0], p[1]);
            let _ = frame(&mut app, vec![egui::Event::PointerMoved(caret)]);
            let _ = frame(&mut app, vec![button(caret, true)]);
            let _ = frame(&mut app, vec![button(caret, false)]);
            let _ = frame(&mut app, vec![egui::Event::Text("X".into())]);
            assert_eq!(
                app.content.existing.as_ref().unwrap().text,
                "RotXated document text",
                "click maps to the rotated caret"
            );
            let _ = frame(
                &mut app,
                vec![
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::Text(original.kind.text().unwrap().into()),
                ],
            );
            let before_move = app.content.existing.as_ref().unwrap().rect;
            let bounds = app.content.existing.as_ref().unwrap().bounds();
            let start =
                page_rect.min + vec2((bounds[0] + bounds[2]) / 2., (bounds[1] + bounds[3]) / 2.);
            let hover = frame(&mut app, vec![egui::Event::PointerMoved(start)]);
            assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::Grab);
            let _ = frame(&mut app, vec![button(start, true)]);
            let end = start + vec2(40., 60.);
            let moved = frame(&mut app, vec![egui::Event::PointerMoved(end)]);
            assert_eq!(
                moved.platform_output.cursor_icon,
                egui::CursorIcon::Grabbing
            );
            let _ = frame(&mut app, vec![button(end, false)]);
            let draft = app.content.existing.as_ref().unwrap();
            for (i, actual) in draft.rect.iter().enumerate() {
                let expected = before_move[i] + if i % 2 == 0 { 40. } else { 60. };
                assert!(
                    (actual - expected).abs() < 0.001,
                    "move must translate without resizing: {:?}",
                    draft.rect
                );
            }
            assert_eq!(draft.transformed_preview().unwrap().rotation, rotation);
            app.content.new_commit = true;
            app.finish_new_text(&ctx);
            while app.content.busy {
                app.content_events(&ctx);
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let session = app.tabs[0].session.as_ref().unwrap();
            let updated = session
                .annotations
                .iter()
                .find(|a| a.id == original.id)
                .unwrap();
            assert_eq!(updated.rotation, rotation);
            assert_eq!((updated.flip_x, updated.flip_y), (flip_x, flip_y));
            assert_eq!(updated.kind.text(), original.kind.text());
            assert!((updated.rect[0] - before_move[0] - 40.).abs() < 0.001);
            assert!(session.can_undo());
        }
    }

    #[test]
    fn transformed_canvas_edits_grow_before_commit_and_allow_adding_more_text() {
        use mypdf_milestone0::{annotations, text_layer};
        for (rotation, flip_x, text, font_size) in [
            (27.8, false, "hello\n", 18.),
            (0., false, "hello\nworld", 18.),
            (0., true, "hello\nworld", 18.),
            (-18., false, "Longer words wrap into several lines", 18.),
            (27.8, false, "hello", 36.),
        ] {
            let ctx = egui::Context::default();
            let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
            let source = text_layer::add(
                &convert::blank(595., 842.).unwrap(),
                1,
                "hello",
                [100., 180., 108., 27.],
                18.,
                [0.; 3],
                &TextFormat::default(),
                &[],
            )
            .unwrap();
            let mut marks = annotations::load(&lopdf::Document::load_mem(&source).unwrap());
            marks[0].rotation = rotation;
            marks[0].flip_x = flip_x;
            let original = marks[0].clone();
            let origin = original.rotated([original.rect[0], original.rect[1]]);
            let source = annotations::export(&source, &marks).unwrap();
            app.open_memory(PathBuf::from("Text line breaks.pdf"), source, &ctx);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while app.tabs[0].session.is_none() {
                app.events(&ctx);
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let id = app.tabs[0].id;
            app.content.existing = Some(annotation_candidate(&original, (id, 0, 0)));
            let panel = |app: &mut Viewer, events| {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 1000.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            overlay(
                                &mut app.content,
                                editing::Mode::Edit,
                                &app.tabs[0],
                                ui,
                                0,
                                Rect::from_min_size(pos2(20., 20.), vec2(595., 842.)),
                                1.,
                            );
                        });
                    },
                );
            };
            panel(&mut app, vec![]);
            panel(&mut app, vec![]);
            panel(
                &mut app,
                vec![
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::Text(text.into()),
                ],
            );
            let draft = app.content.existing.as_mut().unwrap();
            assert_eq!(
                draft.text, text,
                "the on-page editor receives text and line breaks"
            );
            if font_size != 18. {
                draft.size = font_size;
                let InlineTarget::Block(block) = &mut draft.target else {
                    panic!()
                };
                for span in &mut block.spans {
                    span.size = font_size;
                }
            }
            // Finish before the next canvas frame, as Done/Save/mode switches do.
            app.content.new_commit = true;
            app.finish_new_text(&ctx);
            while app.content.busy {
                app.content_events(&ctx);
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(
                app.content.existing.is_none(),
                "successful edit must release the editor for {text:?} at {font_size}: {:?}, rect={:?}",
                app.status,
                app.content.existing.as_ref().map(|d| d.rect)
            );
            let updated = &app.tabs[0].session.as_ref().unwrap().annotations[0];
            assert_eq!(updated.kind.text(), Some(text));
            assert!(updated.rect[3] - updated.rect[1] > 27.);
            let new_origin = updated.rotated([updated.rect[0], updated.rect[1]]);
            assert!(
                (new_origin[0] - origin[0]).hypot(new_origin[1] - origin[1]) < 0.001,
                "height growth must not shift the first line"
            );
            assert_eq!(updated.rotation, rotation);
            assert_eq!(updated.flip_x, flip_x);
            // Deleting a line must shrink even when it restores the original words.
            if font_size == 18. {
                let height = updated.rect[3] - updated.rect[1];
                let mut draft = annotation_candidate(
                    updated,
                    (id, app.tabs[0].session.as_ref().unwrap().revision(), 0),
                );
                draft.text = "hi".into();
                draft.fit_transformed_text(&ctx);
                assert!(draft.rect[3] - draft.rect[1] < height);
                // A pure translation reuses the measured height. Editing or
                // resizing after the move must produce a fresh measurement.
                let mut moved = draft.clone();
                for (v, delta) in moved.rect.iter_mut().zip([20., 10., 20., 10.]) {
                    *v += delta;
                }
                let translated = moved.rect;
                moved.fit_transformed_text(&ctx);
                assert_eq!(moved.rect, translated);
                moved.text.push_str("\nnew line");
                moved.fit_transformed_text(&ctx);
                assert!(moved.rect[3] - moved.rect[1] > translated[3] - translated[1]);
                moved.rect[2] += 30.;
                moved.fit_transformed_text(&ctx);
                let InlineTarget::Block(block) = &moved.target else {
                    unreachable!()
                };
                let fit = block.fit.as_ref().unwrap();
                assert_eq!(fit.text, moved.text);
                assert!((fit.width - (moved.rect[2] - moved.rect[0])).abs() < 0.001);
                let a = draft.layer_preview().unwrap();
                let shrunk_origin = a.rotated([a.rect[0], a.rect[1]]);
                assert!((shrunk_origin[0] - origin[0]).hypot(shrunk_origin[1] - origin[1]) < 0.001);
                app.content.existing = Some(draft);
                app.content.new_commit = true;
                app.finish_new_text(&ctx);
                while app.content.busy {
                    app.content_events(&ctx);
                    assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                assert!(app.content.existing.is_none(), "{:?}", app.status);
            }
            app.content
                .place_text(id, 0, [320., 350.], app.tabs[0].pages[0]);
            app.content.new_text = "New text after editing".into();
            app.content.new_commit = true;
            app.finish_new_text(&ctx);
            while app.content.busy {
                app.content_events(&ctx);
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let bytes = app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .snapshot_bytes()
                .unwrap();
            let saved = annotations::load(&lopdf::Document::load_mem(&bytes).unwrap());
            assert!(
                saved
                    .iter()
                    .any(|a| a.kind.text() == Some("New text after editing")),
                "{:?}",
                app.status
            );
            assert!(
                saved
                    .iter()
                    .any(|a| a.kind.text() == Some(if font_size == 18. { "hi" } else { text }))
            );
        }
    }

    #[test]
    fn text_width_resize_follows_baseline_and_keeps_opposite_anchor() {
        use mypdf_milestone0::annotations::{Annotation, Kind};
        for rotation in [0_f32, 27.8, 90., -40.] {
            for flip_x in [false, true] {
                for edge in [0, 1] {
                    let mut a = Annotation::new(
                        0,
                        [100., 120., 300., 180.],
                        Kind::Text {
                            text: "text".into(),
                        },
                        Default::default(),
                    );
                    a.rotation = rotation;
                    a.flip_x = flip_x;
                    let (sin, cos) = rotation.to_radians().sin_cos();
                    let before =
                        a.rotated([if edge == 0 { a.rect[2] } else { a.rect[0] }, a.rect[1]]);
                    let perpendicular = resized_text_width(&a, vec2(-sin, cos) * 90., edge, 595.);
                    assert!((perpendicular[2] - perpendicular[0] - 200.).abs() < 0.001);
                    let result = resized_text_width(
                        &a,
                        vec2(cos, sin) * 40. * if flip_x { -1. } else { 1. },
                        edge,
                        595.,
                    );
                    assert!(
                        (result[2] - result[0] - if edge == 0 { 160. } else { 240. }).abs() < 0.001
                    );
                    assert!((result[3] - result[1] - 60.).abs() < 0.001);
                    a.rect = result;
                    let after =
                        a.rotated([if edge == 0 { a.rect[2] } else { a.rect[0] }, a.rect[1]]);
                    assert!((before[0] - after[0]).hypot(before[1] - after[1]) < 0.001);
                }
            }
        }
    }

    #[test]
    fn text_move_clamps_to_page() {
        let page = PageSize {
            width: 595.,
            height: 842.,
        };
        let rect = [50., 70., 250., 130.];
        assert_eq!(
            moved_text_rect(rect, vec2(-100., -200.), page),
            [0., 0., 200., 60.]
        );
        assert_eq!(
            moved_text_rect(rect, vec2(1000., 2000.), page),
            [395., 782., 595., 842.]
        );
    }

    #[test]
    fn pending_move_undo_commits_then_undoes_and_failure_keeps_previous_history() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = content::add_text(
            &convert::blank(595., 842.).unwrap(),
            1,
            "Move me",
            [50., 70., 300., 100.],
            18.,
            [0.; 3],
        )
        .unwrap();
        app.open_memory(PathBuf::from("Draft undo.pdf"), source.clone(), &ctx);
        let wait = |app: &mut Viewer| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while app.tabs[0].session.is_none() || app.content.busy {
                app.events(&ctx);
                app.content_events(&ctx);
                assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait(&mut app);
        let id = app.tabs[0].id;
        let run = mypdf_milestone0::text_geometry::runs(&source, 1)
            .unwrap()
            .remove(0);
        let original = InlineText {
            key: (id, 0, 0),
            target: InlineTarget::Run(0),
            geometry: run.layout.clone(),
            original: run.text.clone(),
            text: run.text,
            rect: run.rect.unwrap(),
            size: run.size,
            color: run.color,
            font: run.base_font,
            focus: false,
        };
        let mut moved =
            selected_block(vec![original], [50., 70., 350., 170.], app.tabs[0].pages[0]).unwrap();
        moved.text = "Moved words".into();
        moved.rect = moved_text_rect(moved.rect, vec2(45., 90.), app.tabs[0].pages[0]);
        app.content.existing = Some(moved.clone());
        assert!(!app.tabs[0].session.as_ref().unwrap().can_undo());
        assert!(
            app.content.has_pending_text_change(id),
            "toolbar Undo is available for the first unsaved draft"
        );
        assert!(app.content.placement_undo_owns_input(&ctx, id));
        app.action("edit_undo", &ctx);
        assert!(matches!(app.content.after_text, Some(AfterText::Undo(target, 0)) if target == id));
        assert_eq!(&*app.tabs[0].session.as_ref().unwrap().source, &source);
        app.finish_new_text(&ctx);
        wait(&mut app);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        assert_eq!(&*app.tabs[0].session.as_ref().unwrap().source, &source);
        assert!(app.tabs[0].session.as_ref().unwrap().can_redo());
        app.action("edit_redo", &ctx);
        let restored = app.tabs[0].session.as_ref().unwrap().source.clone();
        assert_ne!(&*restored, &source);
        assert_eq!(
            mypdf_milestone0::text_geometry::runs(&restored, 1)
                .unwrap()
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            "Moved words"
        );
        // A stale selected operator causes safe replacement to fail. Undo must
        // retain the draft and the already-committed previous change.
        moved.key.1 = app.tabs[0].session.as_ref().unwrap().revision();
        app.content.existing = Some(moved);
        app.action("undo", &ctx);
        app.finish_new_text(&ctx);
        wait(&mut app);
        assert_eq!(&*app.tabs[0].session.as_ref().unwrap().source, &*restored);
        assert!(app.tabs[0].session.as_ref().unwrap().can_undo());
        assert!(app.content.existing.is_some());
        assert!(app.content.after_text.is_none());
        assert!(app.status.as_ref().is_some_and(|(_, error)| *error));
    }

    #[test]
    fn pending_new_text_toolbar_undo_and_redo_preserve_the_complete_draft() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = convert::blank(595., 842.).unwrap();
        app.open_memory(PathBuf::from("New text undo.pdf"), source.clone(), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let id = app.tabs[0].id;
        app.content
            .place_text(id, 0, [50., 70.], app.tabs[0].pages[0]);
        app.content.new_text = "Added and moved".into();
        assert!(
            !app.content.placement_undo_owns_input(&ctx, id),
            "ordinary typing keeps its field undo"
        );
        app.content.new_rect[3] += 40.;
        assert!(
            !app.content.placement_undo_owns_input(&ctx, id),
            "automatic height growth is not a movement"
        );
        app.content.new_rect[0] += 45.;
        app.content.new_rect[1] += 90.;
        assert!(app.content.placement_undo_owns_input(&ctx, id));
        app.action("undo", &ctx);
        app.finish_new_text(&ctx);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(&*session.source, &source);
        assert!(!session.can_undo() && session.can_redo());
        assert!(!app.content.new_placed && app.content.new_text.is_empty());
        app.action("redo", &ctx);
        let runs =
            mypdf_milestone0::text_geometry::runs(&app.tabs[0].session.as_ref().unwrap().source, 1)
                .unwrap();
        assert_eq!(
            runs.iter().map(|run| run.text.as_str()).collect::<String>(),
            "Added and moved"
        );
        let rect = runs.iter().find_map(|run| run.rect).unwrap();
        assert!(rect[0] > 90. && rect[1] > 150., "{rect:?}");
    }

    #[test]
    fn formatting_only_existing_block_commits_and_undo_restores_original() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = content::add_text(
            &convert::blank(595., 842.).unwrap(),
            1,
            "Plain selected end",
            [50., 70., 400., 100.],
            18.,
            [0.; 3],
        )
        .unwrap();
        app.open_memory(PathBuf::from("Selection.pdf"), source.clone(), &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let run = mypdf_milestone0::text_geometry::runs(&source, 1)
            .unwrap()
            .remove(0);
        let item = InlineText {
            key: (app.tabs[0].id, 0, 0),
            target: InlineTarget::Run(0),
            geometry: run.layout.clone(),
            original: run.text.clone(),
            text: run.text,
            rect: run.rect.unwrap(),
            size: run.size,
            color: run.color,
            font: run.base_font,
            focus: false,
        };
        let mut draft =
            selected_block(vec![item], [50., 70., 450., 170.], app.tabs[0].pages[0]).unwrap();
        let InlineTarget::Block(block) = &mut draft.target else {
            panic!()
        };
        block.selected_chars = Some(6..14);
        formatting::apply(
            &draft.text,
            &mut block.spans,
            &block.selected_chars,
            formatting::Change::Italic(true),
        );
        formatting::apply(
            &draft.text,
            &mut block.spans,
            &block.selected_chars,
            formatting::Change::Color([0.8, 0.1, 0.2]),
        );
        assert!(
            draft.changed(),
            "Formatting without typing is a real document change"
        );
        app.content.existing = Some(draft);
        app.finish_existing_text(&ctx);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let session = app.tabs[0].session.as_mut().unwrap();
        let pdf = session.snapshot_bytes().unwrap();
        let runs = mypdf_milestone0::text_geometry::runs(&pdf, 1).unwrap();
        let selected = runs.iter().find(|r| r.text.contains("selected")).unwrap();
        assert!((selected.color[0] - 0.8).abs() < 0.001);
        assert!(
            selected.base_font.to_lowercase().contains("italic")
                || selected.base_font.to_lowercase().contains("oblique")
        );
        for other in runs
            .iter()
            .filter(|r| r.text.contains("Plain") || r.text.contains("end"))
        {
            assert_eq!(other.color, [0.; 3]);
        }
        session.undo();
        assert_eq!(&*session.source, &source);
        session.redo();
        assert_eq!(session.snapshot_bytes().unwrap(), pdf);
    }

    #[test]
    fn zoomed_text_hit_preserves_the_full_line_and_source_ordinals() {
        let (mut app, ctx, source) = keyboard_fixture();
        let tab = &app.tabs[0];
        let key = (tab.id, tab.session.as_ref().unwrap().revision(), 0);
        let mut left = mypdf_milestone0::text_geometry::runs(&source, 1)
            .unwrap()
            .remove(0);
        let rect = left.rect.unwrap();
        let mut missing = left.clone();
        missing.rect = None;
        let mut right = left.clone();
        let delta = rect[2] - rect[0] + 4.;
        right.rect = Some([rect[0] + delta, rect[1], rect[2] + delta, rect[3]]);
        let layout = right.layout.as_mut().unwrap();
        layout.origin[0] += delta;
        layout.end[0] += delta;
        left.color = [0.7, 0., 0.];
        app.content.inspection = Some(Inspection {
            key,
            guides: Default::default(),
            text: Ok(vec![missing, left, right]),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        // Move the left fragment and its three-point hit margin off screen.
        let page = Rect::from_min_size(pos2(-rect[2] * 2. - 16., 0.), vec2(800., 1000.));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                existing_overlay(&mut app.content, tab, ui, 0, page, 2.);
            });
        });
        let id = |i: usize| egui::Id::new((tab.id, 0_usize, "existing_text", i));
        assert!(ctx.read_response(id(0)).is_none());
        let point = (ctx.read_response(id(1)).unwrap().rect.center() - page.min) / 2.;
        open_text_at(&mut app.content, tab, 0, [point.x, point.y], 2.);
        let selected = app.content.existing.as_ref().unwrap();
        let InlineTarget::Block(block) = &selected.target else {
            panic!()
        };
        let ordinals: Vec<_> = block.selection.runs.iter().map(|(i, _)| *i).collect();
        assert_eq!(ordinals, [1, 2]);
        assert!(!selected.changed());
    }

    #[test]
    fn clicking_a_line_never_includes_neighboring_lines_or_columns() {
        let item = |index, text: &str, rect: [f32; 4], font: &str, color| InlineText {
            key: (1, 0, 0),
            target: InlineTarget::Run(index),
            geometry: Some(document::RunLayout {
                vertical: false,
                actual_text: None,
                text: text.into(),
                origin: [rect[0], rect[3]],
                end: [rect[2], rect[3]],
                direction: [1., 0.],
                space_width: 4.,
            }),
            original: text.into(),
            text: text.into(),
            rect,
            size: 14.,
            color,
            font: font.into(),
            focus: true,
        };
        let candidates = vec![
            item(0, "MICROSOFT", [50., 70., 130., 84.], "Arial-Bold", [0.; 3]),
            item(1, "STORE", [134., 70., 180., 84.], "Arial", [0.8, 0., 0.]),
            item(
                2,
                "Version 8.11",
                [50., 89., 180., 103.],
                "Arial-Bold",
                [0.; 3],
            ),
            item(3, "Other column", [300., 70., 430., 84.], "Arial", [0.; 3]),
            item(
                4,
                "Publish Date: March 17, 2026",
                [50., 108., 280., 122.],
                "Arial-Bold",
                [0.; 3],
            ),
        ];
        let page = PageSize {
            width: 595.,
            height: 842.,
        };
        for i in 0..2 {
            let line = line_at(candidates[i].clone(), &candidates, page);
            assert_eq!(line.text, "MICROSOFT STORE");
            assert!(!line.changed(), "Selecting must not rewrite the source");
            let InlineTarget::Block(block) = line.target else {
                panic!("expected line")
            };
            assert_eq!(block.selection.runs.len(), 2);
            assert_eq!(&line.text[block.spans[1].range.clone()], "STORE");
            assert_eq!(block.spans[1].color, [0.8, 0., 0.]);
            assert_ne!(block.spans[0].font, block.spans[1].font);
        }
        for i in 2..candidates.len() {
            let line = line_at(candidates[i].clone(), &candidates, page);
            assert_eq!(line.text, candidates[i].text);
            let InlineTarget::Block(block) = line.target else {
                panic!("expected line")
            };
            assert_eq!(block.selection.runs.len(), 1);
        }
        let mut rotated = candidates[0].clone();
        rotated.geometry.as_mut().unwrap().direction = [0., 1.];
        assert!(matches!(
            line_at(rotated.clone(), &[rotated], page).target,
            InlineTarget::Run(_)
        ));
    }
    #[test]
    fn area_edit_preserves_baselines_indents_styles_and_neighboring_text() {
        let mut source = convert::blank(595., 842.).unwrap();
        for (text, rect, size, color) in [
            ("MICROSOFT STORE", [50., 50., 480., 40.], 20., [0., 0., 0.]),
            ("Version 8.11", [50., 82., 480., 30.], 12., [0., 0., 0.]),
            (
                "Publish Date: March 17, 2026",
                [50., 102., 480., 30.],
                12.,
                [0., 0., 0.],
            ),
            (
                "Indented paragraph",
                [80., 180., 450., 40.],
                14.,
                [0., 0.2, 0.7],
            ),
            (
                "Unselected footer",
                [50., 760., 480., 40.],
                12.,
                [0., 0., 0.],
            ),
        ] {
            source = content::add_text(&source, 1, text, rect, size, color).unwrap();
        }
        let runs = mypdf_milestone0::text_geometry::runs(&source, 1).unwrap();
        let items: Vec<_> = runs
            .iter()
            .enumerate()
            .filter(|(_, r)| r.text != "Unselected footer")
            .map(|(i, r)| InlineText {
                key: (1, 0, 0),
                target: InlineTarget::Run(i),
                geometry: r.layout.clone(),
                original: r.text.clone(),
                text: r.text.clone(),
                rect: r.rect.unwrap(),
                size: r.size,
                color: r.color,
                font: r.base_font.clone(),
                focus: true,
            })
            .collect();
        let page = PageSize {
            width: 595.,
            height: 842.,
        };
        let mut draft = selected_block(items.clone(), [40., 40., 540., 240.], page).unwrap();
        assert_eq!(
            draft.text,
            "MICROSOFT STORE\nVersion 8.11\nPublish Date: March 17, 2026\nIndented paragraph"
        );
        assert!(!draft.changed());
        let line = line_at(items[0].clone(), &items, page);
        assert_eq!(line.text, "MICROSOFT STORE");
        let InlineTarget::Block(single) = &line.target else {
            panic!()
        };
        assert_eq!(single.selection.runs.len(), 1);
        assert!(
            line.rect[3] < items[1].rect[1],
            "A one-line editor must not cover the next line"
        );
        draft.text = draft.text.replace("MICROSOFT STORE", "MY STORE");
        let InlineTarget::Block(block) = &draft.target else {
            panic!()
        };
        let pdf = text_block::replace(
            &source,
            1,
            &text_block::Replacement {
                selection: block.selection.clone(),
                text: draft.text.clone(),
                rect: [
                    draft.rect[0],
                    draft.rect[1],
                    draft.rect[2] - draft.rect[0],
                    draft.rect[3] - draft.rect[1],
                ],
                size: draft.size,
                color: draft.color,
                format: TextFormat::default(),
                spans: mypdf_milestone0::rich_text::edited(
                    &block.styled_text,
                    &draft.text,
                    &block.spans,
                ),
                layout: mypdf_milestone0::rich_text::edited_layout(
                    &block.styled_text,
                    &draft.text,
                    &block.layout,
                    draft.size * 1.3,
                ),
            },
        )
        .unwrap();
        let after = mypdf_milestone0::text_geometry::runs(&pdf, 1).unwrap();
        for old in runs.iter().filter(|r| r.text != "MICROSOFT STORE") {
            let new = after
                .iter()
                .find(|r| r.text == old.text)
                .unwrap_or_else(|| panic!("missing {}", old.text));
            assert_eq!(new.size, old.size);
            assert_eq!(new.color, old.color);
            let a = old.layout.as_ref().unwrap().origin;
            let b = new.layout.as_ref().unwrap().origin;
            assert!(
                (a[0] - b[0]).abs() < 0.1 && (a[1] - b[1]).abs() < 0.1,
                "{}: {a:?} vs {b:?}",
                old.text
            );
        }
        // Editing a clicked line leaves all other PDF operators and layout alone.
        let pdf = text_block::replace(
            &source,
            1,
            &text_block::Replacement {
                selection: single.selection.clone(),
                text: "TITLE".into(),
                rect: [
                    line.rect[0],
                    line.rect[1],
                    line.rect[2] - line.rect[0],
                    line.rect[3] - line.rect[1],
                ],
                size: line.size,
                color: line.color,
                format: TextFormat::default(),
                spans: mypdf_milestone0::rich_text::edited(&line.text, "TITLE", &single.spans),
                layout: single.layout.clone(),
            },
        )
        .unwrap();
        let after = mypdf_milestone0::text_geometry::runs(&pdf, 1).unwrap();
        for old in runs.iter().skip(1) {
            let new = after.iter().find(|r| r.text == old.text).unwrap();
            assert_eq!(new.rect, old.rect);
            assert_eq!(new.base_font, old.base_font);
        }
    }

    #[test]
    fn mixed_size_area_rows_follow_baselines_and_multiline_notes_keep_breaks() {
        let item = |index, text: &str, rect: [f32; 4], baseline, size| InlineText {
            key: (1, 0, 0),
            target: InlineTarget::Run(index),
            geometry: Some(document::RunLayout {
                vertical: false,
                actual_text: None,
                text: text.into(),
                origin: [rect[0], baseline],
                end: [rect[2], baseline],
                direction: [1., 0.],
                space_width: 4.,
            }),
            original: text.into(),
            text: text.into(),
            rect,
            size,
            color: [0.; 3],
            font: "Arial".into(),
            focus: true,
        };
        let page = PageSize {
            width: 595.,
            height: 842.,
        };
        let items = vec![
            item(0, "Earlier", [50., 90., 100., 102.], 100., 12.),
            item(1, "Large", [50., 80., 140., 125.], 120., 40.),
            item(2, "small", [144., 110., 180., 122.], 120., 12.),
        ];
        let draft = selected_block(items, [40., 70., 300., 160.], page).unwrap();
        assert_eq!(draft.text, "Earlier\nLarge small");
        let InlineTarget::Block(block) = draft.target else {
            panic!()
        };
        assert_eq!(block.layout.len(), 2);
        assert!((block.layout[1].baseline - block.layout[0].baseline - 20.).abs() < 0.01);
        let mut note = item(0, "First\nSecond", [50., 70., 300., 150.], 90., 16.);
        note.target = InlineTarget::Annotation("note".into());
        note.geometry = None;
        let draft = selected_block(vec![note], [40., 60., 320., 170.], page).unwrap();
        assert_eq!(draft.text, "First\nSecond");
        assert!(!draft.changed());
        let InlineTarget::Block(block) = draft.target else {
            panic!()
        };
        assert!(block.layout.is_empty());
        assert!(!block.preserve_layout);
    }

    #[test]
    fn rectangular_selection_types_reflows_cancels_and_saves_in_place() {
        use eframe::App;
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = content::add_text(
            &convert::blank(595., 842.).unwrap(),
            1,
            "First line\nSecond line",
            [50., 70., 400., 100.],
            18.,
            [0.; 3],
        )
        .unwrap();
        app.open_memory(PathBuf::from("Rectangle.pdf"), source.clone(), &ctx);
        app.editor.mode = editing::Mode::Edit;
        app.content.area_mode = true;
        let frame = |app: &mut Viewer, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 820.))),
                    max_texture_side: Some(8192),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        let wait =
            |app: &mut Viewer| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                for _ in 0..3 {
                    frame(app, vec![]);
                }
                while app.content.loading
                    || app.content.busy
                    || !app.content.inspection.as_ref().is_some_and(|i| {
                        i.key.1 == app.tabs[0].session.as_ref().unwrap().revision()
                    })
                {
                    assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                    frame(app, vec![]);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                for _ in 0..3 {
                    frame(app, vec![]);
                }
            };
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let drag = |app: &mut Viewer, start, end| {
            frame(
                app,
                vec![
                    egui::Event::PointerMoved(start),
                    egui::Event::PointerButton {
                        pos: start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            frame(app, vec![egui::Event::PointerMoved(end)]);
            frame(
                app,
                vec![
                    egui::Event::PointerMoved(end),
                    egui::Event::PointerButton {
                        pos: end,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            for _ in 0..3 {
                frame(app, vec![]);
            }
        };
        wait(&mut app);
        let id = app.tabs[0].id;
        let page = ctx
            .read_response(egui::Id::new((id, 0_usize, "text_page_background")))
            .unwrap()
            .rect;
        let scale = page.width() / 595.;
        let start = page.min + vec2(40., 60.) * scale;
        let end = page.min + vec2(420., 160.) * scale;
        drag(&mut app, start, end);
        let draft = app
            .content
            .existing
            .as_ref()
            .expect("drag opens the editor");
        assert!(matches!(&draft.target,InlineTarget::Block(b) if b.selection.runs.len()==2));
        assert_eq!(draft.text, "First line\nSecond line");
        assert!(ctx.memory(|m| m.has_focus(egui::Id::new((id, 0_usize, "inline_existing_text")))));
        frame(
            &mut app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text("Cancel this block".into()),
            ],
        );
        // Explicit Cancel discards the draft; Escape now applies and deselects.
        app.content.context.cancel_text = true;
        app.context_commands(&ctx);
        frame(&mut app, vec![]);
        assert!(app.content.existing.is_none());
        assert_eq!(&*app.tabs[0].session.as_ref().unwrap().source, &source);
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        drag(&mut app, start, end);
        frame(
            &mut app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text(
                    "One edited block in İstanbul\nA second paragraph\nThird line".into(),
                ),
            ],
        );
        let handle = ctx
            .read_response(egui::Id::new((id, 0_usize, "resize_existing_block")).with(1_usize))
            .unwrap()
            .rect
            .center();
        let draft = app.content.existing.as_ref().unwrap();
        let old = draft.rect;
        let InlineTarget::Block(block) = &draft.target else {
            panic!()
        };
        let styles = block.spans.clone();
        drag(&mut app, handle, handle + vec2(45., 35.));
        let resized = app.content.existing.as_ref().unwrap();
        assert!(resized.rect[2] > old[2]);
        let InlineTarget::Block(block) = &resized.target else {
            panic!()
        };
        assert_eq!(block.spans, styles, "resizing changed the text style");
        frame(
            &mut app,
            vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
        );
        wait(&mut app);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let session = app.tabs[0].session.as_ref().unwrap();
        let out = tempfile::tempdir().unwrap();
        let path = out.path().join("block.pdf");
        let bytes = session.snapshot_bytes().unwrap();
        mypdf_milestone0::write_new(&path, &bytes).unwrap();
        let saved = std::fs::read(path).unwrap();
        let text =
            String::from_utf8(convert::export_text(&saved, &[0], Format::Text).unwrap()).unwrap();
        assert!(
            text.contains("One edited block in İstanbul") && text.contains("Third line"),
            "{text}"
        );
        assert!(!text.contains("First line") && !text.contains("Second line"));
        app.editor_undo(false);
        assert_eq!(&*app.tabs[0].session.as_ref().unwrap().source, &source);
    }
    #[test]
    fn dragging_empty_space_selects_an_area_and_outside_clicks_close_it_untouched() {
        use eframe::App;
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = content::add_text(
            &convert::blank(595., 842.).unwrap(),
            1,
            "First line\nSecond line",
            [50., 70., 400., 100.],
            18.,
            [0.; 3],
        )
        .unwrap();
        app.open_memory(PathBuf::from("Area.pdf"), source.clone(), &ctx);
        app.editor.mode = editing::Mode::Edit;
        assert!(!app.content.area_mode, "no Select area tool needed");
        let run = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 820.))),
                    max_texture_side: Some(8192),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            )
        };
        let frame = |app: &mut Viewer, events| {
            let _ = run(app, events);
        };
        let wait =
            |app: &mut Viewer| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                for _ in 0..3 {
                    frame(app, vec![]);
                }
                while app.content.loading
                    || app.content.busy
                    || !app.content.inspection.as_ref().is_some_and(|i| {
                        i.key.1 == app.tabs[0].session.as_ref().unwrap().revision()
                    })
                {
                    assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
                    frame(app, vec![]);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                for _ in 0..3 {
                    frame(app, vec![]);
                }
            };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let drag = |app: &mut Viewer, start, end| {
            frame(
                app,
                vec![egui::Event::PointerMoved(start), button(start, true)],
            );
            frame(app, vec![egui::Event::PointerMoved(end)]);
            frame(
                app,
                vec![egui::Event::PointerMoved(end), button(end, false)],
            );
            for _ in 0..3 {
                frame(app, vec![]);
            }
        };
        let click = |app: &mut Viewer, at| {
            frame(app, vec![egui::Event::PointerMoved(at), button(at, true)]);
            frame(app, vec![button(at, false)]);
            for _ in 0..3 {
                frame(app, vec![]);
            }
        };
        wait(&mut app);
        // The outside click must be inside the viewport when the sidebar is hidden.
        app.tabs[0].zoom = super::Zoom::Page;
        wait(&mut app);
        let id = app.tabs[0].id;
        let page = ctx
            .read_response(egui::Id::new((id, 0_usize, "text_page_background")))
            .unwrap()
            .rect;
        let scale = page.width() / 595.;
        let start = page.min + vec2(40., 60.) * scale;
        let end = page.min + vec2(420., 160.) * scale;
        drag(&mut app, start, end);
        let block = app
            .content
            .existing
            .as_ref()
            .expect("dragging opens a block");
        assert!(matches!(&block.target, InlineTarget::Block(b) if b.selection.runs.len() == 2));
        let area = Rect::from_min_max(
            page.min + vec2(block.rect[0], block.rect[1]) * scale,
            page.min + vec2(block.rect[2], block.rect[3]) * scale,
        );

        let original_rect = block.rect;
        // Only the replaced words are masked; lines, boxes and images around them stay.
        fn white_rects(shape: &egui::Shape, out: &mut Vec<Rect>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| white_rects(s, out)),
                egui::Shape::Rect(r) if r.fill == Color32::WHITE => out.push(r.rect),
                _ => {}
            }
        }
        let mut masks = vec![];
        for clipped in run(&mut app, vec![]).shapes {
            white_rects(&clipped.shape, &mut masks);
        }
        // The page's own paper is white, too.
        masks.retain(|m| !m.contains_rect(page.shrink(1.)));
        assert!(
            !masks
                .iter()
                .any(|m| m.intersect(area).area() > area.area() * 0.6),
            "the block area is not painted over: {masks:?} vs {area:?}"
        );

        // The area editor must keep the pointer even if the release arrives
        // outside its last painted bounds. A real outside click still applies it.
        let at = area.center();
        let moved = at + vec2(15., 110.);
        for (index, events) in [
            vec![egui::Event::PointerMoved(at), button(at, true)],
            vec![egui::Event::PointerMoved(moved)],
            vec![button(moved, false)],
            vec![button(moved, true)],
            vec![button(at, false)],
            vec![
                button(at, true),
                egui::Event::PointerMoved(moved),
                button(moved, false),
            ],
            vec![button(moved, true), button(at, false)],
        ]
        .into_iter()
        .enumerate()
        {
            frame(&mut app, events);
            assert!(
                !app.content.busy && app.content.existing.is_some(),
                "event {index} unexpectedly ended the drag: {:?}",
                app.status
            );
            assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), 0);
            let current = app.content.existing.as_ref().unwrap().rect;
            let expected = if matches!(index, 1..=3 | 5) {
                moved - at
            } else {
                egui::Vec2::ZERO
            };
            let actual = vec2(current[0] - original_rect[0], current[1] - original_rect[1]) * scale;
            assert!(
                (actual - expected).length() < 0.01,
                "event {index}: {actual:?}"
            );
        }
        let returned = app.content.existing.as_ref().unwrap();
        assert!(
            returned
                .rect
                .iter()
                .zip(original_rect)
                .all(|(a, b)| (a - b).abs() < 0.001)
        );
        assert!(
            !returned.changed(),
            "returning to the origin should leave the PDF untouched"
        );

        // A click on the gray surround or on empty page space closes an untouched block.
        click(
            &mut app,
            page.min + vec2(-super::reading::GUTTER / 2., 300.),
        );
        assert!(app.content.existing.is_none());
        assert!(
            app.content.table_selection.is_none(),
            "surround click clears the area outline"
        );
        drag(&mut app, start, end);
        assert!(app.content.existing.is_some());
        click(&mut app, page.min + vec2(300., 420.) * scale);
        wait(&mut app);
        assert!(app.content.existing.is_none());
        assert!(
            app.content.table_selection.is_none(),
            "page click clears the area outline"
        );
        assert_eq!(
            &*app.tabs[0].session.as_ref().unwrap().source,
            &source,
            "nothing rewritten"
        );

        // Typed changes are kept when clicking outside.
        drag(&mut app, start, end);
        frame(
            &mut app,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Text("Rewritten block".into()),
            ],
        );
        click(&mut app, page.min + vec2(300., 420.) * scale);
        wait(&mut app);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        assert!(
            app.content.table_selection.is_none(),
            "committed edits leave no area outline"
        );
        let bytes = app.tabs[0]
            .session
            .as_ref()
            .unwrap()
            .snapshot_bytes()
            .unwrap();
        let text =
            String::from_utf8(convert::export_text(&bytes, &[0], Format::Text).unwrap()).unwrap();
        assert!(
            text.contains("Rewritten block") && !text.contains("First line"),
            "{text}"
        );
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        drag(
            &mut app,
            page.min + vec2(250., 300.) * scale,
            page.min + vec2(400., 360.) * scale,
        );
        assert!(app.content.existing.is_none());
        assert!(
            app.content.table_selection.is_some(),
            "empty area still has a selectable boundary"
        );
        click(&mut app, page.min + vec2(300., 500.) * scale);
        assert!(
            app.content.table_selection.is_none(),
            "empty selection also deselects on outside click"
        );
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
    }
    #[test]
    fn existing_text_edits_preserve_annotations_and_cancel_safely() {
        use eframe::App;
        use mypdf_milestone0::annotations::{Annotation, Kind, Style};
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = convert::blank(595., 842.).unwrap();
        let source = content::add_text(
            &source,
            1,
            "Repeated",
            [50., 70., 200., 60.],
            18.,
            [0., 0., 0.],
        )
        .unwrap();
        let source = content::add_text(
            &source,
            1,
            "Repeated",
            [50., 150., 200., 60.],
            18.,
            [0., 0., 0.],
        )
        .unwrap();
        app.open_memory(PathBuf::from("Inline.pdf"), source, &ctx);
        app.editor.mode = editing::Mode::Edit;
        let frame = |app: &mut Viewer, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 820.))),
                    max_texture_side: Some(8192),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        let wait = |app: &mut Viewer, ready: fn(&Viewer) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            for _ in 0..3 {
                frame(app, vec![]);
            }
            // Inspection can finish before the replacement document loads
            // or the previous text overlay hands off to its new raster.
            while !ready(app)
                || app.content.loading
                || app.fresh_inspection().is_none()
                || !app.tabs[0].session.as_ref().is_some_and(|s| s.editable)
                || app.content.text_drop.is_some()
            {
                assert!(
                    std::time::Instant::now() < end,
                    "inline test timed out: {:?}",
                    app.status
                );
                frame(app, vec![]);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            for _ in 0..3 {
                frame(app, vec![]);
            }
        };
        let click = |app: &mut Viewer, p| {
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        egui::Event::PointerMoved(p),
                        egui::Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        let key = |k, modifiers| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        wait(&mut app, |a| {
            a.content.inspection.is_some() && !a.content.loading
        });
        let a = Annotation::new(
            0,
            [50., 240., 320., 300.],
            Kind::Text {
                text: "Your text".into(),
            },
            Style::default(),
        );
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![a])
            .unwrap();
        wait(&mut app, |a| {
            a.content
                .inspection
                .as_ref()
                .is_some_and(|i| i.key.1 == a.tabs[0].session.as_ref().unwrap().revision())
        });
        let id = app.tabs[0].id;
        app.content.add_target = Some((id, 0));
        let r = ctx
            .read_response(egui::Id::new((id, 0_usize, "existing_text", 1_usize)))
            .unwrap()
            .rect;
        click(&mut app, r.center());
        frame(
            &mut app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text("İstanbul!".into()),
            ],
        );
        assert_eq!(app.content.existing.as_ref().unwrap().text, "İstanbul!");
        assert!(ctx.memory(|m| m.has_focus(egui::Id::new((id, 0_usize, "inline_existing_text")))));
        frame(
            &mut app,
            vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
        );
        wait(&mut app, |a| {
            a.content.existing.is_none() && !a.content.loading && !a.content.busy
        });
        let runs: Vec<_> = document::text_runs(&app.tabs[0].session.as_ref().unwrap().source, 1)
            .unwrap()
            .into_iter()
            .filter(|r| !r.text.is_empty())
            .collect();
        assert_eq!(
            runs.iter().filter(|r| r.text == "Repeated").count(),
            1,
            "Only the clicked occurrence is replaced"
        );
        assert_eq!(runs[0].text, "Repeated");
        assert_eq!(
            runs.iter()
                .skip(1)
                .map(|r| r.text.as_str())
                .collect::<String>(),
            "İstanbul!"
        );
        assert!(
            context::candidates(&app.content, &app.tabs[0], 0)
                .iter()
                .all(|draft| !matches!(draft.target, InlineTarget::Annotation(_))),
            "annotation text must not become an Edit candidate"
        );
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().annotations[0]
                .kind
                .text(),
            Some("Your text")
        );
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let r = ctx
            .read_response(egui::Id::new((id, 0_usize, "existing_text", 0_usize)))
            .unwrap()
            .rect;
        click(&mut app, r.center());
        frame(
            &mut app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text("Cancel me".into()),
                key(egui::Key::Escape, egui::Modifiers::NONE),
            ],
        );
        assert!(app.content.existing.is_none());
        assert_eq!(app.tabs[0].session.as_ref().unwrap().revision(), revision);
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let r = ctx
            .read_response(egui::Id::new((id, 0_usize, "existing_text", 0_usize)))
            .unwrap()
            .rect;
        click(&mut app, r.center());
        frame(
            &mut app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text("First expanded text".into()),
            ],
        );
        assert!(
            app.content
                .existing
                .as_ref()
                .is_some_and(|e| matches!(&e.target, InlineTarget::Block(b) if b.selection.runs.len()==1 && b.selection.runs[0].0==0)),
            "wrong target: {:?} at {:?}",
            app.content.existing.as_ref().map(|e| (&e.target, &e.text)),
            r
        );
        let second = ctx
            .read_response(egui::Id::new((id, 0_usize, "existing_text", 1_usize)))
            .unwrap()
            .rect;
        click(&mut app, second.center());
        wait(&mut app, |a| {
            !a.content.busy && a.content.existing.is_none()
        });
        assert!(
            !app.content.new_placed,
            "finishing must not create another text box"
        );
        click(&mut app, second.center());
        assert!(
            app.content
                .existing
                .as_ref()
                .is_some_and(|e| e.original == "İstanbul!")
        );
        frame(
            &mut app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text("İstanbul!".into()),
            ],
        );
        // Closing must commit or finish the on-page editor before asking about the PDF.
        app.request_close(Some(id), &ctx);
        wait(&mut app, |a| a.close_intent.is_some());
        assert!(app.content.existing.is_none());
        app.close_intent = None;
        let bytes = app.tabs[0]
            .session
            .as_ref()
            .unwrap()
            .snapshot_bytes()
            .unwrap();
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        assert!(doc.extract_text(&[1]).unwrap().contains("İstanbul!"));
        assert!(
            matches!(&mypdf_milestone0::annotations::load(&doc)[0].kind,Kind::Text{text} if text=="Your text")
        );
    }

    #[test]
    fn typing_on_page_and_command_return_commit_selectable_text() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.content.add_target = Some((app.tabs[0].id, 0));
        let run = |app: &mut Viewer, events| {
            // This focused overlay harness supplies the inspection normally loaded by Viewer.
            let session = app.tabs[0].session.as_ref().unwrap();
            let key = (app.tabs[0].id, session.revision(), 0);
            app.content.inspection = Some(Inspection {
                key,
                text: Ok(mypdf_milestone0::text_geometry::runs(&session.source, 1).unwrap()),
                images: Ok(vec![]),
                fields: Ok(vec![]),
                designed: Ok(vec![]),
                guides: Default::default(),
            });
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 1000.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        overlay(
                            &mut app.content,
                            editing::Mode::Edit,
                            &app.tabs[0],
                            ui,
                            0,
                            Rect::from_min_size(pos2(20., 20.), vec2(595., 842.)),
                            1.,
                        )
                    });
                },
            );
        };
        run(&mut app, vec![]);
        for pressed in [true, false] {
            run(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos2(120., 150.)),
                    egui::Event::PointerButton {
                        pos: pos2(120., 150.),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(app.content.new_placed);
        run(&mut app, vec![]); // Give the newly created editor its keyboard focus.
        run(
            &mut app,
            vec![egui::Event::Text("Written on the page".into())],
        );
        assert_eq!(app.content.new_text, "Written on the page");
        run(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
        );
        assert!(app.content.new_commit);
        app.finish_new_text(&ctx);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.content.new_placed);
        assert!(app.content.new_text.is_empty());
        let session = app.tabs[0].session.as_ref().unwrap();
        assert!(
            lopdf::Document::load_mem(&session.source)
                .unwrap()
                .extract_text(&[1])
                .unwrap()
                .contains("Written on the page")
        );
        assert_eq!(session.revision(), 1);
        for pressed in [true, false] {
            run(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos2(100., 400.)),
                    egui::Event::PointerButton {
                        pos: pos2(100., 400.),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        run(&mut app, vec![]);
        run(&mut app, vec![egui::Event::Text("Second block".into())]);
        for pressed in [true, false] {
            run(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos2(100., 620.)),
                    egui::Event::PointerButton {
                        pos: pos2(100., 620.),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(app.content.new_commit);
        app.finish_new_text(&ctx);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.content.new_placed && app.content.new_text.is_empty());
        for _ in 0..2 {
            run(&mut app, vec![]);
        }
        for pressed in [true, false] {
            run(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos2(100., 620.)),
                    egui::Event::PointerButton {
                        pos: pos2(100., 620.),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(
            app.content.new_placed,
            "a separate second click creates the next text box"
        );
        assert_eq!(
            app.content.new_rect[1] + app.content.new_size * 1.3 / 2.,
            600.
        );
        assert!(
            lopdf::Document::load_mem(&app.tabs[0].session.as_ref().unwrap().source)
                .unwrap()
                .extract_text(&[1])
                .unwrap()
                .contains("Second block")
        );
    }

    #[test]
    fn pending_text_is_committed_before_close_and_invalid_text_stays_open() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.content.add_target = Some((app.tabs[0].id, 0));
        app.content.new_text = "Keep this text".into();
        app.content.new_placed = true;
        app.request_close(None, &ctx);
        assert!(!app.exit_approved && app.close_intent.is_none() && app.content.busy);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(app.close_intent, Some(None));
        assert!(!app.exit_approved);
        assert!(
            lopdf::Document::load_mem(&app.tabs[0].session.as_ref().unwrap().source)
                .unwrap()
                .extract_text(&[1])
                .unwrap()
                .contains("Keep this text")
        );
        app.close_intent = None;
        app.content.new_text = "CannotDiscardThisOversizedWord".into();
        app.content.new_rect = [20., 20., 10., 20.];
        app.content.new_size = 72.;
        app.content.new_placed = true;
        app.request_close(None, &ctx);
        while app.content.busy {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.close_intent.is_none() && !app.exit_approved);
        assert_eq!(app.content.new_text, "CannotDiscardThisOversizedWord");
        assert!(app.content.after_text.is_none());
    }

    #[test]
    fn new_text_canvas_drag_and_resize_update_the_pdf_block() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.new_blank(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.tabs[0].pages.is_empty() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.content.add_target = Some((app.tabs[0].id, 0));
        app.content.new_rect = [40., 60., 200., 80.];
        app.content.new_text = "Document text".into();
        app.content.new_placed = true;
        let run = |app: &mut Viewer, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 1000.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        overlay(
                            &mut app.content,
                            editing::Mode::Edit,
                            &app.tabs[0],
                            ui,
                            0,
                            Rect::from_min_size(pos2(20., 20.), vec2(595., 842.)),
                            1.,
                        )
                    });
                },
            );
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![]);
        run(&mut app, vec![]);
        run(&mut app, vec![]);
        let height = app.content.new_rect[3];
        assert!(height < 80., "unused vertical space is removed");
        let font = (app.content.new_size, app.content.new_spans.clone());
        let handle_id = egui::Id::new((app.tabs[0].id, 0_usize, "resize_text_block")).with(1_usize);
        let handle = ctx.read_response(handle_id).unwrap().rect.center();
        run(&mut app, vec![egui::Event::PointerMoved(handle)]);
        run(&mut app, vec![button(handle, true)]);
        // A large vertical component must neither move the box nor change its height.
        run(
            &mut app,
            vec![egui::Event::PointerMoved(handle + vec2(20., 60.))],
        );
        assert_eq!(app.content.new_rect, [40., 60., 220., height]);
        run(
            &mut app,
            vec![egui::Event::PointerMoved(handle + vec2(40., 90.))],
        );
        run(&mut app, vec![button(handle + vec2(40., 90.), false)]);
        assert_eq!(app.content.new_rect, [40., 60., 240., height]);
        assert_eq!((app.content.new_size, app.content.new_spans.clone()), font);
        let inside = pos2(150., 80. + height / 2.);
        run(&mut app, vec![egui::Event::PointerMoved(inside)]);
        run(&mut app, vec![button(inside, true)]);
        run(
            &mut app,
            vec![egui::Event::PointerMoved(inside + vec2(13., 17.))],
        );
        assert_eq!(app.content.new_rect, [53., 77., 240., height]);
        run(
            &mut app,
            vec![egui::Event::PointerMoved(inside + vec2(35., 45.))],
        );
        run(&mut app, vec![button(inside + vec2(35., 45.), false)]);
        assert_eq!(app.content.new_rect, [75., 105., 240., height]);
        assert_eq!(app.content.new_text, "Document text");
        app.content.new_text = "Document text\nSecond line\nThird line".into();
        run(&mut app, vec![]);
        assert!(app.content.new_rect[3] > height * 2.);
        app.content.new_text = "Document text".into();
        run(&mut app, vec![]);
        assert_eq!(
            app.content.new_rect,
            [75., 105., 240., height],
            "deleting lines shrinks the box without moving it"
        );
    }

    #[test]
    fn overflow_fit_button_is_optional_and_done_commits_only_the_current_page() {
        use super::super::tests::{click_event, test_button_center};
        use mypdf_milestone0::{annotations::Session, pages};
        let (mut app, ctx, source) = keyboard_fixture();
        let pdf = pages::apply(
            &source,
            &pages::Operation::InsertPdf {
                at: 1,
                bytes: source.clone(),
            },
        )
        .unwrap();
        app.tabs[0].session = Some(Session::new(pdf.clone().into(), vec![], true));
        app.tabs[0].pages = vec![app.tabs[0].pages[0]; 2];
        app.content.add_target = Some((app.tabs[0].id, 0));
        app.content.new_placed = true;
        app.content.new_text = "First line\nLast line".into();
        app.content.new_size = 20.;
        app.content.new_rect = [40., 468., 180., 32.];
        ctx.enable_accesskit();
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.new_text_panel(ctx),
            )
        };
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
        let fit = test_button_center(&out, "Fit font");
        assert_eq!(app.content.new_size, 20.);
        assert_eq!(
            app.content.text_warning(&app.tabs[0]),
            Some(overflow::Warning::Page)
        );
        app.editor.mode = editing::Mode::Read;
        app.inspector = false;
        app.tabs[0].jump = None;
        app.request_close(None, &ctx);
        assert!(!app.content.busy && app.content.new_placed);
        assert_eq!(app.content.new_text, "First line\nLast line");
        assert!(app.editor.mode == editing::Mode::Edit && app.inspector);
        assert!(app.content.after_text.is_none() && app.close_intent.is_none());
        assert!(app.tabs[0].jump.is_none());
        for down in [true, false] {
            frame(&mut app, click_event(fit, down));
        }
        let out = frame(&mut app, vec![]);
        assert!(
            (12.2..=12.3).contains(&app.content.new_size),
            "{}",
            app.content.new_size
        );
        assert!(app.content.text_warning(&app.tabs[0]).is_none());
        assert_eq!(app.content.text_defaults().size, 20.);
        assert_eq!(app.tabs[0].session.as_ref().unwrap().source.as_ref(), pdf);
        let done = test_button_center(&out, "Done");
        for down in [true, false] {
            frame(&mut app, click_event(done, down));
        }
        app.finish_new_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(!app.content.new_placed, "{:?}", app.status);
        assert!(app.close_intent.is_none() && !app.exit_approved);
        assert_eq!(app.content.new_size, 20.);
        let session = app.tabs[0].session.as_mut().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("recovery");
        let path = dir.path().join("fitted.pdf");
        let bytes = session.snapshot_bytes().unwrap();
        mypdf_milestone0::recovery::Store::new(&root)
            .unwrap()
            .write(1, path.clone(), session.revision(), 0, &bytes)
            .unwrap();
        let mut reopened = mypdf_milestone0::recovery::Store::new(&root).unwrap();
        let (entries, warnings) = reopened.scan().unwrap();
        assert_eq!(entries.len(), 1);
        assert!(warnings.is_empty());
        assert_eq!(reopened.read(&entries[0]).unwrap(), bytes);
        mypdf_milestone0::write_new(&path, &bytes).unwrap();
        let saved = lopdf::Document::load(&path).unwrap();
        let first = saved.extract_text(&[1]).unwrap();
        assert!(
            first.contains("First line")
                && first.contains("Last line")
                && first.contains("Original words"),
            "{first}"
        );
        assert_eq!(saved.get_pages().len(), 2);
        let original = lopdf::Document::load_mem(&pdf).unwrap();
        assert_eq!(
            saved.get_page_content(saved.get_pages()[&2]),
            original.get_page_content(original.get_pages()[&2])
        );
        session.undo();
        assert_eq!(session.source.as_ref(), pdf);
    }

    #[test]
    fn overflow_existing_text_resize_preserves_styles_and_ignores_its_source() {
        let (mut app, ctx, source) = keyboard_fixture();
        let run = keyboard_run(&app, &source);
        let mut draft = line_at(run, &[], app.tabs[0].pages[0]);
        let InlineTarget::Block(b) = &mut draft.target else {
            panic!()
        };
        let mut second = b.spans[0].clone();
        b.spans[0].range.end = 9;
        second.range.start = 9;
        second.size = 12.;
        second.color = [0., 0., 0.8];
        b.spans.push(second);
        let spans = b.spans.clone();
        app.content.inspection = Some(Inspection {
            key: draft.key,
            guides: Default::default(),
            text: Ok(mypdf_milestone0::text_geometry::runs(&source, 1).unwrap()),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        let top = draft.rect[1];
        draft.rect[2] = draft.rect[0] + 210.;
        app.content.existing = Some(draft);
        assert_eq!(app.content.text_warning(&app.tabs[0]), None);
        app.content
            .inspection
            .as_mut()
            .unwrap()
            .guides
            .segments
            .push([20., top + 28., 360., top + 28.]);
        let draft = app.content.existing.as_mut().unwrap();
        draft.rect[2] = draft.rect[0] + 75.;
        assert_eq!(
            app.content.text_warning(&app.tabs[0]),
            Some(overflow::Warning::Border)
        );
        let draft = app.content.existing.as_ref().unwrap();
        let InlineTarget::Block(b) = &draft.target else {
            panic!()
        };
        assert_eq!(b.spans, spans);
        assert!(app.content.fit_font(&app.tabs[0]));
        assert_eq!(app.content.text_warning(&app.tabs[0]), None);
        let draft = app.content.existing.as_ref().unwrap();
        let InlineTarget::Block(b) = &draft.target else {
            panic!()
        };
        assert_eq!(b.spans[1].color, spans[1].color);
        assert!(b.spans[0].size < spans[0].size);
        assert!((b.spans[1].size / b.spans[0].size - 0.75).abs() < 0.001);
        assert_eq!(draft.rect[1], top);
        app.content.new_commit = true;
        app.finish_new_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let doc = lopdf::Document::load_mem(&app.tabs[0].session.as_ref().unwrap().source).unwrap();
        let text = doc.extract_text(&[1]).unwrap();
        assert!(
            text.contains("Original") && text.contains("words"),
            "{text}"
        );
    }

    #[test]
    fn overflow_follows_text_ink_and_ignores_backgrounds_and_stale_inspections() {
        use form_design::{FieldType, Properties};
        use overflow::Warning;
        let (mut app, _ctx, source) = keyboard_fixture();
        let tab = &app.tabs[0];
        let state = &mut app.content;
        let (form, _) = form_design::add(
            &source,
            0,
            [30., 290., 140., 330.],
            FieldType::Text,
            &Properties::new(FieldType::Text, "Comment"),
        )
        .unwrap();
        let image = |rect| content::ImageObject {
            index: 0,
            name: "Picture".into(),
            pixels: [100, 100],
            rect,
            matrix: [100., 0., 0., 100., 0., 0.],
        };
        state.add_target = Some((tab.id, 0));
        state.new_placed = true;
        state.new_text = "Short".into();
        state.new_size = 14.;
        state.new_rect = [40., 60., 300., 20.];
        assert_eq!(state.text_warning(tab), None);
        let key = (tab.id, tab.session.as_ref().unwrap().revision(), 0);
        state.inspection = Some(Inspection {
            key,
            guides: Default::default(),
            text: Ok(mypdf_milestone0::text_geometry::runs(&source, 1).unwrap()),
            images: Ok(vec![
                image([0., 0., 400., 500.]),
                image([280., 150., 360., 230.]),
            ]),
            fields: Ok(forms::fields(&form).unwrap()),
            designed: Ok(vec![]),
        });
        assert_eq!(state.text_warning(tab), Some(Warning::Text));
        state.new_rect[1] = 170.;
        assert_eq!(
            state.text_warning(tab),
            None,
            "unused width in a second column"
        );
        state.new_alignment = Alignment::Right;
        assert_eq!(state.text_warning(tab), Some(Warning::Image));
        state.new_alignment = Alignment::Left;
        state.new_rect[1] = 300.;
        assert_eq!(state.text_warning(tab), Some(Warning::Field));
        state.inspection.as_mut().unwrap().key.1 += 1;
        assert_eq!(state.text_warning(tab), None);
    }

    #[test]
    fn overflow_handles_wide_glyphs_and_keeps_an_impossible_draft_intact() {
        use overflow::Warning;
        let (mut app, _ctx, _) = keyboard_fixture();
        let tab = &app.tabs[0];
        let state = &mut app.content;
        state.add_target = Some((tab.id, 0));
        state.new_placed = true;
        state.new_size = 72.;
        state.new_text = "W".into();
        state.new_rect = [40., 100., 10., 95.];
        assert_eq!(state.text_warning(tab), Some(Warning::Character));
        assert!(state.fit_font(tab));
        assert_eq!(state.text_warning(tab), None);
        assert!((4.0..72.0).contains(&state.new_size));
        assert_eq!(state.next_text_size(), 72.);
        state.new_rect[1] = 499.;
        let before = (
            state.new_text.clone(),
            state.new_size,
            state.new_spans.clone(),
            state.new_rect,
        );
        assert_eq!(state.text_warning(tab), Some(Warning::Page));
        assert!(!state.fit_font(tab));
        assert_eq!(
            (
                state.new_text.clone(),
                state.new_size,
                state.new_spans.clone(),
                state.new_rect
            ),
            before
        );
        state.new_size = 18.;
        state.clear_new_text();
        assert_eq!(state.new_size, 18.);
        assert!(state.fitted_size.is_none());
    }

    fn keyboard_fixture() -> (Viewer, egui::Context, Vec<u8>) {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let source = content::add_text(
            &convert::blank(400., 500.).unwrap(),
            1,
            "Original words",
            [40., 60., 340., 100.],
            16.,
            [0.; 3],
        )
        .unwrap();
        app.open_memory(
            PathBuf::from("Selection keyboard.pdf"),
            source.clone(),
            &ctx,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.tabs[0].session.is_none() {
            app.events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.home.visible = false;
        app.editor.mode = editing::Mode::Edit;
        (app, ctx, source)
    }
    fn keyboard_wait(app: &mut Viewer, ctx: &egui::Context) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.content.busy {
            app.content_events(ctx);
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    fn keyboard_run(app: &Viewer, source: &[u8]) -> InlineText {
        let run = mypdf_milestone0::text_geometry::runs(source, 1)
            .unwrap()
            .remove(0);
        InlineText {
            key: (
                app.tabs[0].id,
                app.tabs[0].session.as_ref().unwrap().revision(),
                0,
            ),
            target: InlineTarget::Run(0),
            geometry: run.layout.clone(),
            original: run.text.clone(),
            text: run.text,
            rect: run.rect.unwrap(),
            size: run.size,
            color: run.color,
            font: run.base_font,
            focus: false,
        }
    }

    #[test]
    fn single_line_correction_keeps_the_subset_font_and_pending_annotation() {
        use mypdf_milestone0::{annotations as ann, text_geometry};
        let (mut app, ctx, source) = keyboard_fixture();
        let mark = ann::Annotation::new(
            0,
            [200., 350., 330., 390.],
            ann::Kind::Text {
                text: "Pending".into(),
            },
            Default::default(),
        );
        let id = mark.id.clone();
        let session = app.tabs[0].session.as_mut().unwrap();
        session.commit(vec![mark]).unwrap();
        let mut draft = line_at(keyboard_run(&app, &source), &[], app.tabs[0].pages[0]);
        let before = text_geometry::runs(&source, 1).unwrap();
        app.content.inspection = Some(Inspection {
            key: draft.key,
            text: Ok(before.clone()),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
            guides: Default::default(),
        });
        let InlineTarget::Block(block) = &draft.target else {
            panic!("expected a native line")
        };
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                erased_page(
                    &mut app.content.erased,
                    draft.key,
                    block,
                    app.tabs[0].session.as_ref().unwrap(),
                    ui,
                    1.,
                );
            });
        });
        draft.text = "Original word".into();
        app.content.existing = Some(draft);
        app.finish_existing_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert!(session.annotations.iter().any(|a| a.id == id));
        let after = text_geometry::runs(&session.source, 1).unwrap();
        assert_eq!(
            after.len(),
            1,
            "the source shouldn't be erased and appended"
        );
        assert_eq!(after[0].text, "Original word");
        assert_eq!(after[0].font, before[0].font);
        assert_eq!(
            after[0].layout.as_ref().unwrap().origin,
            before[0].layout.as_ref().unwrap().origin
        );
    }

    #[test]
    fn moved_text_paints_once_until_the_new_raster_and_preserves_pending_annotations() {
        let (mut app, ctx, source) = keyboard_fixture();
        let mark = mypdf_milestone0::annotations::Annotation::new(
            0,
            [200., 350., 330., 390.],
            mypdf_milestone0::annotations::Kind::Text {
                text: "Pending note".into(),
            },
            Default::default(),
        );
        let id = mark.id.clone();
        app.tabs[0]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![mark])
            .unwrap();
        let run = keyboard_run(&app, &source);
        let mut draft = line_at(run, &[], app.tabs[0].pages[0]);
        let key = draft.key;
        let InlineTarget::Block(b) = &draft.target else {
            panic!()
        };
        let selected = b.selection.clone();
        let page = Rect::from_min_size(pos2(0., 0.), vec2(400., 500.));
        let (size, rgba) = viewer::render_page(&source, 0, 1.).unwrap();
        let texture = ctx.load_texture(
            "page",
            egui::ColorImage::from_rgba_premultiplied(size, &rgba),
            egui::TextureOptions::LINEAR,
        );
        let k = viewer::raster_key(0, app.tabs[0].pages[0], 1., false);
        app.tabs[0].rasters.insert(
            k,
            Raster {
                texture,
                bytes: rgba.len(),
                used: 0,
            },
        );
        draft.rect[1] += 90.;
        draft.rect[3] += 90.;
        let expected = draft.rect[1];
        app.content.existing = Some(draft);
        let paint = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(page),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            overlay(
                                &mut app.content,
                                editing::Mode::Edit,
                                &app.tabs[0],
                                ui,
                                0,
                                page,
                                1.,
                            );
                        });
                },
            )
        };
        let preview = |out: &egui::FullOutput| {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == "Original words" => {
                        Some((t.pos, t.override_text_color))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let _ = paint(&mut app, vec![]);
        let erased = app.content.erased.as_mut().unwrap();
        let bytes = &app.tabs[0].session.as_ref().unwrap().source;
        assert!(
            erased
                .take_background(bytes, (key.0, key.1 + 1, 0), &selected)
                .is_none()
        );
        assert!(
            erased
                .take_background(&Arc::from(source.clone()), key, &selected)
                .is_none()
        );
        let mut different = selected.clone();
        different.runs[0].1.push('!');
        assert!(erased.take_background(bytes, key, &different).is_none());
        assert!(erased.prepared.is_some());
        app.content.click_outside(key.0);
        app.finish_new_text(&ctx);
        assert!(app.content.busy && app.content.replacing_text);
        assert!(app.content.erased.as_ref().unwrap().prepared.is_none());
        let frame = paint(&mut app, vec![]);
        let before = preview(&frame);
        assert_eq!(before.len(), 1);
        assert!((before[0].0.y - expected).abs() < 1.);
        assert!(before[0].1.is_none());
        assert!(
            !frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Circle(_)))
        );
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        assert!(
            app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .annotations
                .iter()
                .any(|a| a.id == id)
        );
        app.tabs[0].refresh_document(&ctx);
        // A neighboring page can take focus before the edited page redraws.
        app.tabs[0].page = 1;
        app.content
            .check_text_commit(Some(&app.tabs[0]), editing::Mode::Edit);
        app.tabs[0].page = 0;
        app.content.add_target = Some((key.0, 0));
        assert_eq!(preview(&paint(&mut app, vec![])), before);
        assert!(app.content.pending_text_hit.is_none());
        let pos = pos2(80., expected + 5.);
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ];
            assert_eq!(preview(&paint(&mut app, events)), before);
        }
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        assert_eq!(
            app.content.pending_text_hit,
            Some(((key.0, revision, 0), [pos.x, pos.y]))
        );
        assert!(app.content.existing.is_none() && !app.content.new_placed);
        app.content.add_target = None;
        app.tabs[0].stale.remove(&0);
        app.content
            .check_text_commit(Some(&app.tabs[0]), editing::Mode::Edit);
        assert!(app.content.erased.is_none() && app.content.text_drop.is_none());
        assert!(preview(&paint(&mut app, vec![])).is_empty());
        assert!(app.content.pending_text_hit.is_none());
        app.editor_undo(false);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(&*session.source, &source);
        assert!(session.annotations.iter().any(|a| a.id == id));
    }

    #[test]
    fn existing_text_never_paints_twice_while_the_clean_page_is_pending() {
        let (mut app, ctx, source) = keyboard_fixture();
        let run = keyboard_run(&app, &source);
        let draft = line_at(run, &[], app.tabs[0].pages[0]);
        let InlineTarget::Block(block) = &draft.target else {
            panic!("expected a native PDF line")
        };
        // Control exactly which frame receives the clean page, even on a fast machine.
        let (send, receive) = mpsc::channel();
        app.content.erased = Some(Erased {
            prepared: None,
            key: draft.key,
            masks: block.masks.clone(),
            rx: Some(receive),
            texture: None,
        });
        app.content.existing = Some(draft);
        let scale = 1.53;
        let page = Rect::from_min_size(pos2(20., 20.), vec2(400., 500.) * scale);
        let unit = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        let (size, rgba) = viewer::render_page(&source, 0, scale).unwrap();
        let mut image = egui::ColorImage::from_rgba_premultiplied(size, &rgba);
        for pixel in &mut image.pixels {
            if *pixel == Color32::WHITE {
                *pixel = Color32::LIGHT_BLUE;
            }
        }
        let texture = ctx.load_texture("original", image.clone(), egui::TextureOptions::LINEAR);
        let original = texture.id();
        let tab = &mut app.tabs[0];
        tab.rasters.insert(
            viewer::raster_key(0, tab.pages[0], scale, false),
            Raster {
                texture,
                bytes: rgba.len(),
                used: 0,
            },
        );
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.painter().image(original, page, unit, Color32::WHITE);
                            existing_overlay(&mut app.content, &app.tabs[0], ui, 0, page, scale);
                        });
                },
            )
        };
        let ink = |out: &egui::FullOutput| {
            out.shapes
                .iter()
                .enumerate()
                .filter_map(|(i, s)| match &s.shape {
                    egui::Shape::Text(t)
                        if t.override_text_color != Some(Color32::TRANSPARENT)
                            && t.galley.job.text.contains("Original words") =>
                    {
                        Some(i)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        for _ in 0..3 {
            let out = frame(&mut app, vec![]);
            assert!(
                ink(&out).is_empty(),
                "the original glyphs are still in the PDF raster"
            );
            assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill == Color32::WHITE && r.rect.width() > 50.)));
            assert!(
                ctx.wants_keyboard_input(),
                "input is active on the first frame"
            );
        }
        let out = frame(&mut app, vec![egui::Event::Text("!".into())]);
        assert_eq!(app.content.existing_text(), Some("Original words!"));
        let words = ink(&out);
        assert_eq!(words.len(), 1, "a fast keystroke is visible immediately");
        assert!(
            out.shapes[..words[0]].iter().any(|s| {
                let egui::Shape::Mesh(mesh) = &s.shape else {
                    return false;
                };
                let uv = mesh.vertices[0].uv;
                mesh.texture_id == original
                    && mesh.vertices.iter().all(|v| v.uv == uv)
                    && image[(
                        (uv.x * size[0] as f32) as usize,
                        (uv.y * size[1] as f32) as usize,
                    )] == Color32::LIGHT_BLUE
            }),
            "the early edit uses the colored paper under the text"
        );
        send.send(Some((
            [0., 0., 400., 500.],
            egui::ColorImage::filled(size, Color32::LIGHT_BLUE),
        )))
        .unwrap();
        let out = frame(&mut app, vec![]);
        let words = ink(&out);
        assert_eq!(words.len(), 1);
        let erased = app.content.erased.as_ref().unwrap();
        let clean = erased.texture.as_ref().unwrap().1.id();
        assert!(
            out.shapes[..words[0]].iter().any(|s| matches!(&s.shape,
            egui::Shape::Mesh(m) if m.texture_id == clean)),
            "clean background and live text switch together"
        );
        assert_eq!(&*app.tabs[0].session.as_ref().unwrap().source, &source);
    }

    #[test]
    fn added_text_types_and_drags_over_a_colored_page_without_a_cover() {
        use mypdf_milestone0::{annotations, text_layer};
        let (mut app, ctx, source) = keyboard_fixture();
        let source = text_layer::add(
            &source,
            1,
            "Added text",
            [50., 120., 180., 30.],
            16.,
            [0.; 3],
            &TextFormat::default(),
            &[],
        )
        .unwrap();
        let objects = annotations::load(&lopdf::Document::load_mem(&source).unwrap());
        app.tabs[0].session = Some(annotations::Session::new(source.into(), objects, true));
        let page = Rect::from_min_size(pos2(20., 20.), vec2(400., 500.));
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.painter().rect_filled(page, 0., Color32::LIGHT_BLUE);
                        let tab = &mut app.tabs[0];
                        let painted = editing::page_interaction(
                            &mut app.editor,
                            tab,
                            ui,
                            0,
                            page,
                            1.,
                            &mut app.status,
                        );
                        overlay(&mut app.content, app.editor.mode, tab, ui, 0, page, 1.);
                        painted.hide_original(ui, app.content.active_text_layer(tab, 0));
                    });
                },
            )
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        let check = |output: egui::FullOutput, expected: &str, at: egui::Pos2| {
            let mut positions = vec![];
            for shape in output.shapes {
                match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == Color32::WHITE && rect.rect.width() < page.width() =>
                    {
                        assert!(!rect.rect.contains(at));
                    }
                    egui::Shape::Text(text)
                        if text.galley.job.text == expected
                            || text.galley.job.text == "Added text" =>
                    {
                        assert_eq!(text.galley.job.text, expected);
                        positions.push(text.pos);
                    }
                    _ => {}
                }
            }
            assert_eq!(positions.len(), 1, "only the live text is painted");
            assert!(positions[0].distance(at) < 0.1, "{positions:?} vs {at:?}");
        };
        let origin = page.min + vec2(50., 120.);
        let inside = origin + vec2(55., 12.);
        let _ = frame(&mut app, vec![]);
        let _ = frame(
            &mut app,
            vec![egui::Event::PointerMoved(inside), click(inside, true)],
        );
        check(
            frame(&mut app, vec![click(inside, false)]),
            "Added text",
            origin,
        );
        let typed = frame(&mut app, vec![egui::Event::Text("typed ".into())]);
        let text = app.content.existing.as_ref().unwrap().text.clone();
        assert!(
            text.contains("typed "),
            "the keystroke updates this frame: {text}"
        );
        assert!(typed.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if t.galley.job.text == text)));
        let _ = frame(&mut app, vec![click(inside, true)]);
        for offset in [vec2(21., 35.), vec2(45., 84.), vec2(86., 95.)] {
            let output = frame(&mut app, vec![egui::Event::PointerMoved(inside + offset)]);
            check(output, &text, origin + offset);
            assert!(
                app.content.erased.is_none(),
                "a live text layer needs no page raster"
            );
        }
        let end = inside + vec2(86., 95.);
        check(
            frame(&mut app, vec![click(end, false)]),
            &text,
            origin + vec2(86., 95.),
        );
        app.finish_existing_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(session.annotations[0].kind.text(), Some(text.as_str()));
        assert_eq!(&session.annotations[0].rect[..2], &[136., 215.]);
    }

    #[test]
    fn text_rotation_buttons_step_and_wrap() {
        let ctx = egui::Context::default();
        let frame = |rotation: &mut f32, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(310., 220.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        text_rotation_controls(ui, rotation);
                    });
                },
            )
        };
        let mut rotation = 175.;
        let _ = frame(&mut rotation, vec![]);
        for (label, expected) in [("+15°", -170.), ("−15°", 175.)] {
            let output = frame(&mut rotation, vec![]);
            let pos = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            });
            let pos = pos.expect("step button is visible");
            for pressed in [true, false] {
                let _ = frame(
                    &mut rotation,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            assert_eq!(rotation, expected);
        }
    }

    #[test]
    fn text_property_rotation_and_reset_preserve_editable_text_and_undo() {
        let (mut app, ctx, source) = keyboard_fixture();
        let run = keyboard_run(&app, &source);
        let mut draft = selected_block(vec![run.clone()], run.rect, app.tabs[0].pages[0]).unwrap();
        let InlineTarget::Block(block) = &mut draft.target else {
            panic!()
        };
        block.rotation = 30.;
        app.content.existing = Some(draft);
        // Initialize fonts, then commit rotation without a canvas paint first.
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        app.content.new_commit = true;
        app.finish_new_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let session = app.tabs[0].session.as_ref().unwrap();
        let a = session
            .annotations
            .iter()
            .find(|a| a.object.text.is_some())
            .unwrap()
            .clone();
        assert_eq!(a.rotation, 30.);
        assert_eq!(a.kind.text(), Some("Original words"));
        let key = (app.tabs[0].id, session.revision(), 0);
        let mut draft = annotation_candidate(&a, key);
        let InlineTarget::Block(block) = &mut draft.target else {
            panic!()
        };
        block.rotation = 0.;
        assert!(draft.changed(), "Reset rotation is a document edit");
        assert!(
            draft.transformed_preview().is_none(),
            "reset uses ordinary inline typing"
        );
        app.content.existing = Some(draft);
        app.content.new_commit = true;
        app.finish_new_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let session = app.tabs[0].session.as_mut().unwrap();
        let a = session
            .annotations
            .iter()
            .find(|a| a.object.text.is_some())
            .unwrap();
        assert_eq!(a.rotation, 0.);
        assert_eq!(a.kind.text(), Some("Original words"));
        session.undo();
        assert_eq!(
            session
                .annotations
                .iter()
                .find(|a| a.object.text.is_some())
                .unwrap()
                .rotation,
            30.
        );
        session.undo();
        assert_eq!(
            &*session.source, &source,
            "both edits undo back to the original native PDF text"
        );
    }

    #[test]
    fn direct_text_drag_selects_and_moves_while_shift_drag_selects_characters() {
        for fast in [false, true] {
            let (mut app, ctx, source) = keyboard_fixture();
            let id = app.tabs[0].id;
            app.content.inspection = Some(Inspection {
                key: (id, 0, 0),
                text: Ok(mypdf_milestone0::text_geometry::runs(&source, 1).unwrap()),
                guides: Default::default(),
                images: Ok(vec![]),
                fields: Ok(vec![]),
                designed: Ok(vec![]),
            });
            let page_rect = Rect::from_min_size(pos2(20., 20.), vec2(400., 500.));
            let frame = |app: &mut Viewer, events, modifiers| {
                let _ = ctx.run(
                    egui::RawInput {
                        time: Some(ctx.input(|i| i.time) + 0.25),
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 800.))),
                        events,
                        modifiers,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            existing_overlay(&mut app.content, &app.tabs[0], ui, 0, page_rect, 1.);
                        });
                    },
                );
            };
            let button = |pos, pressed, modifiers| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            let none = egui::Modifiers::NONE;
            frame(&mut app, vec![], none);
            frame(&mut app, vec![], none);
            let r = ctx
                .read_response(egui::Id::new((id, 0_usize, "existing_text", 0_usize)))
                .unwrap()
                .rect;
            let start = r.center();
            let end = start + vec2(45., 65.);
            if fast {
                frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(start),
                        button(start, true, none),
                        egui::Event::PointerMoved(end),
                        button(end, false, none),
                    ],
                    none,
                );
            } else {
                frame(
                    &mut app,
                    vec![egui::Event::PointerMoved(start), button(start, true, none)],
                    none,
                );
                frame(&mut app, vec![egui::Event::PointerMoved(end)], none);
                frame(&mut app, vec![button(end, false, none)], none);
            }
            let draft = app
                .content
                .existing
                .as_ref()
                .expect("Dragging unselected text opens its editor");
            let InlineTarget::Block(block) = &draft.target else {
                panic!("drag promotes text to a movable block")
            };
            assert!(
                (draft.rect[0] - block.initial_origin[0] - 45.).abs() < 0.01,
                "{:?}",
                draft.rect
            );
            assert!((draft.rect[1] - block.initial_origin[1] - 65.).abs() < 0.01);
            assert_eq!(draft.text, "Original words");
            let moved = draft.rect;
            frame(&mut app, vec![], none);
            let r = ctx
                .read_response(egui::Id::new((id, 0_usize, "inline_existing_text")))
                .unwrap()
                .rect;
            let start = r.right_top() + vec2(-4., 8.);
            let end = r.left_top() + vec2(4., 8.);
            let shift = egui::Modifiers::SHIFT;
            frame(
                &mut app,
                vec![egui::Event::PointerMoved(start), button(start, true, shift)],
                shift,
            );
            frame(&mut app, vec![egui::Event::PointerMoved(end)], shift);
            frame(&mut app, vec![button(end, false, shift)], shift);
            assert_eq!(
                app.content.existing.as_ref().unwrap().rect,
                moved,
                "Shift-drag never moves the box"
            );
            let InlineTarget::Block(block) = &app.content.existing.as_ref().unwrap().target else {
                unreachable!()
            };
            assert!(
                block.selected_chars.as_ref().is_some_and(|r| !r.is_empty()),
                "Shift-drag selects characters: {:?}, rect={r:?}, fast={fast}",
                block.selected_chars
            );
        }
    }

    #[test]
    fn help_and_notes_leave_the_active_text_draft_in_place() {
        use eframe::App;
        let (mut app, ctx, source) = keyboard_fixture();
        let mut draft = keyboard_run(&app, &source);
        draft.text = "Uncommitted text".into();
        draft.focus = true;
        app.content.existing = Some(draft);
        let render = |app: &mut Viewer, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 640.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
            );
        };
        for _ in 0..4 {
            render(&mut app, vec![]);
        }
        app.action("video_tutorials", &ctx);
        render(&mut app, vec![]);
        assert!(!app.updates.is_open());
        for action in ["help", "about", "whats_new"] {
            app.action(action, &ctx);
            for _ in 0..4 {
                render(&mut app, vec![]);
            }
            assert!(app.updates.is_open(), "{action}");
        }
        render(
            &mut app,
            super::super::tests::key(egui::Key::Escape, egui::Modifiers::NONE),
        );
        render(&mut app, vec![]);
        assert!(!app.updates.is_open());
        assert!(!app.content.busy);
        assert_eq!(
            app.content.existing.as_ref().unwrap().text,
            "Uncommitted text"
        );
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source
        );
    }

    #[test]
    fn keyboard_escape_keeps_typed_pdf_text_and_invalid_drafts_remain_available() {
        let (mut app, ctx, source) = keyboard_fixture();
        let mut draft = keyboard_run(&app, &source);
        draft.text = "Preserved words".into();
        app.content.existing = Some(draft);
        assert!(app.finish_content_selection(&ctx));
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let session = app.tabs[0].session.as_mut().unwrap();
        assert!(
            lopdf::Document::load_mem(&session.source)
                .unwrap()
                .extract_text(&[1])
                .unwrap()
                .contains("Preserved words")
        );
        session.undo();
        assert_eq!(session.source.as_ref(), source);
        let id = app.tabs[0].id;
        app.content.add_target = Some((id, 0));
        app.content.new_text = "CannotDiscardThisOversizedWord".into();
        app.content.new_rect = [20., 20., 10., 20.];
        app.content.new_size = 72.;
        app.content.new_placed = true;
        assert!(app.finish_content_selection(&ctx));
        keyboard_wait(&mut app, &ctx);
        assert_eq!(app.content.pending_text(), Some(id));
        assert_eq!(app.content.new_text, "CannotDiscardThisOversizedWord");
        assert!(app.content.new_placed);
        assert!(app.status.as_ref().is_some_and(|(_, error)| *error));
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source
        );
    }

    #[test]
    fn keyboard_text_nudge_is_visible_and_saved_as_one_undoable_placement() {
        let (mut app, ctx, source) = keyboard_fixture();
        let draft = keyboard_run(&app, &source);
        let before = draft.geometry.as_ref().unwrap().origin;
        app.content.existing = Some(draft);
        assert!(app.nudge_content_selection(&ctx, [1., 10.]));
        let moved = app.content.existing.as_ref().unwrap().rect;
        let InlineTarget::Block(block) = &app.content.existing.as_ref().unwrap().target else {
            panic!()
        };
        assert!((moved[0] - block.initial_origin[0] - 1.).abs() < 0.01);
        assert!((moved[1] - block.initial_origin[1] - 10.).abs() < 0.01);
        assert!(app.content.has_pending_text_change(app.tabs[0].id));
        app.finish_content_selection(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.existing.is_none(), "{:?}", app.status);
        let session = app.tabs[0].session.as_mut().unwrap();
        let runs = mypdf_milestone0::text_geometry::runs(&session.source, 1).unwrap();
        assert_eq!(
            runs.iter().map(|run| run.text.as_str()).collect::<String>(),
            "Original words"
        );
        let origin = runs
            .iter()
            .find(|run| run.text == "Original words")
            .unwrap()
            .layout
            .as_ref()
            .unwrap()
            .origin;
        assert!((origin[0] - before[0] - 1.).abs() < 0.01);
        assert!((origin[1] - before[1] - 10.).abs() < 0.01);
        session.undo();
        assert_eq!(session.source.as_ref(), source);
        assert!(!session.can_undo());
    }

    fn embedded_image_fixture() -> (Viewer, egui::Context, Vec<u8>) {
        let (mut app, ctx, source) = keyboard_fixture();
        let png = clipboard::png(2, 2, &[20, 70, 200, 255].repeat(4)).unwrap();
        let source = content::add_image(&source, 1, [100., 200., 180., 250.], &png).unwrap();
        app.tabs[0].session = Some(mypdf_milestone0::annotations::Session::new(
            source.clone().into(),
            vec![],
            true,
        ));
        let key = (app.tabs[0].id, 0, 0);
        app.content.key = Some(key);
        app.content.inspection = Some(Inspection {
            key,
            guides: Default::default(),
            text: Ok(vec![]),
            images: Ok(content::images(&source, 1).unwrap()),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        app.content.image_mode = true;
        app.content.selected = Some(0);
        (app, ctx, source)
    }

    #[test]
    fn image_appearance_reapplies_from_original_until_save_and_is_undoable() {
        use super::super::tests::{click_event, test_button_center};
        use mypdf_milestone0::file_save;
        let (mut app, ctx, original) = embedded_image_fixture();
        app.tabs[0].bytes = Some(app.tabs[0].session.as_ref().unwrap().source.clone());
        ctx.enable_accesskit();
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 1200.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.content_panel(ctx),
            )
        };
        let sliders = |output: &egui::FullOutput| {
            let mut sliders: Vec<_> = output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Slider)
                .map(|(_, n)| (n.bounds().unwrap(), n.numeric_value().unwrap()))
                .collect();
            sliders.sort_by(|a, b| a.0.y0.total_cmp(&b.0.y0));
            assert_eq!(sliders.len(), 3);
            sliders
        };
        let enabled = |out: &egui::FullOutput| {
            out.platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Apply image appearance") && !n.is_disabled())
        };
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut previous = 1.;
        let changes = [(0., 0), (0.5, 128), (0.8, 204), (1., 255), (0.5, 128)];
        for (amount, alpha) in changes {
            let out = frame(&mut app, vec![]);
            let (b, value) = sliders(&out)[0];
            assert!((value - previous).abs() < 0.001);
            assert!(!enabled(&out));
            let action = test_button_center(&out, "Apply image appearance");
            let inset = (b.y1 - b.y0) * 0.45 / 2.5;
            let at = pos2(
                (b.x0 + inset + (b.x1 - b.x0 - inset * 2.) * amount) as f32,
                ((b.y0 + b.y1) * 0.5) as f32,
            );
            for down in [true, false] {
                frame(&mut app, click_event(at, down));
            }
            loop {
                let out = frame(&mut app, vec![]);
                assert_eq!(test_button_center(&out, "Apply image appearance"), action);
                if enabled(&out) {
                    break;
                }
                assert!(std::time::Instant::now() < until);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            for down in [true, false] {
                frame(&mut app, click_event(action, down));
            }
            assert!(app.content.busy);
            loop {
                app.content_events(&ctx);
                app.page_events(&ctx);
                app.events(&ctx);
                app.inspect_content(&ctx);
                if !app.content.busy && !app.content.loading && app.content.image_reselect.is_none()
                {
                    break;
                }
                assert!(std::time::Instant::now() < until, "{:?}", app.status);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(app.content.selected, Some(0));
            let out = frame(&mut app, vec![]);
            assert!(!enabled(&out), "Apply should wait for a new adjustment");
            assert!((sliders(&out)[0].1 - amount).abs() < 0.001);
            app.editor.mode = editing::Mode::Read;
            let pdf = app.tabs[0]
                .session
                .as_ref()
                .unwrap()
                .snapshot_bytes()
                .unwrap();
            let image = &content::images(&pdf, 1).unwrap()[0];
            if amount == 1. {
                assert_eq!(image.name, content::images(&original, 1).unwrap()[0].name);
            } else {
                assert!(
                    app.content
                        .adjustments
                        .get(app.tabs[0].id, &image.name)
                        .is_some()
                );
            }
            let png = content::image_png(&pdf, 1, image.index).unwrap();
            let pixels = content::decode_image(&png).unwrap();
            assert_eq!(pixels.get_pixel(0, 0).0, [20, 70, 200, alpha]);
            // Switching to another image also releases the preview and decoded pixels.
            app.content.image_effects = None;
            app.automatic_edit(&ctx);
            app.content.image_mode = true;
            app.content.selected = Some(0);
            previous = amount;
        }

        // An external change can prevent a save even after the user clicks Save.
        // It must not discard the original or turn 50% into the new baseline.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.pdf");
        let tab = &mut app.tabs[0];
        let id = tab.id;
        let current = content::images(&tab.session.as_ref().unwrap().source, 1).unwrap();
        tab.path = path.clone();
        tab.has_destination = true;
        tab.disk_fingerprint = Some(file_save::write(&path, &original, None).unwrap());
        let save = |app: &mut Viewer| {
            app.action("save", &ctx);
            while app.saving_tab.is_some() {
                assert!(std::time::Instant::now() < until);
                app.events(&ctx);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        std::fs::write(&path, b"external change").unwrap();
        save(&mut app);
        assert!(app.status.as_ref().unwrap().0.contains("changed outside"));
        assert!(app.content.adjustments.get(id, &current[0].name).is_some());
        assert_eq!(sliders(&frame(&mut app, vec![]))[0].1, 0.5);

        std::fs::write(&path, &original).unwrap();
        save(&mut app);
        assert!(
            !app.tabs[0].session.as_ref().unwrap().dirty(),
            "{:?}",
            app.status
        );
        assert!(app.content.adjustments.get(id, &current[0].name).is_none());
        assert!(app.content.image_effects.is_none());
        assert_eq!(sliders(&frame(&mut app, vec![]))[0].1, 1.);
        let saved = std::fs::read(path).unwrap();
        let image = &content::images(&saved, 1).unwrap()[0];
        let png = content::image_png(&saved, 1, image.index).unwrap();
        assert_eq!(content::decode_image(&png).unwrap().get_pixel(0, 0)[3], 128);
        let session = app.tabs[0].session.as_mut().unwrap();
        for _ in changes {
            session.undo();
        }
        assert_eq!(&*session.source, original);
    }

    #[test]
    fn embedded_image_moves_with_its_outline_before_release_and_during_redraw() {
        let (mut app, ctx, source) = embedded_image_fixture();
        let page = Rect::from_min_size(pos2(20., 30.), vec2(400., 500.));
        let key = viewer::raster_key(0, app.tabs[0].pages[0], 1., false);
        let (size, pixels) = viewer::render_page(&source, 0, 1.).unwrap();
        let raster = Raster {
            texture: ctx.load_texture(
                "page",
                egui::ColorImage::from_rgba_premultiplied(size, &pixels),
                Default::default(),
            ),
            bytes: pixels.len(),
            used: 0,
        };
        app.tabs[0].rasters.insert(key, raster.clone());
        let frame = |app: &mut Viewer, pos, pressed: Option<bool>| {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let layer = ImageLayer::reserve(ui, page, 1.);
                        overlay(
                            &mut app.content,
                            editing::Mode::Edit,
                            &app.tabs[0],
                            ui,
                            0,
                            page,
                            1.,
                        );
                        layer.paint(&mut app.content, &app.tabs[0], 0);
                    });
                },
            )
        };
        let start = pos2(160., 255.);
        let end = start + vec2(38., -16.);
        let expected = Rect::from_center_size(end, vec2(80., 50.));
        let has_image = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.calc_bounds() == expected))
        };
        frame(&mut app, start, None);
        frame(&mut app, start, Some(true));
        let moving = frame(&mut app, end, None);
        assert!(moving.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Circle(c) if c.center == expected.left_top())
        ));
        assert!(
            has_image(&moving),
            "the border moved but there are no image pixels at the pointer"
        );
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source
        );
        // Check both the immediate page-texture fallback and the fully
        // separated layers before releasing the pointer.
        let original = Rect::from_center_size(start, expected.size());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let held = frame(&mut app, end, None);
            assert!(has_image(&held));
            if held.shapes.iter().any(|s|
                matches!(&s.shape, egui::Shape::Mesh(m) if m.calc_bounds().contains_rect(original.expand(1.)) && m.texture_id != raster.texture.id())
            ) { break; }
            assert!(
                std::time::Instant::now() < deadline,
                "no background restored at the original position"
            );
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert!(has_image(&frame(&mut app, end, Some(false))));
        app.content_events(&ctx);
        keyboard_wait(&mut app, &ctx);
        let moved = content::images(&app.tabs[0].session.as_ref().unwrap().source, 1).unwrap();
        assert_eq!(moved[0].rect, [138., 184., 218., 234.]);
        app.tabs[0].refresh_document(&ctx);
        app.content
            .check_image_drag(app.tabs.first(), app.editor.mode);
        assert!(app.tabs[0].stale.contains_key(&0));
        app.content.inspection = None;
        assert!(
            has_image(&frame(&mut app, end, None)),
            "keep the dropped image over the old page"
        );
        app.tabs[0].stale.clear();
        app.tabs[0].rasters.insert(key, raster);
        app.content
            .check_image_drag(app.tabs.first(), app.editor.mode);
        assert!(
            !has_image(&frame(&mut app, end, None)),
            "stop painting once the page is ready"
        );
        app.tabs[0].session.as_mut().unwrap().undo();
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source
        );
    }

    #[test]
    fn keyboard_image_nudge_retains_selection_after_inspection_and_is_undoable() {
        let (mut app, ctx, source) = embedded_image_fixture();
        assert!(app.nudge_content_selection(&ctx, [-1., 10.]));
        keyboard_wait(&mut app, &ctx);
        app.inspect_content(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.content.loading {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            app.content.selected,
            Some(0),
            "status={:?}, deferred={:?}, key={:?}, images={:?}",
            app.status,
            app.content.image_reselect,
            app.content.key,
            app.content.inspection.as_ref().map(|i| &i.images)
        );
        assert!(app.content.image_mode);
        let images = content::images(&app.tabs[0].session.as_ref().unwrap().source, 1).unwrap();
        assert!(
            images[0]
                .rect
                .iter()
                .zip([99., 210., 179., 260.])
                .all(|(a, b)| (a - b).abs() < 0.01)
        );
        app.editor_undo(false);
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source
        );
    }

    #[test]
    fn rapid_image_arrow_presses_queue_through_reinspection_and_document_reload() {
        let (mut app, ctx, source) = keyboard_fixture();
        let png = clipboard::png(2, 2, &[20, 70, 200, 255].repeat(4)).unwrap();
        let source = content::add_image(&source, 1, [100., 200., 180., 250.], &png).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Arrows.pdf");
        std::fs::write(&path, &source).unwrap();
        app.tabs[0].path = path.clone();
        app.tabs[0].has_destination = true;
        app.tabs[0].disk_fingerprint = Some(mypdf_milestone0::file_save::fingerprint(&source));
        app.tabs[0].session = Some(mypdf_milestone0::annotations::Session::new(
            source.clone().into(),
            vec![],
            true,
        ));
        let key = (app.tabs[0].id, 0, 0);
        app.content.key = Some(key);
        app.content.inspection = Some(Inspection {
            key,
            guides: Default::default(),
            text: Ok(vec![]),
            images: Ok(content::images(&source, 1).unwrap()),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        app.content.image_mode = true;
        app.content.selected = Some(0);
        assert!(app.nudge_content_selection(&ctx, [1., 0.]));
        assert!(app.content.busy);
        assert_eq!(app.content.queued_image_move(), None);
        let press = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers,
        };
        // Multiple physical/repeat presses can arrive together before the worker
        // and then a new PDF inspection finish. Every press must still count.
        for keys in [
            vec![
                press(egui::Key::ArrowRight, egui::Modifiers::NONE),
                press(egui::Key::ArrowRight, egui::Modifiers::NONE),
            ],
            vec![press(egui::Key::ArrowDown, egui::Modifiers::SHIFT)],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    events: keys,
                    ..Default::default()
                },
                |ctx| {
                    app.selection_keys(ctx);
                    assert!(!ctx.input(|input| {
                        input
                            .events
                            .iter()
                            .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                    }));
                },
            );
        }
        assert_eq!(app.content.image_nudge_delta, [2., 10.]);
        keyboard_wait(&mut app, &ctx);
        app.page_events(&ctx);
        assert!(!app.tabs[0].session.as_ref().unwrap().editable);
        app.inspect_content(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        // Deliberately withhold Event::Loaded: inspection may arrive first.
        while !app
            .content
            .image_reselect
            .as_ref()
            .is_some_and(|target| target.resolved)
        {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!app.content.busy);
        assert_eq!(app.content.image_nudge_delta, [2., 10.]);
        // Inspection finished, but the document is still reloading. Committing
        // or closing now would silently lose all except the first key press.
        assert_eq!(app.content.queued_image_move(), Some(key.0));
        assert!(app.pending_document_edits(&app.tabs[0]));
        assert!(!app.unfinished_edit(Some(key.0 + 1)));
        app.begin_save_batch(save::Purpose::All, &ctx);
        assert!(app.save_batch.is_none() && app.saving_tab.is_none());
        app.request_close(Some(key.0), &ctx);
        app.request_close(None, &ctx);
        assert!(app.close_intent.is_none() && !app.exit_approved && app.tabs.len() == 1);
        assert!(app.can_compare_saved());
        app.compare_last_saved(&ctx);
        assert!(app.comparison.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), source);
        let _ = ctx.run(
            egui::RawInput {
                events: vec![press(egui::Key::ArrowRight, egui::Modifiers::NONE)],
                ..Default::default()
            },
            |ctx| app.selection_keys(ctx),
        );
        assert_eq!(app.content.image_nudge_delta, [3., 10.]);
        loop {
            app.content_events(&ctx);
            app.page_events(&ctx);
            app.events(&ctx);
            app.inspect_content(&ctx);
            if !app.content.busy
                && !app.content.loading
                && app.content.image_reselect.is_none()
                && app.content.image_nudge_delta == [0.; 2]
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.content.selected, Some(0));
        assert_eq!(app.content.queued_image_move(), None);
        assert!(!app.pending_document_edits(&app.tabs[0]));
        let session = app.tabs[0].session.as_mut().unwrap();
        let images = content::images(&session.source, 1).unwrap();
        assert!(
            images[0]
                .rect
                .iter()
                .zip([104., 210., 184., 260.])
                .all(|(a, b)| (a - b).abs() < 0.01)
        );
        session.undo();
        let images = content::images(&session.source, 1).unwrap();
        assert!(
            images[0]
                .rect
                .iter()
                .zip([101., 200., 181., 250.])
                .all(|(a, b)| (a - b).abs() < 0.01)
        );
        session.undo();
        assert_eq!(session.source.as_ref(), source);
    }

    #[test]
    fn queued_image_arrows_do_not_apply_to_a_new_document_revision() {
        let (mut app, ctx, source) = keyboard_fixture();
        let png = clipboard::png(2, 2, &[20, 70, 200, 255].repeat(4)).unwrap();
        let source = content::add_image(&source, 1, [100., 200., 180., 250.], &png).unwrap();
        app.tabs[0].session = Some(mypdf_milestone0::annotations::Session::new(
            source.clone().into(),
            vec![],
            true,
        ));
        let key = (app.tabs[0].id, 0, 0);
        app.content.key = Some(key);
        app.content.inspection = Some(Inspection {
            key,
            guides: Default::default(),
            text: Ok(vec![]),
            images: Ok(content::images(&source, 1).unwrap()),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        app.content.image_mode = true;
        app.content.selected = Some(0);
        assert!(app.nudge_content_selection(&ctx, [1., 0.]));
        app.content.queue_image_nudge(key.0, [10., 0.]);
        keyboard_wait(&mut app, &ctx);
        app.page_events(&ctx);
        app.inspect_content(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !app
            .content
            .image_reselect
            .as_ref()
            .is_some_and(|target| target.resolved)
        {
            app.content_events(&ctx);
            assert!(std::time::Instant::now() < deadline, "{:?}", app.status);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Another transaction (or Undo) invalidates the pending object's source.
        let session = app.tabs[0].session.as_mut().unwrap();
        session.editable = true;
        session.commit_document(source.clone()).unwrap();
        let revision = session.revision();
        app.content_events(&ctx);
        assert!(!app.content.busy);
        assert!(app.content.image_reselect.is_none());
        assert_eq!(app.content.image_nudge_delta, [0.; 2]);
        let session = app.tabs[0].session.as_ref().unwrap();
        assert_eq!(session.revision(), revision);
        assert_eq!(session.source.as_ref(), source);
    }
    #[test]
    fn export_ribbon_selects_formats_and_restores_options_without_losing_image_settings() {
        let (mut app, ctx, source) = keyboard_fixture();
        ctx.enable_accesskit();
        app.editor.mode = editing::Mode::Convert;
        app.content.range = "1".into();
        app.content.dpi = 216.;
        app.content.image_format = Format::Jpeg;
        app.content.format = Format::Jpeg;
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 480.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.content_tools(ctx),
            )
        };
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let output = frame(&mut app, vec![]);
        let nodes = output.platform_output.accesskit_update.unwrap().nodes;
        let labels = ["Word", "Text", "Markdown", "Image"];
        let points = labels.map(|label| {
            let bounds = nodes
                .iter()
                .find_map(|(_, node)| {
                    (node.label() == Some(label))
                        .then(|| node.bounds())
                        .flatten()
                })
                .unwrap_or_else(|| panic!("Missing format: {label}"));
            assert!(
                bounds.x0 >= 0. && bounds.x1 <= 720. && bounds.y1 <= 47.,
                "Export ribbon must stay on one compact row: {label} {bounds:?}"
            );
            pos2(
                ((bounds.x0 + bounds.x1) / 2.) as f32,
                ((bounds.y0 + bounds.y1) / 2.) as f32,
            )
        });
        for (at, expected) in
            points
                .into_iter()
                .zip([Format::Word, Format::Text, Format::Markdown, Format::Jpeg])
        {
            app.inspector = false;
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            assert_eq!(app.content.format, expected);
            assert!(app.inspector, "A format choice reopens its options panel");
            assert!(app.editor.mode == editing::Mode::Convert);
            assert_eq!(app.content.range, "1");
            assert_eq!(app.content.dpi, 216.);
            assert_eq!(app.content.image_format, Format::Jpeg);
        }
        assert_eq!(
            app.tabs[0].session.as_ref().unwrap().source.as_ref(),
            source
        );
        assert!(
            !app.content.busy,
            "Choosing a format must not start an export before options are confirmed"
        );
        app.content.busy = true;
        app.inspector = false;
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![
                    egui::Event::PointerMoved(points[0]),
                    egui::Event::PointerButton {
                        pos: points[0],
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.content.format, Format::Jpeg);
        assert!(!app.inspector);
        app.content.busy = false;
    }

    #[test]
    fn edit_hint_matches_the_current_page_and_ignores_annotation_boxes() {
        use mypdf_milestone0::annotations::{Annotation, Kind};
        let (mut app, _, source) = keyboard_fixture();
        let tab = &mut app.tabs[0];
        let session = tab.session.as_mut().unwrap();
        session.annotations.push(Annotation::new(
            0,
            [12., 12., 130., 64.],
            Kind::Text {
                text: "A review note".into(),
            },
            Default::default(),
        ));
        let key = (tab.id, session.revision(), 0);
        app.content.inspection = Some(Inspection {
            key,
            guides: Default::default(),
            text: Ok(vec![]),
            images: Ok(vec![]),
            fields: Ok(vec![]),
            designed: Ok(vec![]),
        });
        assert!(app.empty_page_hint().unwrap().contains("Insert → Text"));
        let info = app.content.inspection.as_mut().unwrap();
        info.images = Ok(vec![content::ImageObject {
            index: 0,
            name: "Page".into(),
            pixels: [400, 500],
            rect: [0., 0., 400., 500.],
            matrix: [400., 0., 0., 500., 0., 0.],
        }]);
        assert!(app.empty_page_hint().unwrap().contains("Recognize Text"));
        for stale in [
            (key.0, key.1, 1),
            (key.0, key.1 + 1, 0),
            (key.0 + 1, key.1, 0),
        ] {
            app.content.inspection.as_mut().unwrap().key = stale;
            assert_eq!(app.empty_page_hint(), None);
        }
        let info = app.content.inspection.as_mut().unwrap();
        info.key = key;
        info.text = Ok(mypdf_milestone0::text_geometry::runs(&source, 1).unwrap());
        assert_eq!(app.empty_page_hint(), None);
    }

    #[test]
    fn text_inspector_keeps_actions_visible_and_guidance_tracks_the_edit() {
        let (mut app, ctx, source) = keyboard_fixture();
        ctx.enable_accesskit();
        let id = app.tabs[0].id;
        app.content.add_target = Some((id, 0));
        assert!(app.tool_guidance().contains("blank space"));
        app.content
            .place_text(id, 0, [30., 40.], app.tabs[0].pages[0]);
        assert!(app.tool_guidance().contains("empty box"));
        app.content.new_text = "Draft".into();

        for existing in [false, true] {
            if existing {
                app.content.clear_new_text();
                app.content.new_placed = false;
                app.content.existing = Some(keyboard_run(&app, &source));
            }
            let guidance = app.tool_guidance();
            assert!(guidance.contains("Esc") && guidance.contains("Cancel discards"));
            assert!(guidance.contains(if cfg!(target_os = "macos") {
                "⌘Return"
            } else {
                "Ctrl+Enter"
            }));
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(720., 320.))),
                    ..Default::default()
                },
                |ctx| app.content_panel(ctx),
            );
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            for label in ["Done", "Cancel"] {
                let mut matches = nodes.iter().filter(|(_, node)| node.label() == Some(label));
                let bounds = matches.next().expect("text action").1.bounds().unwrap();
                assert!(matches.next().is_none(), "Duplicate {label}");
                assert!(
                    bounds.y0 >= 0. && bounds.y1 <= 120. && bounds.x1 <= 720.,
                    "{label} must fit under the header: {bounds:?}"
                );
            }
        }
    }

    #[test]
    fn edit_ribbon_reclick_finishes_text_and_cancels_placement_without_changing_mode() {
        let (mut app, ctx, _) = keyboard_fixture();
        ctx.enable_accesskit();
        let frame = |app: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1000., 700.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.content_tools(ctx),
            )
        };
        let click = |app: &mut Viewer, label: &str| {
            for _ in 0..3 {
                frame(app, vec![]);
            }
            let point = crate::desktop::tests::test_button_center(&frame(app, vec![]), label);
            for pressed in [true, false] {
                frame(app, crate::desktop::tests::click_event(point, pressed));
            }
        };
        let choose = |app: &mut Viewer, label: &str| {
            if label != "Redact" {
                click(app, "Insert");
            }
            click(app, label);
        };
        choose(&mut app, "Text");
        assert!(app.content.add_target.is_some());
        choose(&mut app, "Text");
        assert!(app.content.add_target.is_none());
        assert!(app.editor.mode == editing::Mode::Edit);
        choose(&mut app, "Text");
        app.content.new_text = "Preserved by tool reclick".into();
        app.content.new_rect = [30., 170., 250., 24.];
        app.content.new_size = 12.;
        app.content.new_placed = true;
        choose(&mut app, "Text");
        keyboard_wait(&mut app, &ctx);
        assert!(app.content.add_target.is_none(), "{:?}", app.status);
        let text = lopdf::Document::load_mem(&app.tabs[0].session.as_ref().unwrap().source)
            .unwrap()
            .extract_text(&[1])
            .unwrap();
        assert!(text.contains("Preserved by tool reclick"));
        for label in ["Table", "Redact"] {
            choose(&mut app, label);
            if label == "Table" {
                assert!(app.table.chooser);
            } else {
                assert!(app.redaction.active);
            }
            choose(&mut app, label);
            assert!(!app.table.chooser && !app.table.placing && !app.redaction.active);
            assert!(app.editor.mode == editing::Mode::Edit);
        }
        choose(&mut app, "Text");
        app.content
            .place_text(app.tabs[0].id, 0, [40., 170.], app.tabs[0].pages[0]);
        app.content.new_text = "One block".into();
        app.content.new_commit = true;
        app.finish_new_text(&ctx);
        keyboard_wait(&mut app, &ctx);
        assert!(
            app.content.add_target.is_none(),
            "return to regular editing after insertion"
        );
        choose(&mut app, "Watermark");
        assert!(app.watermark.is_some());
        assert!(app.content.add_target.is_none());
    }
}

#[cfg(test)]
#[path = "tests/multilingual.rs"]
mod multilingual;
