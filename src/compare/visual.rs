//! Page appearance comparison. Match inserted/removed pages using small
//! fingerprints, then check every aligned pair independently at reading scale.
//! No OCR, text extraction or document writes are needed for scans.
use super::{Change, Kind, Op, diff};
use crate::viewer::{PageRenderer, PageSize};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};

pub struct Document {
    renderer: PageRenderer,
    sizes: Vec<PageSize>,
}
impl Document {
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let renderer = PageRenderer::new(bytes)?;
        let sizes: Vec<_> = renderer.page_sizes().take(10001).collect();
        ensure!(
            (1..=10000).contains(&sizes.len())
                && sizes.iter().all(|p| [p.width, p.height]
                    .iter()
                    .all(|v| (1.0..=100000.).contains(v))),
            "Unsupported page dimensions or page count"
        );
        Ok(Self { renderer, sizes })
    }
    fn anchors(&self, advance: &mut impl FnMut() -> Result<()>) -> Result<Vec<[u8; 32]>> {
        let mut renderer = self.renderer.batch();
        self.sizes
            .iter()
            .enumerate()
            .map(|(i, p)| {
                advance()?;
                let (_, rgba) = renderer.render(i, (160. / p.width.max(p.height)).min(1.))?;
                Ok(Sha256::new()
                    .chain_update(p.width.to_le_bytes())
                    .chain_update(p.height.to_le_bytes())
                    .chain_update(&rgba)
                    .finalize()
                    .into())
            })
            .collect()
    }
    fn whole(&self, i: usize) -> (usize, [f32; 4]) {
        let size = self.sizes[i];
        (i, [0., 0., size.width, size.height])
    }
}

type Pair = (Option<usize>, Option<usize>);
fn aligned(a: &[[u8; 32]], b: &[[u8; 32]]) -> Vec<Pair> {
    let mut result = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut gap = |i: usize, j: usize| {
        for n in 0..(i - old).max(j - new) {
            result.push((
                (old + n < i).then_some(old + n),
                (new + n < j).then_some(new + n),
            ));
        }
        old = i;
        new = j;
    };
    if let Some(script) = diff(a, b, 512) {
        let (mut i, mut j) = (0, 0);
        for op in script {
            match op {
                Op::Same => {
                    gap(i, j);
                    i += 1;
                    j += 1;
                    gap(i, j);
                }
                Op::Delete => i += 1,
                Op::Insert => j += 1,
            }
        }
    }
    gap(a.len(), b.len());
    result
}

#[derive(Clone, Copy)]
struct Region {
    bounds: [usize; 4],
    added: bool,
    removed: bool,
}
impl Region {
    fn merge(&mut self, b: Self) {
        self.added |= b.added;
        self.removed |= b.removed;
        for d in 0..2 {
            self.bounds[d] = self.bounds[d].min(b.bounds[d]);
            self.bounds[d + 2] = self.bounds[d + 2].max(b.bounds[d + 2]);
        }
    }
    fn kind(&self) -> Kind {
        match (self.added, self.removed) {
            (true, false) => Kind::Added,
            (false, true) => Kind::Removed,
            _ => Kind::Changed,
        }
    }
}

// Tiles connect neighbouring changed pixels into clickable regions without
// allocating a second page-sized bitmap. Keep exact bounds inside the tiles.
fn regions([w, h]: [usize; 2], old: &[u8], new: &[u8]) -> Vec<Region> {
    const TILE: usize = 12;
    let cols = w.div_ceil(TILE);
    let rows = h.div_ceil(TILE);
    let mut tiles = vec![None::<Region>; cols * rows];
    for (i, (a, b)) in old.chunks_exact(4).zip(new.chunks_exact(4)).enumerate() {
        if (0..3).all(|d| a[d].abs_diff(b[d]) <= 12) {
            continue;
        }
        let x = i % w;
        let y = i / w;
        let pixel = Region {
            bounds: [x, y, x + 1, y + 1],
            added: b[..3].iter().any(|&v| v < 243),
            removed: a[..3].iter().any(|&v| v < 243),
        };
        let cell = &mut tiles[(y / TILE) * cols + x / TILE];
        if let Some(tile) = cell {
            tile.merge(pixel);
        } else {
            *cell = Some(pixel);
        }
    }
    let mut result = Vec::new();
    let mut stack = Vec::new();
    for start in 0..tiles.len() {
        let Some(mut r) = tiles[start].take() else {
            continue;
        };
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (cx, cy) = (i % cols, i / cols);
            for y in cy.saturating_sub(1)..=(cy + 1).min(rows - 1) {
                for x in cx.saturating_sub(1)..=(cx + 1).min(cols - 1) {
                    let index = y * cols + x;
                    if let Some(next) = tiles[index].take() {
                        r.merge(next);
                        stack.push(index);
                    }
                }
            }
        }
        result.push(r);
    }
    // A noisy rescan can contain thousands of tiny disconnected marks.
    if result.len() > 96 {
        let mut all = result[0];
        for r in &result[1..] {
            all.merge(*r);
        }
        return vec![all];
    }
    result
}

/// Return page locations in PDF points. Returning false from the progress
/// callback cancels the job between pages.
pub fn compare(
    old: &Document,
    new: &Document,
    mut progress: impl FnMut(usize, usize) -> bool,
) -> Result<Vec<Change>> {
    let (a, b) = (old.sizes.len(), new.sizes.len());
    let pairs = if a == b {
        (0..a).map(|i| (Some(i), Some(i))).collect::<Vec<_>>()
    } else {
        let mut n = 0;
        let mut tick = || {
            ensure!(progress(n, a + b), "Comparison cancelled");
            n += 1;
            Ok(())
        };
        aligned(&old.anchors(&mut tick)?, &new.anchors(&mut tick)?)
    };
    let mut changes = vec![];
    let mut before = old.renderer.batch();
    let mut after = new.renderer.batch();
    for (n, &(i, j)) in pairs.iter().enumerate() {
        ensure!(progress(n, pairs.len()), "Comparison cancelled");
        let whole = |kind| Change {
            kind,
            old: vec![],
            new: vec![],
            old_at: i.map(|p| old.whole(p)),
            new_at: j.map(|p| new.whole(p)),
        };
        match (i, j) {
            (Some(i), Some(j)) if old.sizes[i] == new.sizes[j] => {
                let p = old.sizes[i];
                let scale = (1800. / p.width.max(p.height)).min(2.);
                let (size, first) = before.render(i, scale)?;
                let (next, second) = after.render(j, scale)?;
                ensure!(
                    size == next
                        && size[0] > 0
                        && size[1] > 0
                        && first.len() == size[0] * size[1] * 4
                        && first.len() == second.len(),
                    "Could not render matching page sizes"
                );
                if first == second {
                    continue;
                }
                for area in regions(size, &first, &second) {
                    let [x, y, r, b] = area.bounds.map(|v| v as f32 / scale);
                    let rect = [x, y, r.min(p.width), b.min(p.height)];
                    changes.push(Change {
                        kind: area.kind(),
                        old_at: Some((i, rect)),
                        new_at: Some((j, rect)),
                        old: vec![],
                        new: vec![],
                    });
                }
            }
            (Some(_), Some(_)) => changes.push(whole(Kind::Changed)),
            (Some(_), None) => changes.push(whole(Kind::Removed)),
            (None, Some(_)) => changes.push(whole(Kind::Added)),
            (None, None) => unreachable!(),
        }
        ensure!(
            changes.len() <= 50000,
            "Too many visual differences. Compare shorter sections."
        );
    }
    Ok(changes)
}
