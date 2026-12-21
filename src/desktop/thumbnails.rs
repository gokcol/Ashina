//! Follow reading navigation without preventing independent thumbnail browsing.
use super::*;

pub(super) const ROW_HEIGHT: f32 = 176.;

pub(super) fn header(
    ui: &mut egui::Ui,
    tab: &mut Tab,
    organizer: &mut organize::Organizer,
) -> egui::Response {
    ui.horizontal(|ui| {
        let label = ui.label(
            RichText::new(pages_label(tab.pages.len()))
                .color(theme::muted())
                .size(11.5),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (icon, label, forward, enabled) in [
                (
                    Icon::Down,
                    "Next page in sidebar",
                    true,
                    tab.page + 1 < tab.pages.len(),
                ),
                (Icon::Up, "Previous page in sidebar", false, tab.page > 0),
            ] {
                let response = ui.add_enabled(enabled, ActionButton::new(icon, label).compact());
                if response.clicked() {
                    response.surrender_focus();
                    organizer.browse_thumbnail(tab, forward);
                }
            }
        });
        label
    })
    .inner
}

pub(super) fn scroll_area(
    ui: &egui::Ui,
    tab: &mut Tab,
    organizer: &mut organize::Organizer,
) -> egui::ScrollArea {
    let salt = (tab.id, "thumbnails");
    let area = egui::ScrollArea::vertical().id_salt(salt);
    let id = ui.make_persistent_id(egui::Id::new(salt));
    if tab.pages.is_empty() || tab.thumbnail_page == Some((tab.page, id)) {
        return area;
    }
    organizer.follow_reading_page(tab, tab.thumbnail_page.map(|(page, _)| page));
    tab.thumbnail_page = Some((tab.page, id));

    // show_rows only creates visible thumbnails. Set the offset before it chooses
    // that range, so even Home/End or a distant page-number jump can be revealed.
    let offset = egui::scroll_area::State::load(ui.ctx(), id).map_or(0., |state| state.offset.y);
    let top = tab.page as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y);
    let height = ui.available_height().max(0.);
    let bottom = top + ROW_HEIGHT.min(height);
    let offset = if top < offset {
        top
    } else if bottom > offset + height {
        bottom - height
    } else {
        offset
    };
    area.vertical_scroll_offset(offset.max(0.))
}
