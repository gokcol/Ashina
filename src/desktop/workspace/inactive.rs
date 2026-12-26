//! Automatic close is opt-in. Never replace, remove or write a PDF here.
use super::*;
use mypdf_milestone0::file_save;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(in crate::desktop) fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Policy {
    enabled: bool,
    days: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: false,
            days: 7,
        }
    }
}

struct Candidate {
    id: u64,
    path: PathBuf,
    hash: file_save::Fingerprint,
    last_used: u64,
}

pub(super) struct Tracker {
    pub(super) policy: Policy,
    active: Option<u64>,
    next_check: Option<Instant>,
    verified: Option<mpsc::Receiver<Candidate>>,
}

impl Tracker {
    pub(super) fn new(mut policy: Policy) -> Self {
        policy.days = policy.days.max(1);
        Self {
            policy,
            active: None,
            next_check: None,
            verified: None,
        }
    }

    pub(super) fn settings(&mut self, ui: &mut egui::Ui) {
        let previous = self.policy;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.policy.enabled, "Close inactive saved tabs after");
            ui.add_enabled(
                self.policy.enabled,
                egui::DragValue::new(&mut self.policy.days).range(1..=u64::MAX),
            );
            ui.label(if self.policy.days == 1 { "day" } else { "days" });
        });
        ui.weak("Active tabs and unsaved changes stay open. Files remain on disk.");
        if self.policy != previous {
            self.verified = None;
            self.next_check = None;
        }
    }
}

impl Viewer {
    fn idle_and_saved(&self, tab: &Tab, now: u64) -> bool {
        let policy = self.workspace.inactive.policy;
        policy.enabled
            && now.saturating_sub(tab.last_used) / 86_400 >= policy.days.max(1)
            && self.tabs.get(self.active).is_none_or(|t| t.id != tab.id)
            && tab.has_destination
            && tab.path.is_absolute()
            && tab.error.is_none()
            && tab.bytes.is_some()
            && tab.session.is_some()
            && !self.document_needs_save(tab)
            && self.content.pending_text() != Some(tab.id)
            && !self.table.has_editor(tab.id)
            && !self.has_unfinished_shape(tab.id)
    }

    pub(in crate::desktop) fn update_tab_activity(&mut self, ctx: &egui::Context) {
        let active = self.tabs.get(self.active).map(|t| t.id);
        let tracker = &mut self.workspace.inactive;
        if tracker.active != active || self.exit_approved {
            let now = timestamp();
            for tab in &mut self.tabs {
                if Some(tab.id) == active || Some(tab.id) == tracker.active {
                    tab.last_used = now;
                }
            }
            tracker.active = active;
        }
        if !tracker.policy.enabled || self.exit_approved {
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(60));
        if self.save_batch.is_some()
            || self.close_intent.is_some()
            || self.close_after_save.is_some()
            || self.saving_tab.is_some()
            || self.organizer.busy
            || self.content.busy
            || self.editor.asset_busy
            || self.signature_busy
            || self.digital.busy
            || self.comparison.is_some()
            || self.digital.open
            || self.workspace.options
            || self.workflow_owns_input()
            || ctx.input(|i| i.pointer.any_down())
        {
            return;
        }
        let tracker = &mut self.workspace.inactive;
        if let Some(rx) = &tracker.verified {
            match rx.try_recv() {
                Ok(candidate) => {
                    self.close_verified(candidate, timestamp());
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => tracker.verified = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            return;
        }
        let instant = Instant::now();
        if tracker.next_check.is_some_and(|next| next > instant) {
            return;
        }
        tracker.next_check = Some(instant + Duration::from_secs(60));
        let now = timestamp();
        let candidates: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| self.idle_and_saved(t, now))
            .filter_map(|t| {
                Some(Candidate {
                    id: t.id,
                    path: t.path.clone(),
                    hash: t.disk_fingerprint?,
                    last_used: t.last_used,
                })
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        // Check providers and network volumes off the UI thread. An unavailable
        // file or a change by another application keeps the local copy open.
        let (tx, rx) = mpsc::channel();
        self.workspace.inactive.verified = Some(rx);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            for candidate in candidates {
                if file_save::existing(&candidate.path).ok().flatten() == Some(candidate.hash) {
                    if tx.send(candidate).is_err() {
                        break;
                    }
                    wake.request_repaint();
                }
            }
            drop(tx);
            wake.request_repaint();
        });
    }

    fn close_verified(&mut self, candidate: Candidate, now: u64) {
        if let Some(index) = self.tabs.iter().position(|t| {
            t.id == candidate.id
                && t.last_used == candidate.last_used
                && t.path == candidate.path
                && t.disk_fingerprint == Some(candidate.hash)
                && self.idle_and_saved(t, now)
        }) {
            self.remove_tab(index, true);
            self.workspace.invalidate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mypdf_milestone0::annotations::{Annotation, Kind};
    const DAY: u64 = 86_400;

    fn documents(count: usize) -> (tempfile::TempDir, Viewer, egui::Context) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        let pdf = mypdf_milestone0::convert::blank(420., 594.).unwrap();
        for n in 0..count {
            let path = dir.path().join(format!("document-{n}.pdf"));
            std::fs::write(&path, &pdf).unwrap();
            app.open(path, &ctx);
        }
        wait_for_documents(&mut app, &ctx);
        for t in &mut app.tabs {
            t.last_used = timestamp() - 9 * DAY;
        }
        (dir, app, ctx)
    }

    fn wait_for_documents(app: &mut Viewer, ctx: &egui::Context) {
        let start = Instant::now();
        while app.tabs.iter().any(|t| t.session.is_none()) {
            app.events(ctx);
            assert!(start.elapsed().as_secs() < 15);
            std::thread::sleep(Duration::from_millis(1));
        }
        app.update_tab_activity(ctx);
    }

    #[test]
    fn restored_inactivity_survives_restart_and_legacy_tabs_get_a_fresh_start() {
        let (_dir, mut app, ctx) = documents(3);
        app.workspace.inactive.policy.enabled = true;
        app.remember_workspace(&ctx);
        let mut json: serde_json::Value =
            preferences::load(&app.workspace.root, "workspace.json").unwrap();
        json["tabs"][1].as_object_mut().unwrap().remove("last_used");
        let saved: Saved = serde_json::from_value(json).unwrap();
        let old = saved.tabs[0].last_used;
        let mut restored = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        restored.workspace.inactive = Tracker::new(saved.inactive);
        restored.workspace.saved = saved;
        restored.restore_workspace(&ctx);
        assert_eq!(restored.tabs.len(), 3);
        wait_for_documents(&mut restored, &ctx);
        let now = timestamp();
        assert_eq!(restored.tabs[0].last_used, old);
        assert!(restored.idle_and_saved(&restored.tabs[0], now));
        assert!(!restored.idle_and_saved(&restored.tabs[1], now));
        assert!(!restored.idle_and_saved(&restored.tabs[2], now));
        assert_eq!(restored.tabs[restored.active].path, app.tabs[2].path);
    }

    #[test]
    fn closing_is_opt_in_and_only_runs_after_whole_days() {
        let (_dir, mut app, ctx) = documents(2);
        let now = timestamp();
        app.tabs[0].last_used = now - DAY;
        assert!(!app.idle_and_saved(&app.tabs[0], now));
        let policy = &mut app.workspace.inactive.policy;
        policy.enabled = true;
        policy.days = 1;
        assert!(!app.idle_and_saved(&app.tabs[0], now - 1));
        assert!(app.idle_and_saved(&app.tabs[0], now));
        assert!(!app.idle_and_saved(&app.tabs[1], now));
        assert!(!app.idle_and_saved(&app.tabs[0], now - 2 * DAY));
        app.workspace.inactive.policy.days = u64::MAX;
        assert!(!app.idle_and_saved(&app.tabs[0], u64::MAX));
        app.workspace.inactive.policy.days = 3650;
        app.remember_workspace(&ctx);
        let saved: Saved = preferences::load(&app.workspace.root, "workspace.json").unwrap();
        assert_eq!(saved.tabs[0].last_used, now - DAY);
        assert!(saved.inactive.enabled);
        assert_eq!(saved.inactive.days, 3650);
        assert_eq!(
            Tracker::new(Policy {
                enabled: true,
                days: 0
            })
            .policy
            .days,
            1
        );
    }

    #[test]
    fn only_an_unchanged_saved_inactive_file_closes_and_can_be_reopened() {
        let (_dir, mut app, ctx) = documents(5);
        let closed = app.tabs[0].path.clone();
        let original = std::fs::read(&closed).unwrap();
        let dirty = app.tabs[1].id;
        app.tabs[1]
            .session
            .as_mut()
            .unwrap()
            .commit(vec![Annotation::new(
                0,
                [20., 20., 40., 40.],
                Kind::Rectangle,
                Default::default(),
            )])
            .unwrap();
        std::fs::write(&app.tabs[2].path, b"external change").unwrap();
        std::fs::remove_file(&app.tabs[3].path).unwrap();
        app.new_blank(&ctx);
        app.tabs.last_mut().unwrap().last_used = timestamp() - 30 * DAY;
        let active = app.tabs[app.active].id;
        app.tabs[4].last_used = timestamp();
        app.workspace.inactive.policy.enabled = true;
        app.update_tab_activity(&ctx);
        let start = Instant::now();
        while app.workspace.inactive.verified.is_some() {
            app.update_tab_activity(&ctx);
            assert!(start.elapsed().as_secs() < 15);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(app.tabs.len(), 5);
        assert_eq!(app.tabs[app.active].id, active);
        assert_eq!(app.tabs[0].id, dirty);
        assert!(app.document_needs_save(&app.tabs[0]));
        assert_eq!(std::fs::read(&closed).unwrap(), original);
        assert_eq!(app.workspace.closed.len(), 1);
        app.reopen_closed(&ctx);
        assert_eq!(app.tabs[app.active].path, closed);
        assert!(app.tabs[app.active].last_used > timestamp() - DAY);
    }

    #[test]
    fn a_visit_or_an_edit_during_verification_cancels_removal() {
        let (_dir, mut app, ctx) = documents(3);
        app.workspace.inactive.policy.enabled = true;
        let candidates: Vec<_> = app
            .tabs
            .iter()
            .take(2)
            .map(|t| Candidate {
                id: t.id,
                path: t.path.clone(),
                hash: t.disk_fingerprint.unwrap(),
                last_used: t.last_used,
            })
            .collect();
        app.active = 0;
        app.update_tab_activity(&ctx);
        app.active = 2;
        app.update_tab_activity(&ctx);
        app.tabs[1].session.as_mut().unwrap().mark_unsaved();
        for c in candidates {
            app.close_verified(c, timestamp());
        }
        assert_eq!(app.tabs.len(), 3);
    }
}
