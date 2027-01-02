//! Display groups keep page numbers in document order even in a right-bound book.
use super::*;

fn grid_shape(count: u8, area: egui::Vec2) -> (usize, usize) {
    match count {
        1 => (1, 1),
        2 => (2, 1),
        4 => (2, 2),
        6 => (3, 2),
        8 => (4, 2),
        12 => (4, 3),
        16 => (4, 4),
        _ => (
            (area.x / 240.).floor().clamp(1., 4.) as usize,
            (area.y / 325.).floor().clamp(1., 4.) as usize,
        ),
    }
}
impl PageLayout {
    // First page index and capacity of the current screen.
    pub(in crate::desktop) fn group(
        self,
        page: usize,
        options: ReadingOptions,
        area: egui::Vec2,
    ) -> (usize, usize) {
        match self {
            Self::Book if options.cover && page == 0 => (0, 1),
            Self::Book => {
                let cover = usize::from(options.cover);
                (cover + (page - cover) / 2 * 2, 2)
            }
            Self::Grid => {
                let (x, y) = grid_shape(options.grid, area);
                (page / (x * y) * (x * y), x * y)
            }
            Self::Single => (page, 1),
            _ => (0, 1),
        }
    }
}
impl Tab {
    pub(in crate::desktop) fn rtl_book(&self) -> bool {
        self.page_layout == PageLayout::Book && self.reading_options.rtl
    }
    pub(in crate::desktop) fn adjacent(&self, forward: bool) -> Option<usize> {
        let area = self
            .document_layout_key
            .map(|k| k.viewport)
            .unwrap_or_default();
        let (current, step) = if matches!(self.page_layout, PageLayout::Book | PageLayout::Grid) {
            self.page_layout
                .group(self.page, self.reading_options, area)
        } else {
            (self.page, 1)
        };
        if forward {
            (current + step < self.pages.len()).then_some(current + step)
        } else {
            let previous = current.checked_sub(1)?;
            Some(
                if matches!(self.page_layout, PageLayout::Book | PageLayout::Grid) {
                    self.page_layout
                        .group(previous, self.reading_options, area)
                        .0
                } else {
                    previous
                },
            )
        }
    }
    pub(in crate::desktop) fn turn(&mut self, forward: bool) {
        if let Some(p) = self.adjacent(forward) {
            self.jump(p);
        }
    }
    pub(in crate::desktop) fn choose_layout(&mut self, mode: PageLayout) {
        self.grid_return = None;
        self.page_layout = mode;
        self.set_zoom(
            if matches!(
                mode,
                PageLayout::Grid | PageLayout::Book | PageLayout::Horizontal | PageLayout::Single
            ) {
                Zoom::Page
            } else {
                Zoom::Width
            },
        );
        self.jump = Some((self.page, None));
        self.jump_left = None;
    }
    pub(in crate::desktop) fn enlarge_grid_page(&mut self, page: usize) {
        let previous = self.zoom;
        self.choose_layout(PageLayout::Single);
        self.grid_return = Some(previous);
        self.jump(page);
    }
    pub(in crate::desktop) fn return_to_grid(&mut self) {
        if let Some(zoom) = self.grid_return.take() {
            self.choose_layout(PageLayout::Grid);
            self.set_zoom(zoom);
        }
    }
}

pub(super) fn arrange(
    pages: &[PageSize],
    zoom: Zoom,
    area: egui::Vec2,
    mode: PageLayout,
    current: usize,
    options: ReadingOptions,
) -> Layout {
    let (start, capacity) = mode.group(current, options, area);
    let book = mode == PageLayout::Book;
    let strip = mode == PageLayout::Horizontal;
    let (cols, rows) = if book {
        (2, 1)
    } else if strip {
        (1, 1)
    } else {
        grid_shape(options.grid, area)
    };
    let shown = if strip {
        pages
    } else {
        &pages[start..pages.len().min(start + capacity)]
    };
    let mut paper = egui::Vec2::ZERO;
    for p in shown {
        paper = paper.max(vec2(p.width, p.height));
    }
    let gap = if book { 2. } else { GUTTER };
    let fit = (area.x - 2. * GUTTER - gap * (cols - 1) as f32) / (cols as f32 * paper.x);
    let high = (area.y - 2. * GAP - gap * (rows - 1) as f32) / (rows as f32 * paper.y);
    let scale = match zoom {
        Zoom::Width => fit,
        Zoom::Page => fit.min(high),
        Zoom::Scale(s) => s,
    }
    .clamp(0.0001, 6.);
    let cell = paper * scale;
    let mut size = area.max(vec2(
        (cell.x + gap) * cols as f32 - gap + 2. * GUTTER,
        (cell.y + gap) * rows as f32 - gap + 2. * GAP,
    ));
    let mut rects = vec![Rect::NOTHING; pages.len()];
    if strip {
        // Reserve space at both ends so even the first and last page can be centered.
        let mut x = ((area.x - pages[0].width * scale) * 0.5).max(GUTTER);
        for (i, p) in pages.iter().enumerate() {
            let dims = vec2(p.width, p.height) * scale;
            rects[i] = Rect::from_min_size(pos2(x, (size.y - dims.y) * 0.5), dims);
            x += dims.x + GAP;
        }
        size.x = x - GAP + ((area.x - pages[pages.len() - 1].width * scale) * 0.5).max(GUTTER);
    } else {
        let origin = pos2(
            (size.x - (cell.x + gap) * cols as f32 + gap) / 2.,
            (size.y - (cell.y + gap) * rows as f32 + gap) / 2.,
        );
        for (i, p) in shown.iter().enumerate() {
            let dims = vec2(p.width, p.height) * scale;
            let pos = if book {
                let right = (if capacity == 1 { true } else { i == 1 }) != options.rtl;
                pos2(
                    if right {
                        size.x / 2. + gap / 2.
                    } else {
                        size.x / 2. - gap / 2. - dims.x
                    },
                    (size.y - dims.y) / 2.,
                )
            } else {
                origin
                    + vec2(
                        (i % cols) as f32 * (cell.x + gap),
                        (i / cols) as f32 * (cell.y + gap),
                    )
                    + (cell - dims) * 0.5
            };
            rects[start + i] = Rect::from_min_size(pos, dims);
        }
    }
    let shown = start..start + shown.len();
    Layout {
        rects,
        scale,
        size,
        shown,
        mode,
    }
}

impl Layout {
    /// For uniform pages the first bottom is also the stride. Check the
    /// estimate against real edges so mixed sizes, exact boundary hits and
    /// accumulated floating-point rounding always use the same answer.
    fn first_continuous(&self, top: f32) -> usize {
        let Some(first) = self.rects.first() else {
            return 0;
        };
        if first.bottom() >= top {
            return 0;
        }
        let page = (top / first.bottom()) as usize;
        if page > 0
            && page < self.rects.len()
            && self.rects[page - 1].bottom() < top
            && self.rects[page].bottom() >= top
        {
            return page;
        }
        self.rects.partition_point(|r| r.bottom() < top)
    }

    /// Narrow a long strip by its monotone leading edges. Facing pages share
    /// a top but not necessarily a height, so retain the entire preceding row.
    // Keep the iterator in its caller. An out-of-line return spills its
    // state to the stack even for a single visible page on Apple silicon.
    #[inline(always)]
    pub(in crate::desktop) fn intersecting(
        &self,
        view: Rect,
    ) -> impl Iterator<Item = (usize, &Rect)> {
        // A typical viewport covers one or two pages. Find its leading
        // edge once and walk only the visible rows, even in a long strip.
        let first = match self.mode {
            PageLayout::Continuous => self.first_continuous(view.top()),
            PageLayout::Facing => self
                .rects
                .partition_point(|r| r.top() < view.top())
                .saturating_sub(2),
            PageLayout::Horizontal => self.rects.partition_point(|r| r.right() < view.left()),
            _ => self.shown.start,
        };
        (first..self.shown.end)
            .map(|p| (p, &self.rects[p]))
            .take_while(move |(_, r)| match self.mode {
                PageLayout::Continuous | PageLayout::Facing => r.top() <= view.bottom(),
                PageLayout::Horizontal => r.left() <= view.right(),
                _ => true,
            })
            .filter(move |(_, r)| r.is_positive() && r.intersects(view))
    }

    #[inline]
    pub(in crate::desktop) fn visible_page(
        &self,
        view: Rect,
        current: usize,
        mode: PageLayout,
    ) -> usize {
        // Small scrolls in the middle of a page and revisiting a tab
        // usually leave the whole viewport within the same page height.
        if mode == PageLayout::Continuous
            && let Some(r) = self.rects.get(current)
            && r.top() <= view.top()
            && r.bottom() >= view.bottom()
            && r.intersects(view)
        {
            return current;
        }
        if matches!(
            mode,
            PageLayout::Book | PageLayout::Grid | PageLayout::Facing
        ) && self
            .rects
            .get(current)
            .is_some_and(|r| r.is_positive() && r.intersects(view))
        {
            return current;
        }
        if mode == PageLayout::Horizontal {
            return self.page_at(view.center().to_vec2());
        }
        let mut best = current;
        let mut largest = 0.;
        for (page, r) in self.intersecting(view) {
            let height = r.intersect(view).height();
            if height > largest {
                // A jump can land entirely inside a different page. No later
                // intersection can beat a full viewport, even in facing mode.
                if height == view.height() {
                    return page;
                }
                best = page;
                largest = height;
            }
        }
        best
    }
}
