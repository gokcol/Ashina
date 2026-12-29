//! Short in-app summaries. The full release notes used for publishing stay in changelog.json.
use super::super::{Icon, theme, ui};
use eframe::egui::{self, RichText, vec2};
use mypdf_milestone0::updates::Edition;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    version: String,
    changes: Vec<Highlight>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Highlight {
    section: Section,
    #[serde(default)]
    audience: Audience,
    text: String,
}

#[derive(Deserialize, PartialEq)]
enum Section {
    New,
    Improved,
    Fixed,
}

#[derive(Default, Deserialize)]
enum Audience {
    #[default]
    Everyone,
    Windows,
    WindowsUpdates,
    MicrosoftStore,
}

impl Highlight {
    fn visible(&self, edition: Edition) -> bool {
        match self.audience {
            Audience::Everyone => true,
            Audience::Windows | Audience::WindowsUpdates => match edition {
                Edition::Direct => cfg!(windows),
                Edition::MicrosoftStore => true,
                Edition::Sideloaded => matches!(self.audience, Audience::Windows),
                Edition::MacAppStore => false,
            },
            Audience::MicrosoftStore => edition == Edition::MicrosoftStore,
        }
    }
}

static RELEASES: LazyLock<Vec<Release>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("highlights.json")).expect("validated release highlights")
});

fn sections(ui: &mut egui::Ui, release: &Release, edition: Edition) {
    for (section, title, icon) in [
        (Section::New, "New", Icon::Sparkle),
        (Section::Improved, "Improved", Icon::Settings),
        (Section::Fixed, "Fixed", Icon::Check),
    ] {
        let mut lines = release
            .changes
            .iter()
            .filter(|h| h.section == section && h.visible(edition))
            .peekable();
        if lines.peek().is_none() {
            continue;
        }
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
            ui.painter().rect_filled(tile, 7, theme::accent_soft());
            ui::draw_icon(ui.painter(), tile.shrink(4.), icon, theme::accent());
            ui::title(ui, title, 15.);
        });
        for line in lines {
            ui.horizontal_top(|ui| {
                let height = ui.text_style_height(&egui::TextStyle::Body);
                let (bullet, _) = ui.allocate_exact_size(vec2(24., height), egui::Sense::hover());
                ui.painter()
                    .circle_filled(bullet.center(), 2., theme::muted());
                ui.add(egui::Label::new(RichText::new(&line.text).color(theme::ink())).wrap());
            });
        }
        ui.add_space(4.);
    }
}

pub(super) fn show(ui: &mut egui::Ui, edition: Edition) {
    let Some((installed, history)) = RELEASES.split_first() else {
        return;
    };
    sections(ui, installed, edition);
    ui.separator();
    ui::title(ui, "Earlier releases", 14.);
    ui.scope(|ui| {
        // Keep the entire row clickable, including the space beyond the version.
        ui.visuals_mut().collapsing_header_frame = true;
        ui.spacing_mut().interact_size.y = ui::control_height();
        for release in history {
            if release.changes.iter().any(|h| h.visible(edition)) {
                egui::CollapsingHeader::new(format!("Version {}", release.version))
                    .id_salt(("ashina_release", &release.version))
                    .show_unindented(ui, |ui| sections(ui, release, edition));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_cover_the_installed_release_and_recent_changelog_in_order() {
        let log = mypdf_milestone0::updates::changelog();
        assert!(RELEASES.len() > 1 && RELEASES.len() <= log.releases.len());
        assert_eq!(RELEASES[0].version, env!("CARGO_PKG_VERSION"));
        for (brief, full) in RELEASES.iter().zip(log.releases) {
            assert_eq!(brief.version, full.version);
            assert!(!brief.changes.is_empty());
            for change in &brief.changes {
                assert!(!change.text.trim().is_empty());
            }
        }
    }

    #[test]
    fn store_specific_notes_are_only_shown_to_their_audience() {
        for edition in [
            Edition::Direct,
            Edition::Sideloaded,
            Edition::MacAppStore,
            Edition::MicrosoftStore,
        ] {
            assert!(RELEASES[0].changes.iter().any(|h| h.visible(edition)));
            let mut lines = RELEASES
                .iter()
                .flat_map(|r| &r.changes)
                .filter(|h| h.visible(edition));
            assert_eq!(
                lines.clone().any(|h| h.text.contains("Microsoft Store")),
                edition == Edition::MicrosoftStore
            );
            if edition == Edition::MacAppStore {
                assert!(lines.all(|h| matches!(h.audience, Audience::Everyone)));
            }
        }
    }

    #[test]
    fn offline_history_starts_collapsed_and_opens_from_the_keyboard() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.style_mut(|style| {
            style.animation_time = 0.;
            for font in style.text_styles.values_mut() {
                font.size *= 1.35;
            }
        });
        let edition = Edition::MacAppStore;
        let frame = |events| {
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(260.);
                            show(ui, edition);
                            assert!(ui.min_rect().width() <= 261.);
                        });
                    });
                },
            );
            assert!(out.platform_output.commands.is_empty());
            out.platform_output.accesskit_update.unwrap().nodes
        };
        let press = |key| {
            frame(
                [true, false]
                    .map(|pressed| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                    .to_vec(),
            );
        };
        let (previous, line) = RELEASES[1..]
            .iter()
            .find_map(|r| {
                r.changes
                    .iter()
                    .find(|h| h.visible(edition))
                    .map(|h| (r, h))
            })
            .expect("at least one previous release on Mac");
        let label = format!("Version {}", previous.version);
        let text = line.text.as_str();
        let closed = frame(vec![]);
        assert!(closed.iter().any(|(_, n)| n.label() == Some(&label)));
        assert!(!closed.iter().any(|(_, n)| n.value() == Some(text)));
        press(egui::Key::Tab);
        frame(vec![]);
        press(egui::Key::Enter);
        assert!(frame(vec![]).iter().any(|(_, n)| n.value() == Some(text)));
    }
}
