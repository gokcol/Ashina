//! Private, atomic recovery copies. Never opens an original document for writing.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 8] = b"MYPDFRC1";
const LIMIT: u64 = crate::viewer::MAX_FILE_BYTES;
const BUDGET: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Metadata {
    pub original: PathBuf,
    pub revision: u64,
    pub page: usize,
    pub updated: u64,
    pub sha256: String,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub file: PathBuf,
    pub metadata: Metadata,
}
impl Entry {
    // One small receipt beside each snapshot, scoped to its session and tab.
    // Include the PDF digest and revision so a replacement is offered again,
    // even if both versions were written in the same second.
    fn receipt(&self) -> PathBuf {
        self.file.with_added_extension("seen")
    }
    fn receipt_id(&self) -> Result<[u8; 32]> {
        Ok(crate::file_save::fingerprint(&serde_json::to_vec(
            &self.metadata,
        )?))
    }
}
pub struct Store {
    root: PathBuf,
    own: PathBuf,
    // Locks live for the whole session, including recovery decisions. Another
    // instance must never offer, delete, or replace a live instance's copies.
    locks: Vec<(PathBuf, File)>,
}
fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    ensure!(
        !fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Recovery directory is a symbolic link"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
fn regular(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.file_type().is_file(),
        "Recovery item is not a regular file"
    );
    Ok(())
}
fn regular_if_present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(meta.is_file(), "Recovery item is not a regular file");
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn header(file: &mut File) -> Result<Metadata> {
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    ensure!(&magic == MAGIC, "Unknown recovery format");
    let mut size = [0; 4];
    file.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    ensure!(size <= 64 * 1024, "Recovery header is too large");
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}
impl Store {
    pub fn new(root: &Path) -> Result<Self> {
        directory(root)?;
        let own = root.join(format!("session-{:032x}", rand::random::<u128>()));
        directory(&own)?;
        let lock = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(own.join("lock"))?;
        lock.try_lock()?;
        Ok(Self {
            root: root.into(),
            own: own.clone(),
            locks: vec![(own, lock)],
        })
    }
    // Isolate unreadable sessions. Never claim a live process's directory,
    // and reuse the lock if the same reader scans again.
    fn claim(&mut self, dir: fs::DirEntry) -> Result<Option<fs::ReadDir>> {
        let path = dir.path();
        if path == self.own
            || !dir.file_name().to_string_lossy().starts_with("session-")
            || !dir.file_type()?.is_dir()
        {
            return Ok(None);
        }
        let lockpath = path.join("lock");
        if !regular_if_present(&lockpath)? {
            return Ok(None);
        }
        if !self.locks.iter().any(|(d, _)| *d == path) {
            let lock = OpenOptions::new().read(true).write(true).open(&lockpath)?;
            match lock.try_lock() {
                Ok(()) => self.locks.push((path.clone(), lock)),
                Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(Some(fs::read_dir(path)?))
    }

    pub fn scan(&mut self) -> Result<(Vec<Entry>, Vec<String>)> {
        let mut entries = vec![];
        let mut warnings = vec![];
        'sessions: for (idx, dir) in fs::read_dir(&self.root)?.enumerate() {
            if idx == 512 {
                warnings.push("Additional recovery directories were retained. Review available copies and restart to see the rest.".into());
                break;
            }
            let items = match dir.map_err(anyhow::Error::from).and_then(|d| self.claim(d)) {
                Ok(Some(items)) => items,
                Ok(None) => continue,
                Err(e) => {
                    warnings.push(format!("Recovery folder unavailable: {e:#}"));
                    continue;
                }
            };
            // Do not count the session lock or temporary files as snapshots.
            // Bound metadata work across all sessions and report truncation.
            for item in items {
                let item = match item {
                    Ok(item) => item,
                    Err(e) => {
                        warnings.push(format!("Recovery folder could not be fully read: {e}"));
                        break;
                    }
                };
                if item.path().extension().is_none_or(|s| s != "recovery") {
                    continue;
                }
                if entries.len() + warnings.len() >= 1024 {
                    warnings.push("Additional recovery copies were retained. Review these copies and restart to see the rest.".into());
                    break 'sessions;
                }
                let result = (|| -> Result<Entry> {
                    regular(&item.path())?;
                    let mut file = File::open(item.path())?;
                    ensure!(
                        file.metadata()?.len() <= LIMIT + 65548,
                        "Recovery copy is too large"
                    );
                    Ok(Entry {
                        file: item.path(),
                        metadata: header(&mut file)?,
                    })
                })();
                match result {
                    Ok(e) => entries.push(e),
                    Err(e) => {
                        warnings.push(format!("Recovery copy retained but unavailable: {e:#}"))
                    }
                }
            }
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.metadata.updated));
        Ok((entries, warnings))
    }
    fn owned(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension().is_some_and(|s| s == "recovery")
                && self
                    .locks
                    .iter()
                    .any(|(dir, _)| path.parent() == Some(dir.as_path())),
            "Recovery path is not owned by this session"
        );
        Ok(())
    }
    fn open_snapshot(&self, entry: &Entry) -> Result<File> {
        self.owned(&entry.file)?;
        regular(&entry.file)?;
        let mut file = File::open(&entry.file)?;
        ensure!(
            header(&mut file)? == entry.metadata,
            "The recovery copy changed after it was listed. It was retained."
        );
        Ok(file)
    }
    /// Missing or damaged receipts must never hide recoverable work.
    pub fn was_shown(&self, entry: &Entry) -> bool {
        let path = entry.receipt();
        let check = || -> Result<bool> {
            self.owned(&entry.file)?;
            regular(&path)?;
            let mut file = File::open(path)?;
            let mut id = [0; 32];
            ensure!(
                file.metadata()?.len() == id.len() as u64,
                "Invalid recovery receipt"
            );
            file.read_exact(&mut id)?;
            Ok(id == entry.receipt_id()?)
        };
        check().unwrap_or(false)
    }
    /// Record only the exact snapshot presented by the recovery window.
    pub fn mark_shown(&self, entry: &Entry) -> Result<()> {
        self.open_snapshot(entry)?;
        let path = entry.receipt();
        regular_if_present(&path)?;
        let dir = path.parent().context("Missing recovery directory")?;
        let id = entry.receipt_id()?;
        let (tmp, verified) =
            crate::file_save::prepare_stage(dir, &[&id], |file| Ok(file.write_all(&id)?))?;
        crate::file_save::check_stage_name(tmp, &verified)?.persist(path)?;
        Ok(())
    }
    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>> {
        let file = self.open_snapshot(entry)?;
        let mut bytes = vec![];
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= LIMIT && bytes.starts_with(b"%PDF-"),
            "Invalid recovery PDF"
        );
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == entry.metadata.sha256,
            "Recovery checksum failed; the copy was preserved"
        );
        // An unlocked signed PDF is saved here as an incremental update. The
        // editing permission is process-local, so it is not present after a
        // restart. Reading a recovery copy must not require that permission or
        // rewrite the signed bytes; the desktop restores its editing state.
        // Password-protected snapshots stay encrypted until the normal open
        // flow asks for the password. No credentials are stored alongside them.
        lopdf::Document::load_mem(&bytes).context("Invalid recovery PDF")?;
        Ok(bytes)
    }
    pub fn write(
        &self,
        id: u64,
        original: PathBuf,
        revision: u64,
        page: usize,
        bytes: &[u8],
    ) -> Result<()> {
        ensure!(
            bytes.len() as u64 <= LIMIT && bytes.starts_with(b"%PDF-"),
            "Invalid recovery PDF"
        );
        let path = self.own.join(format!("{id}.recovery"));
        regular_if_present(&path)?;
        let mut used = 0u64;
        for item in fs::read_dir(&self.own)? {
            let item = item?;
            if item.path() != path {
                used = used.saturating_add(item.metadata()?.len());
            }
        }
        let metadata = Metadata {
            original,
            revision,
            page,
            updated: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
        };
        let header = serde_json::to_vec(&metadata)?;
        ensure!(header.len() <= 64 * 1024, "Recovery metadata too large");
        let length = (header.len() as u32).to_le_bytes();
        let parts: &[&[u8]] = &[MAGIC, &length, &header, bytes];
        ensure!(
            used.saturating_add(parts.iter().map(|p| p.len() as u64).sum::<u64>()) <= BUDGET,
            "Recovery storage limit reached (2 GB). Save a copy of your work."
        );
        self.publish_snapshot(&path, parts, |file| {
            for part in parts {
                file.write_all(part)?;
            }
            Ok(())
        })
    }

    fn publish_snapshot(
        &self,
        path: &Path,
        parts: &[&[u8]],
        write: impl FnOnce(&mut File) -> Result<()>,
    ) -> Result<()> {
        let (tmp, verified) = crate::file_save::prepare_stage(&self.own, parts, write)?;
        let stage = crate::file_save::check_stage_name(tmp, &verified)?;
        crate::file_save::commit_stage(stage, path, true)?;
        Ok(())
    }
    pub fn remove(&self, entry: &Entry) -> Result<()> {
        self.owned(&entry.file)?;
        if regular_if_present(&entry.file)? {
            // A stale listing must never delete a different payload, even if
            // its header was left intact. Stream it without decoding the PDF.
            let mut file = self.open_snapshot(entry)?.take(LIMIT + 1);
            let mut digest = Sha256::new();
            let len = std::io::copy(&mut file, &mut digest)?;
            ensure!(
                len <= LIMIT && format!("{:x}", digest.finalize()) == entry.metadata.sha256,
                "Recovery checksum failed; the copy was preserved"
            );
        }
        self.remove_path(&entry.file)?;
        // A failed receipt cleanup must not report the discarded PDF as retained.
        let path = entry.receipt();
        if regular_if_present(&path).unwrap_or(false) {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }
    pub fn clear(&self, id: u64) -> Result<()> {
        self.remove_path(&self.own.join(format!("{id}.recovery")))
    }
    fn remove_path(&self, path: &Path) -> Result<()> {
        self.owned(path)?;
        if regular_if_present(path)? {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        // Only remove empty owned session directories. Recoverable work survives.
        for (dir, lock) in &self.locks {
            if fs::read_dir(dir)
                .is_ok_and(|mut items| items.all(|e| e.is_ok_and(|e| e.file_name() == "lock")))
            {
                let _ = fs::remove_file(dir.join("lock"));
                let _ = fs::remove_dir(dir);
            }
            // A concurrently starting child can briefly inherit the open file
            // on Unix. Release our claim before the next session scans.
            let _ = lock.unlock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom};

    #[test]
    fn only_the_presented_revision_is_remembered_and_no_pdf_bytes_change() -> Result<()> {
        let root = tempfile::tempdir()?;
        let blank = crate::convert::blank(300., 400.)?;
        let first = Store::new(root.path())?;
        first.write(1, "work.pdf".into(), 1, 0, &blank)?;
        first.write(2, "work.pdf".into(), 2, 0, &blank)?;
        drop(first);
        let mut reader = Store::new(root.path())?;
        let (mut copies, _) = reader.scan()?;
        copies.sort_by_key(|e| e.metadata.revision);
        let old = &copies[0];
        let path = &old.file;
        let before = fs::read(path)?;
        reader.mark_shown(old)?;
        assert!(reader.was_shown(old));
        assert_eq!(fs::read(path)?, before);
        assert!(!reader.was_shown(&copies[1]));

        // The same path can now point to a different snapshot. A stale
        // acknowledgement cannot silence its reminder.
        fs::copy(&copies[1].file, path)?;
        assert!(reader.mark_shown(old).is_err());
        let current = reader
            .scan()?
            .0
            .into_iter()
            .find(|e| e.file == *path)
            .unwrap();
        assert!(!reader.was_shown(&current));
        reader.mark_shown(&current)?;
        assert!(reader.was_shown(&current));
        fs::write(current.receipt(), b"broken")?;
        assert!(!reader.was_shown(&current));
        assert_eq!(reader.read(&current)?, blank);
        reader.remove(&current)?;
        assert!(!current.receipt().exists());
        reader.remove(&copies[1])?;
        assert!(reader.scan()?.0.is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_a_receipt_cannot_hide_a_copy_or_change_another_file() -> Result<()> {
        let root = tempfile::tempdir()?;
        let first = Store::new(root.path())?;
        let blank = crate::convert::blank(300., 400.)?;
        first.write(1, "work.pdf".into(), 1, 0, &blank)?;
        drop(first);
        let mut reader = Store::new(root.path())?;
        let entry = reader.scan()?.0.remove(0);
        let outside = root.path().join("unrelated");
        fs::write(&outside, entry.receipt_id()?)?;
        std::os::unix::fs::symlink(&outside, entry.receipt())?;
        assert!(!reader.was_shown(&entry));
        assert!(reader.mark_shown(&entry).is_err());
        assert!(entry.receipt().is_symlink());
        assert_eq!(reader.read(&entry)?, blank);
        assert_eq!(fs::read(&outside)?, entry.receipt_id()?);
        Ok(())
    }

    #[test]
    fn repeated_scan_keeps_healthy_copies_among_unavailable_sessions() -> Result<()> {
        let root = tempfile::tempdir()?;
        let original = crate::convert::blank(300., 400.)?;
        let good = Store::new(root.path())?;
        good.write(9, "work.pdf".into(), 5, 0, &original)?;
        let broken = root.path().join("session-incomplete");
        fs::create_dir_all(broken.join("lock"))?;
        fs::write(broken.join("1.recovery"), b"partial")?;
        drop(good);
        let mut next = Store::new(root.path())?;
        for _ in 0..2 {
            let (copies, errors) = next.scan()?;
            assert_eq!(errors.len(), 1);
            assert_eq!(copies.len(), 1);
            assert_eq!(next.read(&copies[0])?, original);
            assert_eq!(next.locks.len(), 2);
        }
        assert!(broken.join("1.recovery").exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn dangling_snapshot_link_cannot_be_published_over_or_cleared() -> Result<()> {
        let root = tempfile::tempdir()?;
        let store = Store::new(root.path())?;
        let link = store.own.join("1.recovery");
        std::os::unix::fs::symlink(root.path().join("missing"), &link)?;
        let pdf = crate::convert::blank(300., 400.)?;
        assert!(store.write(1, "doc.pdf".into(), 1, 0, &pdf).is_err());
        assert!(store.clear(1).is_err());
        assert!(link.is_symlink());
        Ok(())
    }

    #[test]
    fn damaged_staged_header_or_payload_never_replaces_the_last_valid_snapshot() -> Result<()> {
        let root = tempfile::tempdir()?;
        let store = Store::new(root.path())?;
        let original = crate::convert::blank(300., 400.)?;
        store.write(9, "work.pdf".into(), 5, 0, &original)?;
        let path = store.own.join("9.recovery");
        let before = fs::read(&path)?;
        let data = vec![42; 131_075];
        let parts: &[&[u8]] = &[MAGIC, b"size", b"metadata", &data];
        for offset in [0, 8, 12, 20, 20 + 65_536, 20 + 131_074] {
            let err = store
                .publish_snapshot(&path, parts, |tmp| {
                    for part in parts {
                        tmp.write_all(part)?;
                    }
                    tmp.seek(SeekFrom::Start(offset))?;
                    tmp.write_all(&[0])?;
                    Ok(())
                })
                .unwrap_err();
            assert!(err.to_string().contains("contents changed"));
            assert_eq!(fs::read(&path)?, before);
            assert_eq!(fs::read_dir(&store.own)?.count(), 2);
        }
        drop(store);
        let mut next = Store::new(root.path())?;
        let (copies, errors) = next.scan()?;
        assert!(errors.is_empty());
        assert_eq!(copies.len(), 1);
        assert_eq!(next.read(&copies[0])?, original);
        Ok(())
    }
}
