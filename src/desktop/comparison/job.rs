use super::*;
use mypdf_milestone0::{
    annotations,
    compare::{self, visual},
};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Snapshot {
    text: Vec<Option<Arc<PageText>>>,
    bytes: Option<Arc<[u8]>>,
    edits: Option<Vec<annotations::Annotation>>,
}

impl Snapshot {
    fn take(tab: &Tab, mode: Mode) -> Self {
        let session = tab.session.as_ref();
        Self {
            text: if mode == Mode::Visual {
                vec![]
            } else {
                tab.text.clone()
            },
            bytes: session
                .map(|s| s.source.clone())
                .or_else(|| tab.bytes.clone()),
            edits: session
                .filter(|s| mode != Mode::Text && s.revision() != 0)
                .map(|s| s.annotations.clone()),
        }
    }
    fn document(&self) -> anyhow::Result<visual::Document> {
        let bytes = self
            .bytes
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("The document is unavailable"))?;
        if let Some(edits) = &self.edits {
            visual::Document::new(&annotations::export(bytes, edits)?)
        } else {
            visual::Document::new(bytes)
        }
    }
    fn text(self) -> Vec<PageText> {
        self.text
            .into_iter()
            .map(|v| v.as_deref().cloned().unwrap_or_default())
            .collect()
    }
}

pub(super) struct Job {
    rx: mpsc::Receiver<Result<Vec<Change>, String>>,
    progress: Arc<AtomicUsize>,
}
// A word substitution also changes pixels. Omit only regions wholly
// covered by a changed word on either side. Keep whole pages, formatting
// changes elsewhere, and any additional graphics as separate results.
fn combine(mut images: Vec<Change>, text: Vec<Change>) -> Vec<Change> {
    let mut words = HashMap::new();
    for change in &text {
        for (side, runs) in [(0, &change.old), (1, &change.new)] {
            for w in runs {
                words
                    .entry((side, w.page))
                    .or_insert_with(Vec::new)
                    .push(w.rect);
            }
        }
    }
    images.retain(|image| {
        let (Some(a), Some(b)) = (image.old_at, image.new_at) else {
            return true;
        };
        if a.1 != b.1 {
            return true;
        }
        ![(0, a), (1, b)]
            .into_iter()
            .any(|(side, (page, [x, y, r, b]))| {
                words.get(&(side, page)).is_some_and(|rects| {
                    rects.iter().any(|w| {
                        x >= w[0] - 2. && y >= w[1] - 2. && r <= w[2] + 2. && b <= w[3] + 2.
                    })
                })
            })
    });
    images.extend(text);
    images.sort_by(|a, b| {
        a.page().cmp(&b.page()).then_with(|| {
            let y = |c: &Change| c.new_at.or(c.old_at).map_or(0., |(_, r)| r[1]);
            y(a).total_cmp(&y(b))
        })
    });
    images
}
impl Job {
    pub(super) fn try_recv(&self) -> Result<Result<Vec<Change>, String>, mpsc::TryRecvError> {
        self.rx.try_recv()
    }
    pub(super) fn label(&self) -> String {
        match self.progress.load(Ordering::Relaxed) {
            0 => "Reading both versions…".into(),
            n => format!("Comparing page images…  {} / {}", n / 100000, n % 100000),
        }
    }
    pub(super) fn start(older: &Tab, newer: &Tab, mode: Mode, ctx: &egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let old = Snapshot::take(older, mode);
        let new = Snapshot::take(newer, mode);
        let progress = Arc::new(AtomicUsize::new(0));
        let weak = Arc::downgrade(&progress);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let run = || -> Result<Vec<Change>, String> {
                let changes = if mode != Mode::Text {
                    let a = old
                        .document()
                        .map_err(|e| format!("Could not prepare the older PDF. {e}"))?;
                    let b = new
                        .document()
                        .map_err(|e| format!("Could not prepare the newer PDF. {e}"))?;
                    visual::compare(&a, &b, |i, n| {
                        let Some(p) = weak.upgrade() else {
                            return false;
                        };
                        p.store((i + 1) * 100000 + n, Ordering::Relaxed);
                        wake.request_repaint();
                        true
                    })
                    .map_err(|e| format!("Could not compare page images. {e}"))?
                } else {
                    vec![]
                };
                if mode != Mode::Visual && weak.strong_count() > 0 {
                    let (a, b) = (old.text(), new.text());
                    if mode == Mode::Text || a.iter().chain(&b).any(|p| !p.text.trim().is_empty()) {
                        let text = compare::compare(&a, &b)?;
                        if mode == Mode::Text {
                            return Ok(text);
                        }
                        return Ok(combine(changes, text));
                    }
                }
                Ok(changes)
            };
            let _ = tx.send(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                    .unwrap_or_else(|_| Err("Ashina could not compare these documents.".into())),
            );
            wake.request_repaint();
        });
        Self { rx, progress }
    }
}
