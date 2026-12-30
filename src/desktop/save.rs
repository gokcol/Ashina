//! Save adopts the destination and tracks the version written to disk.
use super::*;

mod batch;
pub(super) use batch::{Batch, Purpose};

/// Unnamed new documents are dirty from open through first save. A damaged
/// file opened for inspection may need Save As but has no edits to lose.
pub(super) fn modified(tab: &Tab) -> bool {
    tab.unsaved_on_load || tab.session.as_ref().is_some_and(|s| s.dirty())
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) enum Intent {
    #[default]
    Automatic,
    As,
}
impl Intent {
    pub(super) fn destination(self, tab: &Tab) -> Option<PathBuf> {
        (self == Self::Automatic && tab.has_destination).then(|| tab.path.clone())
    }
}
pub(super) struct Completed {
    pub protection: Option<mypdf_milestone0::security::Protection>,
    pub path: PathBuf,
    pub id: u64,
    pub revision: u64,
    pub fingerprint: mypdf_milestone0::file_save::Fingerprint,
}
impl Viewer {
    pub(super) fn can_save_document(&self) -> bool {
        self.saving_tab.is_none()
            && !self.content.busy
            && !self.organizer.busy
            && !self.signature_busy
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.bytes.is_some())
    }

    /// Edits still owned by an editor are not in the session revision or its
    /// recovery snapshot yet. Use the same definition for tabs, Save and Share.
    pub(super) fn pending_document_edits(&self, tab: &Tab) -> bool {
        self.content.has_pending_text_change(tab.id)
            || self.content.queued_image_move() == Some(tab.id)
            || self.pending_form_edits(tab.id)
            || self.table.has_changes(tab.id)
            || self
                .editor
                .voice
                .pending_clip
                .as_ref()
                .is_some_and(|(id, _, _)| *id == tab.id)
            || (self.editor.voice.recorder.is_some()
                && self
                    .editor
                    .voice
                    .target
                    .as_ref()
                    .is_some_and(|(id, _)| *id == tab.id))
            || self.editor.draft.as_ref().is_some_and(|draft| {
                self.tabs.get(self.active).is_some_and(|t| t.id == tab.id)
                    && tab.selected_annotation.as_ref() == Some(&draft.id)
                    && tab.session.as_ref().is_some_and(|session| {
                        session
                            .annotations
                            .iter()
                            .any(|mark| mark.id == draft.id && mark != draft)
                    })
            })
    }

    pub(super) fn document_needs_save(&self, tab: &Tab) -> bool {
        tabs::dirty(tab) || self.pending_document_edits(tab)
    }

    /// Use the space already reserved for save status as a direct action.
    /// The caller dispatches the regular Save command, including its draft,
    /// conflict and first-save checks.
    pub(super) fn save_control(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let Some(session) = &tab.session else {
            return false;
        };
        if self.saving_tab == Some(tab.id) {
            ui.add(egui::Spinner::new().size(14.));
            ui.label(RichText::new("Saving…").size(12.).color(theme::muted()));
            return false;
        }
        let pending = self.pending_document_edits(tab);
        if !tabs::dirty(tab) && !pending {
            let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), egui::Sense::hover());
            ui::draw_icon(ui.painter(), rect, Icon::Check, theme::success());
            ui.label(RichText::new("Saved").size(12.).color(theme::muted()))
                .on_hover_text("No unsaved changes in this PDF.");
            return false;
        }
        let review_field = self.pending_form_edits(tab.id);
        let (icon, label) = if review_field {
            (Icon::Form, "Review field")
        } else if tab.has_destination {
            (Icon::Save, "Save changes")
        } else {
            (Icon::SaveAs, "Save PDF…")
        };
        let button = ActionButton::new(icon, label).primary();
        let compact = button.width(ui) > ui.available_width();
        let clicked = ui
            .add_enabled(
                self.can_save_document(),
                if compact {
                    button.compact().without_tooltip()
                } else {
                    button
                },
            )
            .on_hover_ui(|ui| {
                if review_field {
                    ui.label("Apply or discard the field changes before saving.");
                    return;
                }
                let shortcut = ui::shortcut_label(egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND,
                    egui::Key::S,
                ));
                ui.strong(format!("{label} · {shortcut}"));
                if pending {
                    ui.label("The current edit will be applied before saving.");
                } else {
                    ui.label(self.recovery.label(tab.id, session.revision()));
                }
                if tab.has_destination {
                    ui.label("Save updates this PDF. Use Save As for a separate copy.");
                } else {
                    ui.label("Choose a name and location for this PDF.");
                }
            })
            .clicked();
        if clicked && review_field {
            self.focus_pending_form_edits(tab.id);
            return false;
        }
        clicked
    }

    pub(super) fn finish_save(&mut self, saved: Completed) {
        // An on-disk snapshot must never be labelled "Last saved" after the
        // document has acquired a new baseline, even when the sides are swapped.
        if self
            .comparison
            .as_ref()
            .is_some_and(|c| c.saved.is_some() && (c.newer == saved.id || c.older == saved.id))
        {
            self.comparison = None;
        }
        let path = saved.path.canonicalize().unwrap_or(saved.path);
        self.home.remember(&path);
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == saved.id) {
            tab.last_used = workspace::timestamp();
            let protection_changed = match (&tab.protection, &saved.protection) {
                (None, None) => false,
                (Some(old), Some(new)) => !old.same_policy(new),
                _ => true,
            };
            tab.protection = saved.protection;
            tab.path = path;
            tab.has_destination = true;
            tab.disk_fingerprint = Some(saved.fingerprint);
            self.workspace.invalidate();
            tab.unsaved_on_load = false;
            if let Some(session) = &mut tab.session {
                // A newer edit made while saving remains dirty.
                session.mark_saved(saved.revision);
                // A save after Undo also ends the adjustment session for the redo stack.
                let through = if session.dirty() {
                    saved.revision
                } else {
                    u64::MAX
                };
                self.content.finish_image_save(saved.id, through);
            }
            let dirty_revision = tab
                .session
                .as_ref()
                .filter(|s| s.dirty())
                .map(|s| s.revision());
            if protection_changed {
                self.recovery.protection_changed(saved.id, dirty_revision);
            } else if dirty_revision.is_none() {
                self.recovery.clear(saved.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document() -> (tempfile::TempDir, Viewer, egui::Context) {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        app.open_memory(
            PathBuf::from("Untitled.pdf"),
            mypdf_milestone0::convert::blank(500., 700.).unwrap(),
            &ctx,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.tabs[0].session.is_none() && std::time::Instant::now() < deadline {
            app.events(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.tabs[0].session.is_some(), "new document loaded");
        (root, app, ctx)
    }
    #[test]
    fn first_save_adopts_identity_and_save_as_changes_it() {
        let (root, mut app, ctx) = document();
        let id = app.tabs[0].id;
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        let destination = root.path().join("Named.pdf");
        std::fs::write(&destination, app.tabs[0].bytes.as_ref().unwrap()).unwrap();
        assert_eq!(Intent::Automatic.destination(&app.tabs[0]), None);
        app.finish_save(Completed {
            protection: None,
            path: destination.clone(),
            id,
            revision,
            fingerprint: [0; 32],
        });
        assert_eq!(app.tabs[0].name(), "Named.pdf");
        assert!(!app.tabs[0].unsaved_on_load);
        assert!(!app.tabs[0].session.as_ref().unwrap().dirty());
        assert_eq!(
            Intent::Automatic.destination(&app.tabs[0]),
            Some(destination.canonicalize().unwrap())
        );
        assert_eq!(Intent::As.destination(&app.tabs[0]), None);
        let copy = root.path().join("Copy.pdf");
        std::fs::write(&copy, app.tabs[0].bytes.as_ref().unwrap()).unwrap();
        app.finish_save(Completed {
            protection: None,
            path: copy.clone(),
            id,
            revision,
            fingerprint: [1; 32],
        });
        assert_eq!(app.tabs[0].name(), "Copy.pdf");
        app.remember_workspace(&ctx);
        let saved: serde_json::Value = serde_json::from_slice(
            &std::fs::read(app.workspace.root.join("workspace.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            saved["tabs"][0]["path"],
            copy.canonicalize().unwrap().to_string_lossy().as_ref()
        );
    }
    #[test]
    fn completing_save_does_not_clear_newer_changes_or_switch_tabs() {
        let (root, mut app, ctx) = document();
        let id = app.tabs[0].id;
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        let mut marks = app.tabs[0].session.as_ref().unwrap().annotations.clone();
        marks.push(mypdf_milestone0::annotations::Annotation::new(
            0,
            [10., 10., 80., 80.],
            mypdf_milestone0::annotations::Kind::Rectangle,
            Default::default(),
        ));
        app.tabs[0].session.as_mut().unwrap().commit(marks).unwrap();
        let destination = root.path().join("Earlier revision.pdf");
        std::fs::write(&destination, app.tabs[0].bytes.as_ref().unwrap()).unwrap();
        app.new_blank(&ctx);
        let active_id = app.tabs[app.active].id;
        app.finish_save(Completed {
            protection: None,
            path: destination.clone(),
            id,
            revision,
            fingerprint: [0; 32],
        });
        assert!(app.tabs[0].session.as_ref().unwrap().dirty());
        assert_eq!(app.tabs[0].name(), "Earlier revision.pdf");
        assert_eq!(app.tabs[app.active].id, active_id);
    }
    #[test]
    fn busy_save_request_cannot_replace_deferred_save_as_intent() {
        let (_, mut app, ctx) = document();
        app.save_intent = Intent::As;
        app.content.after_text = Some(content::AfterText::Save(app.tabs[0].id, Intent::As));
        app.content.busy = true;
        app.action("save", &ctx);
        assert_eq!(app.save_intent, Intent::As);
        assert!(matches!(
            app.content.after_text,
            Some(content::AfterText::Save(_, Intent::As))
        ));
    }
    fn wait_save(app: &mut Viewer, ctx: &egui::Context) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.saving_tab.is_some() && std::time::Instant::now() < deadline {
            app.events(ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.saving_tab.is_none());
    }
    #[test]
    fn missing_open_hash_never_silently_adopts_an_external_replacement() {
        let (dir, mut app, ctx) = document();
        let path = dir.path().join("missing-baseline.pdf");
        std::fs::write(&path, b"external version").unwrap();
        let tab = &mut app.tabs[0];
        tab.has_destination = true;
        tab.path = path.clone();
        tab.disk_fingerprint = None;
        tab.session.as_mut().unwrap().mark_unsaved();
        app.action("save", &ctx);
        assert!(app.saving_tab.is_none());
        assert!(
            app.status
                .as_ref()
                .is_some_and(|(msg, error)| *error && msg.contains("Save As"))
        );
        assert_eq!(std::fs::read(path).unwrap(), b"external version");
        assert!(app.tabs[0].session.as_ref().unwrap().dirty());
    }

    #[test]
    fn save_command_updates_existing_file_repeatedly_without_a_dialog_and_detects_conflicts() {
        let (root, mut app, ctx) = document();
        let id = app.tabs[0].id;
        let path = root.path().join("Daily.pdf");
        let source = app.tabs[0].bytes.clone().unwrap();
        let fingerprint = mypdf_milestone0::file_save::write(&path, &source, None).unwrap();
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        app.finish_save(Completed {
            protection: None,
            path: path.clone(),
            id,
            revision,
            fingerprint,
        });
        for count in 1..=2 {
            let session = app.tabs[0].session.as_mut().unwrap();
            let mut marks = session.annotations.clone();
            marks.push(mypdf_milestone0::annotations::Annotation::new(
                0,
                [10., count as f32 * 40., 80., count as f32 * 40. + 25.],
                mypdf_milestone0::annotations::Kind::Rectangle,
                Default::default(),
            ));
            session.commit(marks).unwrap();
            if count == 1 {
                app.action("save", &ctx);
            } else {
                let _ = ctx.run(
                    egui::RawInput {
                        events: vec![egui::Event::Key {
                            key: egui::Key::S,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::COMMAND,
                        }],
                        ..Default::default()
                    },
                    |ctx| app.shortcuts(ctx),
                );
            }
            wait_save(&mut app, &ctx);
            assert_eq!(
                app.status.as_ref().map(|s| s.1),
                Some(false),
                "{:?}",
                app.status
            );
            assert_eq!(app.tabs[0].name(), "Daily.pdf");
            assert!(!app.tabs[0].session.as_ref().unwrap().dirty());
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(
                mypdf_milestone0::annotations::load(&lopdf::Document::load_mem(&bytes).unwrap())
                    .len(),
                count
            );
        }
        std::fs::write(&path, b"another application's edits").unwrap();
        app.tabs[0].session.as_mut().unwrap().mark_unsaved();
        app.action("save", &ctx);
        wait_save(&mut app, &ctx);
        assert!(app.status.as_ref().unwrap().0.contains("changed outside"));
        assert!(app.tabs[0].session.as_ref().unwrap().dirty());
        assert_eq!(std::fs::read(path).unwrap(), b"another application's edits");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }
    #[tokio::test]
    async fn save_signed_edits_preserves_signature_and_protected_saves_keep_password() {
        use mypdf_milestone0::{identity, security, signing};
        let (root, mut app, ctx) = document();
        let original = app.tabs[0].session.as_ref().unwrap().source.clone();
        let created = identity::create("Save test", "test-only-pass", true).unwrap();
        let signer = identity::FileSigner::load(&created.pkcs12, "test-only-pass", None).unwrap();
        let signed = signing::sign(&original, &signer, "SaveTest", false)
            .await
            .unwrap();
        let path = root.path().join("Signed.pdf");
        std::fs::write(&path, &signed).unwrap();
        let id = app.tabs[0].id;
        let revision = app.tabs[0].session.as_ref().unwrap().revision();
        app.finish_save(Completed {
            protection: None,
            path: path.clone(),
            id,
            revision,
            fingerprint: mypdf_milestone0::file_save::fingerprint(&signed),
        });
        mypdf_milestone0::signature_edit::unlock(&signed).unwrap();
        let marks =
            mypdf_milestone0::annotations::load(&lopdf::Document::load_mem(&signed).unwrap());
        app.tabs[0].session = Some(mypdf_milestone0::annotations::Session::new(
            signed.clone().into(),
            marks,
            true,
        ));
        app.tabs[0].signed_original = Some(signed.clone().into());
        for count in 1..=3 {
            use mypdf_milestone0::annotations::{self, Annotation, Kind};
            let session = app.tabs[0].session.as_mut().unwrap();
            let mut marks = session.annotations.clone();
            let top = 30. * count as f32;
            marks.push(Annotation::new(
                0,
                [10., top, 80., top + 20.],
                Kind::Rectangle,
                Default::default(),
            ));
            session.commit(marks.clone()).unwrap();
            app.action("save", &ctx);
            wait_save(&mut app, &ctx);
            assert!(!app.status.as_ref().unwrap().1, "{:?}", app.status);
            let saved = std::fs::read(&path).unwrap();
            assert!(saved.starts_with(&signed));
            let report = signing::verify(&saved, None).unwrap();
            assert_eq!(report.len(), 1);
            assert!(report[0].crypto_valid && report[0].digest_matches);
            assert_eq!(
                annotations::load(&lopdf::Document::load_mem(&saved).unwrap()),
                marks
            );
        }
        // The decrypted editing source must never replace the protected file.
        let encrypted = security::protect(&original, "test-only-pass").unwrap();
        std::fs::write(&path, &encrypted).unwrap();
        app.tabs[0].disk_fingerprint = Some(mypdf_milestone0::file_save::fingerprint(&encrypted));
        app.tabs[0].signed_original = None;
        app.tabs[0].session = Some(mypdf_milestone0::annotations::Session::new(
            original.clone(),
            vec![],
            true,
        ));
        app.tabs[0].protection = Some(
            security::open(encrypted.into(), "test-only-pass")
                .unwrap()
                .protection()
                .clone(),
        );
        app.action("save", &ctx);
        wait_save(&mut app, &ctx);
        assert!(!app.status.as_ref().unwrap().1, "{:?}", app.status);
        let saved = std::fs::read(path).unwrap();
        assert!(security::unlock(&saved, "wrong").is_err());
        assert!(security::unlock(&saved, "test-only-pass").is_ok());
    }
}
