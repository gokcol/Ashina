//! Idle policies apply only to disposable render data. A sleeping tab keeps
//! its immutable source, text index, view, edits, undo stack and save baseline.
use super::*;
use std::time::{Duration, Instant};

mod diagnostics;

const QUIET: Duration = Duration::from_secs(8);
const SLEEP: Duration = Duration::from_secs(12);

#[derive(Default)]
pub(super) struct Activity {
    view: Option<(u64, usize, f32)>,
    deadline: Option<Instant>,
    pub(super) idle: bool,
    pub(super) performance: Option<diagnostics::Snapshot>,
}

#[derive(Default)]
pub(super) enum Visibility {
    #[default]
    Visible,
    Hidden(Instant),
    Sleeping,
}

impl Tab {
    fn sleep(&mut self) {
        // One already rendered page gives immediate feedback on return. It
        // still participates in normal global LRU eviction. Don't render a
        // new preview just to put a tab to sleep.
        let keep = self
            .rasters
            .iter()
            .filter(|(key, _)| key.page == self.page && !key.thumbnail)
            .max_by_key(|(key, raster)| (raster.used, key.scale))
            .map(|(key, _)| *key);
        self.rasters.retain(|key, _| Some(*key) == keep);
        self.stale.clear();
        self.raster_bytes = None;
        self.turn_animation = None;
        self.turn_prefetch = None;
        self.worker.release_render_cache();
        self.visibility = Visibility::Sleeping;
    }

    fn update_visibility(&mut self, visible: bool, now: Instant) -> Option<Instant> {
        if visible {
            self.visibility = Visibility::Visible;
            return None;
        }
        let until = match self.visibility {
            Visibility::Visible => {
                self.visibility = Visibility::Hidden(now + SLEEP);
                now + SLEEP
            }
            Visibility::Hidden(until) => until,
            Visibility::Sleeping => return None,
        };
        if now < until {
            return Some(until);
        }
        if self.pending.is_empty() && self.index_done {
            // A pending worker result will wake the UI and retry this step.
            self.sleep();
        }
        None
    }
}

impl Viewer {
    pub(super) fn prepare_memory(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        let view = self
            .tabs
            .get(self.active)
            .filter(|_| !self.home.visible)
            .map(|tab| (tab.id, tab.page, tab.scale));
        let busy = ctx.input(|i| {
            !i.events.is_empty()
                || i.pointer.any_down()
                || i.smooth_scroll_delta != egui::Vec2::ZERO
        });
        if busy || self.memory.view != view || (!self.memory.idle && self.memory.deadline.is_none())
        {
            self.memory.view = view;
            self.memory.deadline = Some(now + QUIET);
            self.memory.idle = false;
        }
        if !self.home.visible {
            self.memory.performance = None;
        }
        let mut slept = false;
        let mut next_sleep = None;
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let visible = !self.home.visible
                && (i == self.active
                    || self
                        .comparison
                        .as_ref()
                        .is_some_and(|c| tab.id == c.older || tab.id == c.newer));
            let was_sleeping = matches!(tab.visibility, Visibility::Sleeping);
            if let Some(deadline) = tab.update_visibility(visible, now) {
                next_sleep = Some(deadline.min(next_sleep.unwrap_or(deadline)));
            }
            slept |= !was_sleeping && matches!(tab.visibility, Visibility::Sleeping);
        }
        // Schedule one wakeup even when many documents were opened at once.
        if let Some(until) = next_sleep {
            ctx.request_repaint_after(until - now);
        }
        if slept {
            self.trim_sleeping_rasters(CACHE_BUDGET / 2);
        }
        if let Some(until) = self.memory.deadline {
            if now < until {
                ctx.request_repaint_after(until - now);
            } else if self
                .tabs
                .iter()
                .any(|tab| matches!(tab.visibility, Visibility::Visible) && !tab.pending.is_empty())
            {
                // The last worker response requests a repaint.
                return false;
            } else {
                self.memory.deadline = None;
                self.memory.idle = true;
                return true;
            }
        }
        false
    }

    // Retain recent return pages first. Sleeping tabs share at most half
    // the normal cache budget. An oversized page still gets one warm slot.
    fn trim_sleeping_rasters(&mut self, budget: usize) {
        let mut sleeping: Vec<_> = self
            .tabs
            .iter_mut()
            .filter(|tab| matches!(tab.visibility, Visibility::Sleeping) && !tab.rasters.is_empty())
            .collect();
        sleeping.sort_unstable_by_key(|tab| {
            std::cmp::Reverse(tab.rasters.values().map(|r| r.used).max())
        });
        let mut left = budget;
        for (index, tab) in sleeping.into_iter().enumerate() {
            let bytes = tab.raster_storage();
            if index == 0 || bytes <= left {
                left = left.saturating_sub(bytes);
            } else {
                tab.rasters.clear();
                tab.raster_bytes = None;
            }
        }
    }

    /// Once, after painting a quiet frame, so visible textures remain live.
    pub(super) fn release_idle_memory(&mut self, ctx: &egui::Context) {
        if !self.home.visible
            && self.comparison.is_none()
            && self.editor.mode != editing::Mode::Pages
            && self.zen.is_none()
            && !ctx.memory(|m| m.top_modal_layer().is_some())
            && let Some(tab) = self.tabs.get_mut(self.active)
            && tab.document_view.is_some()
            && tab.turn_animation.is_none()
            && tab.turn_prefetch.is_none()
            && tab.pending.is_empty()
        {
            tab.rasters.retain(|_, raster| raster.used == self.tick);
            tab.stale.retain(|_, raster| raster.used == self.tick);
            tab.raster_bytes = None;
        }
        self.editor
            .release_hidden_artwork(ctx.cumulative_frame_nr());
        mypdf_milestone0::render_fonts::release_unused_fonts();
    }
}

#[cfg(target_os = "macos")]
pub(super) fn footprint() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::uninit();
    // SAFETY: the storage matches the requested version. Read only on success.
    unsafe {
        let result = libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V2,
            info.as_mut_ptr().cast(),
        );
        (result == 0).then(|| info.assume_init().ri_phys_footprint)
    }
}

#[cfg(windows)]
pub(super) fn footprint() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut info = std::mem::MaybeUninit::<PROCESS_MEMORY_COUNTERS>::uninit();
    // SAFETY: this is our own process and the buffer and byte count match.
    unsafe {
        let result = GetProcessMemoryInfo(
            GetCurrentProcess(),
            info.as_mut_ptr(),
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        );
        (result != 0).then(|| info.assume_init().WorkingSetSize as u64)
    }
}

#[cfg(target_os = "linux")]
pub(super) fn footprint() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(super) fn footprint() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_idle_keeps_visible_pages_and_recent_sleeping_tab() {
        let ctx = egui::Context::default();
        let mut app = Viewer::new(&eframe::CreationContext::_new_kittest(ctx.clone()), vec![]);
        for i in 0..3 {
            app.new_blank(&ctx);
            let tab = &mut app.tabs[i];
            tab.index_done = true;
            tab.document_view = Some((Rect::EVERYTHING, egui::Vec2::ZERO, 1.));
            for scale in [10, 20] {
                let texture = ctx.load_texture(
                    "memory test",
                    egui::ColorImage::filled([4, 4], Color32::WHITE),
                    Default::default(),
                );
                let key = RasterKey {
                    page: 0,
                    scale,
                    thumbnail: false,
                };
                tab.rasters.insert(
                    key,
                    Raster {
                        texture,
                        used: if scale == 20 { i as u64 + 2 } else { 1 },
                        bytes: 64,
                    },
                );
            }
            assert_eq!(tab.raster_storage(), 128);
        }
        app.tick = 4;
        let now = Instant::now();
        assert!(!app.prepare_memory(&ctx, now));
        assert!(!app.prepare_memory(&ctx, now + QUIET / 2));
        assert!(app.prepare_memory(&ctx, now + QUIET));
        app.release_idle_memory(&ctx);
        assert_eq!(app.tabs[2].raster_storage(), 64);
        assert_eq!(app.tabs[0].raster_storage(), 128);
        assert!(!app.prepare_memory(&ctx, now + SLEEP));
        app.trim_sleeping_rasters(64);
        assert_eq!(app.tabs[0].raster_storage(), 0);
        assert_eq!(app.tabs[1].raster_storage(), 64);
        assert_eq!(app.tabs[2].raster_storage(), 64);
        app.active = 1;
        assert!(!app.prepare_memory(&ctx, now + SLEEP));
        assert!(!app.memory.idle);
    }
}
