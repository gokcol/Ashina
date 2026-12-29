//! Atomic document saves, with a baseline to detect external changes.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, Metadata},
    io::{Read, Seek, Write},
    path::Path,
};

pub type Fingerprint = [u8; 32];

pub fn fingerprint(bytes: &[u8]) -> Fingerprint {
    Sha256::digest(bytes).into()
}

/// Snapshot a Save As destination after the native dialog confirms replacement.
pub fn existing(path: &Path) -> Result<Option<Fingerprint>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(destination_hash(path, &meta)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn destination_hash(path: &Path, before: &Metadata) -> Result<Fingerprint> {
    ensure!(
        before.is_file() && !before.file_type().is_symlink(),
        "Choose a regular PDF file, not a folder or symbolic link"
    );
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Other readers are fine, but a writer or delete handle could let
        // sync software change the destination while we verify its contents.
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path).context(
        "Cannot verify the PDF. Close other editors or use Save As to save a separate copy",
    )?;
    hash_open_destination(path, before, file)
}

fn hash_open_destination(path: &Path, before: &Metadata, file: File) -> Result<Fingerprint> {
    let limit = crate::viewer::MAX_FILE_BYTES;
    let mut reader = file.take(limit + 1);
    let mut digest = Sha256::new();
    let bytes_read = std::io::copy(&mut reader, &mut digest)?;
    ensure!(
        bytes_read <= limit,
        "Input exceeds {} MB",
        limit / 1024 / 1024
    );
    // A renamed file can still hash correctly through its old open handle.
    // Recheck the *name* after reading, as well as the file we actually read.
    let current = std::fs::symlink_metadata(path)
        .context("The destination changed. Use Save As to preserve both versions")?;
    ensure!(
        bytes_read == before.len()
            && same_destination(before, &reader.get_ref().metadata()?)
            && same_destination(before, &current),
        "The PDF changed outside Ashina. Use Save As to preserve both versions"
    );
    Ok(digest.finalize().into())
}

fn same_destination(before: &Metadata, after: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev()
            || before.ino() != after.ino()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return false;
        }
    }
    after.is_file()
        && !after.file_type().is_symlink()
        && before.len() == after.len()
        && before.modified().ok() == after.modified().ok()
        && before.permissions() == after.permissions()
}

/// Replace only the version that was opened/last saved (or explicitly selected
/// for replacement). New paths keep the no-clobber guarantee of other exports.
pub fn write(path: &Path, bytes: &[u8], expected: Option<Fingerprint>) -> Result<Fingerprint> {
    check_output_size(bytes.len() as u64)?;
    publish(path, expected, bytes, |file| file.write_all(bytes))?;
    Ok(fingerprint(bytes))
}

fn check_output_size(length: u64) -> Result<()> {
    // An incremental signature or encryption step can push a previously
    // valid document beyond the size we can reopen.
    let limit = crate::viewer::MAX_FILE_BYTES;
    ensure!(
        length <= limit,
        "The saved PDF would exceed the {} MB opening limit",
        limit / 1024 / 1024
    );
    Ok(())
}

/// Stage a complete new output beside its destination. Never replace a collision.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    publish(path, None, bytes, |file| file.write_all(bytes))
}

fn checked_permissions(path: &Path, expected: Fingerprint) -> Result<std::fs::Permissions> {
    let meta = std::fs::symlink_metadata(path)
        .context("The file is no longer available. Use Save As to choose a destination")?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        bail!("The destination changed. Use Save As to choose a destination");
    }
    if meta.permissions().readonly() {
        bail!("The PDF is read-only. Use Save As to save elsewhere");
    }
    if destination_hash(path, &meta)? != expected {
        bail!("The PDF changed outside Ashina. Use Save As to preserve both versions");
    }
    Ok(meta.permissions())
}

/// Verify the synced bytes before replacing either a document or its last
/// recovery copy. Separate slices let recovery include its header without
/// allocating another document-sized buffer.
pub(crate) fn verify_stage(staged: &mut std::fs::File, parts: &[&[u8]]) -> Result<()> {
    staged
        .sync_all()
        .context("Cannot flush the temporary file")?;
    ensure!(
        staged.metadata()?.len() == parts.iter().map(|p| p.len() as u64).sum::<u64>(),
        "The temporary file has an unexpected length. The output was not published"
    );
    staged
        .rewind()
        .context("Cannot rewind the temporary file")?;
    let mut block = [0u8; 64 * 1024];
    for part in parts {
        for chunk in part.chunks(block.len()) {
            staged
                .read_exact(&mut block[..chunk.len()])
                .context("Cannot verify the temporary file")?;
            ensure!(
                &block[..chunk.len()] == chunk,
                "The temporary file contents changed. The output was not published"
            );
        }
    }
    ensure!(
        staged.read(&mut block[..1])? == 0,
        "The temporary file grew during verification. The output was not published"
    );
    Ok(())
}

// All fallible staging work happens before the destination is touched. Keep
// the writer injectable so partial writes exercise the real publication path.
fn publish(
    path: &Path,
    expected: Option<Fingerprint>,
    bytes: &[u8],
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if expected.is_none() {
        std::fs::create_dir_all(parent)?;
    }
    let permissions = expected
        .map(|hash| checked_permissions(path, hash))
        .transpose()?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    write(temporary.as_file_mut()).context("Cannot write the complete temporary file")?;
    if let Some(mode) = &permissions {
        temporary.as_file().set_permissions(mode.clone())?;
    }
    verify_stage(temporary.as_file_mut(), &[bytes])?;
    if let Some(hash) = expected {
        // Serialize Ashina's final checks and replacements. External programs can
        // still write between the last filesystem check and rename.
        static REPLACE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = REPLACE.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(
            Some(checked_permissions(path, hash)?) == permissions,
            "The PDF permissions changed. Use Save As to preserve both versions"
        );
        temporary
            .persist(path)
            .with_context(|| format!("cannot replace {}", path.display()))?;
    } else {
        temporary.persist_noclobber(path).with_context(|| {
            format!(
                "cannot create {}; existing files are preserved",
                path.display()
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::ErrorKind, sync::Barrier};

    #[test]
    fn final_output_must_fit_back_through_the_reader() {
        let limit = crate::viewer::MAX_FILE_BYTES;
        assert!(check_output_size(limit).is_ok());
        assert!(check_output_size(limit + 1).is_err());
    }

    #[test]
    fn truncated_stage_with_successful_write_does_not_replace_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("working.pdf");
        for expected in [None, Some(fingerprint(b"original"))] {
            if expected.is_some() {
                fs::write(&path, b"original").unwrap();
            }
            let err = publish(&path, expected, b"complete", |file| {
                file.write_all(b"complete")?;
                file.set_len(4)
            })
            .unwrap_err();
            assert!(err.to_string().contains("unexpected length"));
            assert_eq!(existing(&path).unwrap(), expected);
            assert_eq!(
                fs::read_dir(dir.path()).unwrap().count(),
                usize::from(expected.is_some())
            );
        }
    }

    #[test]
    fn same_length_corruption_is_detected_even_in_the_final_partial_block() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("working.pdf");
        let bytes = vec![42; 131_075];
        for expected in [None, Some(fingerprint(b"original"))] {
            if expected.is_some() {
                fs::write(&path, b"original").unwrap();
            }
            for offset in [0, 65535, 65536, bytes.len() - 1] {
                let mut corrupted = bytes.clone();
                corrupted[offset] ^= 1;
                let err =
                    publish(&path, expected, &bytes, |f| f.write_all(&corrupted)).unwrap_err();
                assert!(err.to_string().contains("contents changed"));
                assert_eq!(existing(&path).unwrap(), expected);
                assert_eq!(
                    fs::read_dir(dir.path()).unwrap().count(),
                    usize::from(expected.is_some())
                );
            }
        }
        write(&path, &bytes, existing(&path).unwrap()).unwrap();
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn abrupt_exit_before_or_after_replacement_preserves_recoverable_edits() {
        const CHILD: &str = "ASHINA_STAGING_CHILD";
        const PHASE: &str = "ASHINA_SAVE_PHASE";
        if let Some(root) = std::env::var_os(CHILD) {
            let dir = Path::new(&root);
            let path = dir.join("original.pdf");
            let edited = crate::convert::blank(601., 800.).unwrap();
            let store = crate::recovery::Store::new(&dir.join("snapshots")).unwrap();
            store.write(1, path.clone(), 2, 0, &edited).unwrap();
            let expected = existing(&path).unwrap();
            if std::env::var(PHASE).unwrap() == "published" {
                write(&path, &edited, expected).unwrap();
                // The UI hasn't received the result or cleared its recovery copy.
                std::process::exit(74);
            }
            let _ = publish(&path, expected, &edited, |file| {
                file.write_all(&edited[..edited.len() / 2])?;
                // Bypass Rust destructors, like a process killed while writing.
                std::process::exit(73)
            });
            panic!("did not reach the staging writer");
        }
        for (phase, code) in [("staging", 73), ("published", 74)] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("original.pdf");
            let original = crate::convert::blank(400., 600.).unwrap();
            let hash = write(&path, &original, None).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "file_save::tests::abrupt_exit_before_or_after_replacement_preserves_recoverable_edits",
                ])
                .env(CHILD, dir.path())
                .env(PHASE, phase)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(code));
            let mut reader = crate::recovery::Store::new(&dir.path().join("snapshots")).unwrap();
            let (entries, warnings) = reader.scan().unwrap();
            assert!(warnings.is_empty());
            assert_eq!(entries.len(), 1);
            let restored = reader.read(&entries[0]).unwrap();
            assert_eq!(
                crate::annotations::page_geometry(&restored).unwrap()[0].0,
                [0., 0., 601., 800.]
            );
            if phase == "staging" {
                assert_eq!(fs::read(&path).unwrap(), original);
                write(&path, &restored, Some(hash)).unwrap();
            } else {
                // An old writer can't roll back the just-published PDF.
                assert!(write(&path, &original, Some(hash)).is_err());
            }
            reader.remove(&entries[0]).unwrap();
            assert_eq!(fs::read(path).unwrap(), restored);
        }
    }

    #[test]
    fn partial_writes_never_publish_or_damage_an_existing_file() {
        for error in [
            ErrorKind::StorageFull,
            ErrorKind::WriteZero,
            ErrorKind::Interrupted,
            ErrorKind::ConnectionReset,
            ErrorKind::TimedOut,
        ] {
            for replace in [false, true] {
                let tmp = tempfile::tempdir().unwrap();
                let path = tmp.path().join("original.pdf");
                let original = crate::convert::blank(400., 600.).unwrap();
                if replace {
                    fs::write(&path, &original).unwrap();
                }
                let baseline = existing(&path).unwrap();
                let result = publish(&path, baseline, &original, |f| {
                    f.write_all(b"%PDF-partial")?;
                    Err(error.into())
                });
                assert_eq!(
                    result
                        .unwrap_err()
                        .downcast_ref::<std::io::Error>()
                        .unwrap()
                        .kind(),
                    error
                );
                assert_eq!(existing(&path).unwrap(), baseline);
                assert_eq!(
                    fs::read_dir(tmp.path()).unwrap().count(),
                    usize::from(replace)
                );
                write(&path, &original, baseline).unwrap();
            }
        }
    }

    #[test]
    fn destination_changed_during_staging_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        for replace in [false, true] {
            let path = dir.path().join(format!("destination-{replace}.pdf"));
            if replace {
                fs::write(&path, b"original").unwrap();
            }
            let result = publish(&path, existing(&path).unwrap(), b"mine", |file| {
                file.write_all(b"mine")?;
                fs::write(&path, b"external")
            });
            assert!(result.is_err());
            assert_eq!(fs::read(path).unwrap(), b"external");
        }
    }

    #[cfg(unix)]
    #[test]
    fn replacement_while_hashing_cannot_pass_on_the_old_file_handle() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("synced.pdf");
        let update = root.path().join("new-version");
        fs::write(&path, b"original").unwrap();
        let before = fs::symlink_metadata(&path).unwrap();
        let opened = File::open(&path).unwrap();
        // Keep the same size, permissions and modification time as the old
        // version. A sync client may preserve all three when it swaps a file.
        fs::write(&update, b"external").unwrap();
        File::options()
            .write(true)
            .open(&update)
            .unwrap()
            .set_modified(before.modified().unwrap())
            .unwrap();
        fs::rename(&update, &path).unwrap();
        let error = hash_open_destination(&path, &before, opened).unwrap_err();
        assert!(error.to_string().contains("changed outside"));
        assert_eq!(fs::read(&path).unwrap(), b"external");
    }

    #[cfg(windows)]
    #[test]
    fn a_concurrent_writer_blocks_replacement_until_closed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.pdf");
        let hash = write(&path, b"original", None).unwrap();
        let writer = File::options().write(true).open(&path).unwrap();
        assert!(write(&path, b"mine", Some(hash)).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        drop(writer);
        write(&path, b"mine", Some(hash)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn a_destination_moved_during_save_is_never_recreated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.pdf");
        let renamed = dir.path().join("moved.pdf");
        let hash = write(&path, b"original", None).unwrap();
        let result = publish(&path, Some(hash), b"revised", |file| {
            file.write_all(b"revised")?;
            fs::rename(&path, &renamed)
        });
        assert!(result.is_err());
        assert!(!path.exists());
        assert_eq!(fs::read(&renamed).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn concurrent_replacements_of_same_baseline_have_one_winner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.pdf");
        let hash = write(&path, b"original", None).unwrap();
        let ready = Barrier::new(2);
        let save = |bytes: &[u8]| {
            publish(&path, Some(hash), bytes, |f| {
                f.write_all(bytes)?;
                ready.wait();
                Ok(())
            })
            .is_ok()
        };
        let (a, b) = std::thread::scope(|scope| {
            let first = scope.spawn(|| save(b"first"));
            let second = save(b"second");
            (first.join().unwrap(), second)
        });
        assert_ne!(a, b);
        assert_eq!(
            fs::read(path).unwrap(),
            if a { "first" } else { "second" }.as_bytes()
        );
    }
}
