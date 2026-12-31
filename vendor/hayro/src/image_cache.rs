//! Document-local reuse of decoded samples and finished raster images.
//! No compressed source, page bitmap, clip, blend or page position is retained.

use crate::hayro_syntax::object::ObjectIdentifier;
use hayro_interpret::ImageData;
use kurbo::Affine;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use vello_cpu::Pixmap;
use vello_cpu::peniko::ImageQuality;

const MIB: usize = 1024 * 1024;
const PER_IMAGE: usize = 4 * MIB;
const PER_DOCUMENT: usize = 8 * MIB;
const PROCESS: usize = 32 * MIB;
const MAX_ENTRIES: usize = 16;
const HISTORY: usize = 32;
static RETAINED: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    document: usize,
    id: ObjectIdentifier,
    linear: [u64; 4],
    interpolate: bool,
}

impl Key {
    fn same_source(&self, other: &Self) -> bool {
        self.document == other.document && self.id == other.id
    }

    pub(crate) fn new(
        document: usize,
        id: ObjectIdentifier,
        transform: Affine,
        interpolate: bool,
    ) -> Self {
        let [a, b, c, d, _, _] = transform.as_coeffs();
        Self {
            document,
            id,
            linear: [a, b, c, d].map(f64::to_bits),
            interpolate,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Prepared {
    pub(crate) pixels: Arc<Pixmap>,
    pub(crate) quality: ImageQuality,
    pub(crate) resize: Affine,
    pub(crate) decode: Affine,
}

enum Pixels {
    Prepared(Prepared),
    Samples(Arc<ImageData>),
}

struct Entry {
    key: Key,
    pixels: Pixels,
    bytes: usize,
}

impl Drop for Entry {
    fn drop(&mut self) {
        RETAINED.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct State {
    recent: VecDeque<Key>,
    entries: VecDeque<Entry>,
    bytes: usize,
    hits: usize,
}

impl State {
    fn hit(&mut self, select: impl Fn(&Entry) -> Option<Lookup>) -> Option<Lookup> {
        let (i, result) = self
            .entries
            .iter()
            .enumerate()
            .find_map(|(i, entry)| select(entry).map(|value| (i, value)))?;
        let entry = self.entries.remove(i).unwrap();
        self.entries.push_back(entry);
        self.hits += 1;
        Some(result)
    }
}

/// A bounded cache for one immutable PDF. Never share between documents or revisions.
/// Clones share a single allocation. Dropping the last handle releases the pixels.
#[derive(Clone, Default)]
pub struct ImageCache(Arc<Mutex<State>>);

pub(crate) enum Lookup {
    Miss,
    Admit,
    AdmitSamples,
    Resample {
        samples: Arc<ImageData>,
        admit: bool,
    },
    Hit(Prepared),
}

impl ImageCache {
    /// Bytes of retained pixel buffers (including unused vector capacity) and hits.
    pub fn usage(&self) -> (usize, usize) {
        let state = self.0.lock().unwrap();
        (state.bytes, state.hits)
    }

    pub(crate) fn lookup(&self, key: Key) -> Lookup {
        let mut state = self.0.lock().unwrap();
        if let Some(hit) = state.hit(|e| match &e.pixels {
            Pixels::Prepared(image) if e.key == key => Some(Lookup::Hit(image.clone())),
            _ => None,
        }) {
            return hit;
        }
        let admit = state.recent.contains(&key);
        // A thumbnail and one full page are normal during a sequential read.
        // Wait for a third distinct transform before retaining decoded samples.
        let zooming = !admit
            && state
                .recent
                .iter()
                .filter(|k| k.same_source(&key))
                .nth(1)
                .is_some();
        if !admit {
            if state.recent.len() == HISTORY {
                state.recent.pop_front();
            }
            state.recent.push_back(key);
        }
        // A new size needs the original samples, never a scaled preview.
        // Promote a repeated size to a prepared image just as on a cold draw.
        if let Some(hit) = state.hit(|e| match &e.pixels {
            Pixels::Samples(samples) if e.key.same_source(&key) => Some(Lookup::Resample {
                samples: samples.clone(),
                admit,
            }),
            _ => None,
        }) {
            return hit;
        }
        if admit {
            Lookup::Admit
        } else if zooming {
            Lookup::AdmitSamples
        } else {
            // A sequential scan of unrelated pages retains zero pixels.
            Lookup::Miss
        }
    }

    pub(crate) fn insert(&self, key: Key, image: Prepared) {
        let bytes = image.pixels.capacity().saturating_mul(4);
        self.retain(key, Pixels::Prepared(image), bytes);
    }

    pub(crate) fn insert_samples(&self, key: Key, image: ImageData) -> Arc<ImageData> {
        let bytes = match &image {
            ImageData::Rgb(rgb) => rgb.data.capacity(),
            ImageData::Luma(gray) => gray.data.capacity(),
        };
        let samples = Arc::new(image);
        self.retain(key, Pixels::Samples(samples.clone()), bytes);
        samples
    }

    fn retain(&self, key: Key, pixels: Pixels, bytes: usize) {
        if bytes == 0 || bytes > PER_IMAGE {
            return;
        }
        let mut state = self.0.lock().unwrap();
        if state.entries.iter().any(|e| match (&e.pixels, &pixels) {
            (Pixels::Prepared(_), Pixels::Prepared(_)) => e.key == key,
            (Pixels::Samples(_), Pixels::Samples(_)) => e.key.same_source(&key),
            _ => false,
        }) {
            return;
        }
        while state.bytes + bytes > PER_DOCUMENT || state.entries.len() == MAX_ENTRIES {
            let oldest = state.entries.pop_front().unwrap();
            state.bytes -= oldest.bytes;
        }
        // Never lock another document. Under pressure, simply render normally.
        if RETAINED
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                (used + bytes <= PROCESS).then_some(used + bytes)
            })
            .is_ok()
        {
            state.entries.push_back(Entry { key, pixels, bytes });
            state.bytes += bytes;
        }
    }
}
