//! Local document shortcuts. Clearing history never touches a PDF.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_RECENTS: usize = 50;
const MAX_FAVORITES: usize = 100;

// New reading positions are independent of the visible recent-file list.
// Store a digest of the path so clearing Recents also removes the filename.
const MAX_POSITIONS: usize = 1024;
type Positions = Vec<(String, ReadingState)>;
fn path_key(path: &Path) -> String {
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ReadingOptions {
    pub grid: u8, // 0 chooses a grid for the current viewport
    pub cover: bool,
    pub rtl: bool,
    pub remember_layout: bool,
}
impl Default for ReadingOptions {
    fn default() -> Self {
        Self {
            grid: 4,
            cover: true,
            rtl: false,
            remember_layout: true,
        }
    }
}

/// Local view preferences; they never alter a PDF's opening instructions.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ReadingState {
    #[serde(skip_serializing_if = "is_default")]
    pub left: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub options: ReadingOptions,
    pub page: usize,
    #[serde(skip_serializing_if = "is_default")]
    pub top: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(skip_serializing_if = "is_default")]
    pub fit_page: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub layout: u8,
    #[serde(skip_serializing_if = "is_default")]
    pub sidebar: bool,
    pub inspector: bool,
}
// Older readers already fill omitted fields from ReadingState::default.
// Keep inspector explicit: its default is true, unlike bool::default().
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
impl Default for ReadingState {
    fn default() -> Self {
        Self {
            page: 0,
            left: 0.,
            options: ReadingOptions::default(),
            top: 0.,
            scale: None,
            fit_page: false,
            layout: 0,
            sidebar: false,
            inspector: true,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub opened: i64,
    pub favorite: bool,
    #[serde(default)]
    pub reading: Option<ReadingState>,
}
impl Entry {
    pub fn name(&self) -> String {
        self.path
            .file_stem()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
    pub fn date(&self) -> String {
        time::OffsetDateTime::from_unix_timestamp(self.opened / 1000)
            .map(|d| format!("{:02}.{:02}.{}", d.day(), u8::from(d.month()), d.year()))
            .unwrap_or_default()
    }
}

impl ReadingState {
    pub fn valid(&self) -> bool {
        self.top.is_finite()
            && self.top >= 0.
            && self.left.is_finite()
            && self
                .scale
                .is_none_or(|v| v.is_finite() && (0.1..=6.).contains(&v))
            && self.layout <= 5
            && matches!(self.options.grid, 0 | 1 | 2 | 4 | 6 | 8 | 12 | 16)
    }
    pub fn for_reopen(&self) -> Self {
        if self.options.remember_layout {
            return self.clone();
        }
        Self {
            page: self.page,
            top: self.top,
            sidebar: self.sidebar,
            inspector: self.inspector,
            options: ReadingOptions {
                remember_layout: false,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
// A duplicated handle (for example during process creation) can outlive the
// short write transaction. Release the lock even if that handle is still open.
struct HistoryLock(std::fs::File);
impl Drop for HistoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub struct History {
    positions: Positions,
    root: PathBuf,
    pub entries: Vec<Entry>,
}
impl History {
    pub fn load(root: PathBuf) -> Result<Self> {
        let entries = Self::read(&root)?;
        let mut history = Self {
            positions: Self::positions(&root)?,
            root,
            entries,
        };
        history.refresh_positions();
        Ok(history)
    }
    fn positions(root: &Path) -> Result<Positions> {
        let path = root.join("reading.json");
        ensure!(!path.is_symlink(), "Reading history cannot be a symlink");
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        let positions: Positions =
            serde_json::from_slice(&crate::convert::read_bounded(&path, MAX_BYTES as u64)?)?;
        ensure!(
            positions.len() <= MAX_POSITIONS
                && positions.iter().all(|(k, v)| k.len() == 64 && v.valid()),
            "Invalid reading history"
        );
        Ok(positions)
    }
    fn refresh_positions(&mut self) {
        for e in &mut self.entries {
            let key = path_key(&e.path);
            if let Some((_, v)) = self.positions.iter().find(|(k, _)| *k == key) {
                e.reading = Some(v.clone());
            }
        }
    }
    fn read(root: &Path) -> Result<Vec<Entry>> {
        let path = root.join("home.json");
        ensure!(!path.is_symlink(), "Home history cannot be a symlink");
        let bytes = match crate::convert::read_bounded(&path, MAX_BYTES as u64) {
            Ok(bytes) => bytes,
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(vec![]);
            }
            Err(e) => return Err(e),
        };
        let entries: Vec<Entry> = serde_json::from_slice(&bytes)
            .context("Could not read Home history; its file is preserved")?;
        ensure!(
            entries.len() <= MAX_RECENTS + MAX_FAVORITES,
            "Home history exceeds its entry limit"
        );
        ensure!(
            entries.iter().all(|e| e.path.is_absolute()),
            "Home history contains an invalid path"
        );
        Ok(entries)
    }
    fn lock(&self) -> Result<HistoryLock> {
        std::fs::create_dir_all(&self.root)?;
        let lock_path = self.root.join("home.lock");
        ensure!(!lock_path.is_symlink(), "Home lock cannot be a symlink");
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        lock.try_lock()
            .context("Home history is being updated by another Ashina window")?;
        Ok(HistoryLock(lock))
    }
    fn change(&mut self, apply: impl FnOnce(&mut Vec<Entry>)) -> Result<()> {
        let _lock = self.lock()?;
        // Re-read under the lock so another window's favorites are never overwritten.
        let mut entries = Self::read(&self.root)?;
        // Migrate older builds' inline records before deleting or evicting a recent.
        self.positions = Self::positions(&self.root)?;
        let mut migrated = false;
        for e in &mut entries {
            if let Some(v) = e.reading.take().filter(ReadingState::valid) {
                let key = path_key(&e.path);
                if self.positions.len() < MAX_POSITIONS
                    && !self.positions.iter().any(|(k, _)| k == &key)
                {
                    self.positions.push((key, v));
                    migrated = true;
                }
            }
        }
        if migrated {
            self.write_positions(&self.positions)?;
        }
        apply(&mut entries);
        entries.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.path.cmp(&b.path)));
        entries.dedup_by(|a, b| a.path == b.path);
        ensure!(
            entries.iter().filter(|e| e.favorite).count() <= MAX_FAVORITES,
            "The Favorites limit is 100 documents"
        );
        let mut recent = 0;
        for e in &mut entries {
            if e.opened > 0 {
                recent += 1;
                if recent > MAX_RECENTS {
                    e.opened = 0;
                }
            }
        }
        entries.retain(|e| e.opened > 0 || e.favorite);
        let raw = serde_json::to_vec(&entries)?;
        ensure!(
            raw.len() <= MAX_BYTES,
            "Home history exceeds its size limit"
        );
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root)?;
        tmp.write_all(&raw)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.root.join("home.json"))
            .context("Could not save Home history")?;
        self.entries = entries;
        self.refresh_positions();
        Ok(())
    }
    pub fn record(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize()?;
        ensure!(path.is_file(), "Document is no longer available");
        self.record_opened(&[path])
    }

    /// Successfully opened disk files, in completion order. The desktop
    /// already resolved and opened these paths. Avoid re-opening each one
    /// (which can block on cloud files) and sync the history just once.
    pub fn record_opened(&mut self, paths: &[PathBuf]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        ensure!(
            paths.iter().all(|p| p.is_absolute()),
            "Invalid document path"
        );
        let opened = (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
        self.change(|entries| {
            let mut opened = opened.max(
                entries
                    .iter()
                    .map(|e| e.opened)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1),
            );
            for path in paths {
                if let Some(e) = entries.iter_mut().find(|e| e.path == *path) {
                    e.opened = opened;
                } else {
                    entries.push(Entry {
                        path: path.clone(),
                        opened,
                        favorite: false,
                        reading: None,
                    });
                }
                opened = opened.saturating_add(1);
            }
        })
    }
    pub fn reading(&self, path: &Path) -> Option<ReadingState> {
        let key = path_key(path);
        self.positions
            .iter()
            .find(|(k, _)| k == &key)
            .map(|(_, s)| s.clone())
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|e| e.path == path)?
                    .reading
                    .clone()
                    .filter(ReadingState::valid)
            })
    }
    fn write_positions(&self, positions: &Positions) -> Result<()> {
        // A full history has 1,024 records. Writing JSON tokens directly
        // to the file caused tens of thousands of writes on a scroll checkpoint.
        let raw = serde_json::to_vec(positions)?;
        ensure!(raw.len() <= MAX_BYTES, "Reading history is too large");
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root)?;
        tmp.write_all(&raw)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.root.join("reading.json"))
            .context("Could not save reading positions")?;
        Ok(())
    }
    pub fn save_reading(&mut self, states: &[(PathBuf, ReadingState)]) -> Result<()> {
        ensure!(
            states
                .iter()
                .all(|(path, s)| path.is_absolute() && s.valid()),
            "Invalid reading position"
        );
        let _lock = self.lock()?;
        let mut positions = Self::positions(&self.root)?;
        // Check the locked copy, not a window's last known position. Another
        // window may have moved this entry or saved a different view meanwhile.
        if let [(path, state)] = states
            && let Some((first, saved)) = positions.first()
            && *first == path_key(path)
            && *saved == state.for_reopen()
        {
            self.positions = positions;
            self.refresh_positions();
            return Ok(());
        }
        for (path, state) in states {
            let key = path_key(path);
            positions.retain(|(k, _)| k != &key);
            positions.insert(0, (key, state.for_reopen()));
        }
        positions.truncate(MAX_POSITIONS);
        self.write_positions(&positions)?;
        self.positions = positions;
        self.refresh_positions();
        Ok(())
    }
    pub fn favorite(&mut self, path: &Path, favorite: bool) -> Result<()> {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.change(|entries| {
            if let Some(e) = entries.iter_mut().find(|e| e.path == path) {
                e.favorite = favorite;
            }
        })
    }
    pub fn clear_recents(&mut self) -> Result<()> {
        self.change(|entries| {
            for e in entries {
                e.opened = 0;
            }
        })
    }
    pub fn remove_recent(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.change(|entries| {
            for e in entries {
                if e.path == path {
                    e.opened = 0;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_history_keeps_legacy_views_and_observes_other_windows() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.pdf");
        let file = temp.path().join("reading.json");
        let legacy = serde_json::json!([[path_key(&path), {
            "left":0.0, "top":0.0, "page":2, "inspector":true, "sidebar":false,
            "scale":null, "fit_page":false, "layout":0,
            "options":{"grid":4, "cover":true, "rtl":false, "remember_layout":true}
        }]]);
        let original = serde_json::to_vec(&legacy).unwrap();
        std::fs::write(&file, &original).unwrap();
        let load = || History::load(temp.path().into()).unwrap();
        let mut a = load();
        let mut b = load();
        let view = ReadingState {
            page: 2,
            ..Default::default()
        };
        a.save_reading(&[(path.clone(), view.clone())]).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), original);
        let changed = ReadingState {
            left: 1.25,
            top: 9.,
            page: 4,
            scale: Some(2.5),
            fit_page: true,
            layout: 2,
            sidebar: true,
            inspector: false,
            options: ReadingOptions {
                rtl: true,
                ..Default::default()
            },
        };
        b.save_reading(&[(path.clone(), changed.clone())]).unwrap();
        assert_eq!(load().reading(&path), Some(changed));
        a.save_reading(&[(path.clone(), view.clone())]).unwrap();
        assert_eq!(load().reading(&path), Some(view));
        assert!(std::fs::read(&file).unwrap().len() < original.len() / 2);
    }

    #[test]
    fn history_lock_ends_with_the_write_even_when_a_handle_survives() {
        let temp = tempfile::tempdir().unwrap();
        let history = History::load(temp.path().into()).unwrap();
        let guard = history.lock().unwrap();
        let _inherited = guard.0.try_clone().unwrap();
        assert!(history.lock().is_err());
        drop(guard);
        let _next = history.lock().unwrap();
    }

    #[test]
    fn recording_a_batch_preserves_order_favorites_and_positions_from_another_window() {
        let temp = tempfile::tempdir().unwrap();
        let mut a = History::load(temp.path().into()).unwrap();
        let mut b = History::load(temp.path().into()).unwrap();
        let mut paths: Vec<_> = (0..MAX_RECENTS + 5)
            .map(|i| temp.path().join(format!("{i}.pdf")))
            .collect();
        std::fs::write(&paths[0], b"pdf").unwrap();
        paths[0] = paths[0].canonicalize().unwrap();
        a.record(&paths[0]).unwrap();
        a.favorite(&paths[0], true).unwrap();
        let view = ReadingState {
            page: 23,
            ..Default::default()
        };
        a.save_reading(&[(paths[0].clone(), view.clone())]).unwrap();
        paths.push(paths[2].clone());
        b.record_opened(&paths).unwrap();
        let loaded = History::load(temp.path().into()).unwrap();
        assert_eq!(loaded.entries.len(), MAX_RECENTS + 1);
        assert_eq!(loaded.entries[0].path, paths[2]);
        assert_eq!(loaded.entries[1].path, paths[MAX_RECENTS + 4]);
        let favorite = loaded.entries.last().unwrap();
        assert_eq!(favorite.path, paths[0]);
        assert!(favorite.favorite);
        assert_eq!(favorite.opened, 0);
        assert_eq!(favorite.reading.as_ref(), Some(&view));
        assert!(loaded.entries.windows(2).all(|w| w[0].opened > w[1].opened));
    }
    #[test]
    fn recents_and_favorites_survive_restart_and_clear_never_removes_files() {
        let temp = tempfile::tempdir().unwrap();
        let pdf = temp.path().join("Test.pdf");
        std::fs::write(&pdf, b"source untouched").unwrap();
        let mut a = History::load(temp.path().into()).unwrap();
        let mut b = History::load(temp.path().into()).unwrap();
        a.record(&pdf).unwrap();
        a.favorite(&pdf, true).unwrap();
        b.record(&pdf).unwrap();
        assert_eq!(b.entries.len(), 1);
        assert!(b.entries[0].favorite);
        let second = temp.path().join("Another.pdf");
        std::fs::write(&second, b"another source").unwrap();
        b.record(&second).unwrap();
        b.record(&pdf).unwrap();
        assert_eq!(b.entries[0].path, pdf.canonicalize().unwrap());
        assert!(b.entries[0].opened > b.entries[1].opened);
        b.clear_recents().unwrap();
        let mut loaded = History::load(temp.path().into()).unwrap();
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].opened, 0);
        loaded.favorite(&pdf, false).unwrap();
        assert!(loaded.entries.is_empty());
        assert_eq!(std::fs::read(pdf).unwrap(), b"source untouched");
    }
    #[test]
    fn corrupt_or_locked_history_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let mut history = History::load(temp.path().into()).unwrap();
        let path = temp.path().join("home.json");
        std::fs::write(&path, b"corrupted").unwrap();
        assert!(history.clear_recents().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"corrupted");
        std::fs::write(&path, b"[]").unwrap();
        let lock = std::fs::File::create(temp.path().join("home.lock")).unwrap();
        lock.lock().unwrap();
        assert!(history.clear_recents().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
    }
}
