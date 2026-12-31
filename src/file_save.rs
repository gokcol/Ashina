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
        Ok(meta) => {
            let mut file = open_destination(path, &meta)?;
            Ok(Some(hash_open_destination(path, &meta, &mut file)?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn open_destination(path: &Path, before: &Metadata) -> Result<File> {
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
    options.open(path).context(
        "Cannot verify the PDF. Close other editors or use Save As to save a separate copy",
    )
}

fn hash_open_destination(path: &Path, before: &Metadata, file: &mut File) -> Result<Fingerprint> {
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

fn checked_destination(
    path: &Path,
    expected: Fingerprint,
    previous: Option<&Metadata>,
) -> Result<(Metadata, File)> {
    let meta = std::fs::symlink_metadata(path)
        .context("The file is no longer available. Use Save As to choose a destination")?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        bail!("The destination changed. Use Save As to choose a destination");
    }
    if meta.permissions().readonly() {
        bail!("The PDF is read-only. Use Save As to save elsewhere");
    }
    let mut file = open_destination(path, &meta)?;
    if let Some(previous) = previous {
        // The file may have been replaced with a byte-identical copy, e.g.
        // one carrying new permissions or other metadata from a sync client.
        ensure!(
            same_destination(previous, &meta),
            "The PDF changed outside Ashina. Use Save As to preserve both versions"
        );
        // Serialize cooperating writers across processes. Ordinary readers can
        // stay open. Keep checking the hash and metadata for editors that do
        // not participate in advisory locking.
        #[cfg(unix)]
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Unsupported => {
                // Some network mounts implement no advisory locking.
            }
            Err(e) => {
                return Err(e)
                    .context("The PDF could not be locked. Close other editors or use Save As");
            }
        }
    }
    if hash_open_destination(path, &meta, &mut file)? != expected {
        bail!("The PDF changed outside Ashina. Use Save As to preserve both versions");
    }
    Ok((meta, file))
}

/// The file can be moved by a sync client even when write or flush fails.
/// Keep cleanup disarmed until the temporary name is proven to be ours.
/// On success the caller rechecks the name immediately before publication.
pub(crate) fn prepare_stage(
    dir: &Path,
    parts: &[&[u8]],
    write: impl FnOnce(&mut File) -> Result<()>,
) -> Result<(tempfile::NamedTempFile, Metadata)> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.disable_cleanup(true);
    let result = write(tmp.as_file_mut()).and_then(|()| verify_stage(tmp.as_file_mut(), parts));
    match result {
        Ok(verified) => Ok((tmp, verified)),
        Err(err) => {
            // Preserve the original I/O error. Drop a partial file only when
            // its name still refers to this handle, just as on the success path.
            if let Ok(meta) = tmp.as_file().metadata() {
                drop(check_stage_name(tmp, &meta));
            }
            Err(err)
        }
    }
}

/// Verify the synced bytes before replacing either a document or its last
/// recovery copy. Separate slices let recovery include its header without
/// allocating another document-sized buffer.
fn verify_stage(staged: &mut File, parts: &[&[u8]]) -> Result<Metadata> {
    staged
        .sync_all()
        .context("Cannot flush the temporary file")?;
    let verified = staged.metadata()?;
    ensure!(
        verified.len() == parts.iter().map(|p| p.len() as u64).sum::<u64>(),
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
    Ok(verified)
}

// persist() renames a path, whereas verify_stage() reads an open handle.
// A sync client can move the original and put a different file at the
// temporary name while the destination PDF is being checked.
pub(crate) fn check_stage_name(
    mut temporary: tempfile::NamedTempFile,
    verified: &Metadata,
) -> Result<tempfile::NamedTempFile> {
    // If the name no longer belongs to us, dropping a NamedTempFile would
    // otherwise unlink an unrelated file. Only resume cleanup after proving it.
    temporary.disable_cleanup(true);
    let path = temporary.path();
    let named = std::fs::symlink_metadata(path)?;
    ensure!(
        named.is_file(),
        "The temporary file is no longer a regular file"
    );
    #[cfg(unix)]
    let same_file = {
        use std::os::unix::fs::MetadataExt;
        (verified.dev(), verified.ino()) == (named.dev(), named.ino())
    };
    #[cfg(windows)]
    let same_file = same_file::Handle::from_file(temporary.as_file().try_clone()?)?
        == same_file::Handle::from_path(path)?;
    ensure!(
        same_file,
        "The temporary file was replaced. The output was not published"
    );
    temporary.disable_cleanup(false);
    ensure!(
        same_destination(verified, &temporary.as_file().metadata()?),
        "The temporary file changed after verification. The output was not published"
    );
    Ok(temporary)
}

/// The destination already holds the staged bytes, but the rename's
/// durability is unknown. Callers must keep the unsaved revision.
#[derive(Debug)]
pub struct DirectorySyncFailed;

impl std::fmt::Display for DirectorySyncFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The file was written, but its folder could not be synced. Use Save As to keep a separate copy.")
    }
}

/// Complete publication before reporting success to the document or
/// recovery tracker. If the directory cannot be synced, a name may already
/// have changed on disk. Keep the unsaved revision in that case.
pub(crate) fn commit_stage(
    temporary: tempfile::NamedTempFile,
    path: &Path,
    replace: bool,
) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_NORMAL, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
            SetFileAttributesW,
        };
        fn wide(path: &Path) -> std::io::Result<Vec<u16>> {
            let mut encoded: Vec<_> = path.as_os_str().encode_wide().collect();
            if encoded.contains(&0) {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            encoded.push(0);
            Ok(encoded)
        }
        let from = wide(temporary.path())?;
        let to = wide(path)?;
        let flags = MOVEFILE_WRITE_THROUGH
            | if replace {
                MOVEFILE_REPLACE_EXISTING
            } else {
                0
            };
        // As in tempfile::persist, remove the temporary attribute before
        // publication. Both paths are NUL-terminated and live through the call.
        unsafe {
            if SetFileAttributesW(from.as_ptr(), FILE_ATTRIBUTE_NORMAL) == 0
                || MoveFileExW(from.as_ptr(), to.as_ptr(), flags) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        // Never unlink a file recreated at the old stage name after the move.
        let mut temporary = temporary;
        temporary.disable_cleanup(true);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        commit_with_sync(temporary, path, replace, |parent| {
            File::open(parent)?.sync_all()
        })
    }
}

#[cfg(not(windows))]
fn commit_with_sync(
    temporary: tempfile::NamedTempFile,
    path: &Path,
    replace: bool,
    sync: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    if replace {
        temporary.persist(path)
    } else {
        temporary.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    sync(parent).context(DirectorySyncFailed)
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
    let before = expected
        .map(|hash| checked_destination(path, hash, None).map(|(meta, _)| meta))
        .transpose()?;
    let (temporary, verified) = prepare_stage(parent, &[bytes], |file| {
        write(file).context("Cannot write the complete temporary file")?;
        if let Some(meta) = &before {
            file.set_permissions(meta.permissions())?;
        }
        Ok(())
    })?;
    if let (Some(hash), Some(before)) = (expected, before) {
        // Serialize Ashina's final checks and replacements. External programs can
        // still write between the last filesystem check and rename.
        static REPLACE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = REPLACE.lock().unwrap_or_else(|e| e.into_inner());
        let destination = checked_destination(path, hash, Some(&before));
        let temporary = check_stage_name(temporary, &verified)?;
        let (_, _destination) = destination?;
        #[cfg(unix)]
        ensure!(
            same_destination(&before, &std::fs::symlink_metadata(path)?),
            "The PDF changed outside Ashina. Use Save As to preserve both versions"
        );
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{
                ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
            };
            // Release our own sharing restriction. Another open reader may
            // still block MoveFileExW. Never fall back to writing in place.
            drop(_destination);
            commit_stage(temporary, path, true).map_err(|cause| {
                let code = cause.downcast_ref::<std::io::Error>().and_then(std::io::Error::raw_os_error);
                let message = match code.map(|code| code as u32) {
                    Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => {
                        format!("Windows could not replace {}. Close other copies of the PDF and retry, or use Save As to save a separate copy", path.display())
                    }
                    _ => format!("cannot replace {}", path.display()),
                };
                cause.context(message)
            })?;
        }
        #[cfg(not(windows))]
        commit_stage(temporary, path, true)
            .with_context(|| format!("cannot confirm replacement of {}", path.display()))?;
    } else {
        commit_stage(check_stage_name(temporary, &verified)?, path, false)
            .with_context(|| format!("cannot confirm creation of {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::ErrorKind, sync::Barrier};

    #[cfg(not(windows))]
    #[test]
    fn a_failed_directory_flush_does_not_acknowledge_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("working.pdf");
        for replace in [false, true] {
            let mut stage = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            stage.write_all(b"revision").unwrap();
            let err = commit_with_sync(stage, &path, replace, |parent| {
                assert_eq!(parent, dir.path());
                assert_eq!(fs::read(&path).unwrap(), b"revision");
                Err(std::io::Error::other("simulated sync failure"))
            })
            .unwrap_err();
            assert!(err.is::<DirectorySyncFailed>());
            assert!(format!("{err:#}").contains("simulated sync failure"));
            assert!(err.to_string().contains("Save As"));
            // A collision happens before publication and must never carry
            // the same marker, even when both errors have the same kind.
            let collision = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            let err = commit_with_sync(collision, &path, false, |_| unreachable!()).unwrap_err();
            assert!(!err.is::<DirectorySyncFailed>());
        }
    }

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

    #[test]
    fn failed_staging_only_cleans_up_our_own_file() -> Result<()> {
        for replace in [false, true] {
            for interrupted in [false, true] {
                let dir = tempfile::tempdir()?;
                let path = dir.path().join("document.pdf");
                let moved = dir.path().join("moved");
                if replace {
                    fs::write(&path, b"original")?;
                }
                let expected = existing(&path)?;
                let mut foreign = None;
                let result = publish(&path, expected, b"complete", |file| {
                    file.write_all(b"part")?;
                    let staged = fs::read_dir(dir.path())?
                        .map(|item| item.unwrap().path())
                        .find(|item| *item != path)
                        .unwrap();
                    fs::rename(&staged, &moved)?;
                    fs::write(&staged, b"peer")?;
                    foreign = Some(staged);
                    if interrupted {
                        return Err(ErrorKind::StorageFull.into());
                    }
                    Ok(()) // Short successful write discovered by verification.
                });
                let error = result.unwrap_err();
                if interrupted {
                    assert_eq!(
                        error.downcast_ref::<std::io::Error>().unwrap().kind(),
                        ErrorKind::StorageFull
                    );
                } else {
                    assert!(error.to_string().contains("unexpected length"));
                }
                assert_eq!(existing(&path)?, expected);
                assert_eq!(fs::read(foreign.unwrap())?, b"peer");
                assert_eq!(fs::read(moved)?, b"part");
            }
        }
        Ok(())
    }

    #[test]
    fn replacing_the_temporary_name_neither_publishes_nor_deletes_the_replacement() -> Result<()> {
        for replace in [false, true] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("document.pdf");
            let moved = dir.path().join("moved");
            if replace {
                fs::write(&path, b"original")?;
            }
            let expected = existing(&path)?;
            let mut foreign = None;
            let result = publish(&path, expected, b"mine", |file| {
                file.write_all(b"mine")?;
                let staged = fs::read_dir(dir.path())?
                    .map(|item| item.unwrap().path())
                    .find(|item| *item != path)
                    .unwrap();
                fs::rename(&staged, &moved)?;
                fs::write(&staged, b"peer")?;
                foreign = Some(staged);
                Ok(())
            });
            assert!(result.unwrap_err().to_string().contains("replaced"));
            assert_eq!(existing(&path)?, expected);
            assert_eq!(fs::read(foreign.unwrap())?, b"peer");
            assert_eq!(fs::read(moved)?, b"mine");
        }
        Ok(())
    }

    #[test]
    fn late_write_failure_keeps_original_and_last_good_recovery_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shared.pdf");
        let copies = dir.path().join("recovery");
        let original = crate::convert::blank(300., 400.)?;
        let edited = crate::convert::blank(350., 400.)?;
        let hash = write(&path, &original, None)?;
        let store = crate::recovery::Store::new(&copies)?;
        store.write(1, path.clone(), 5, 0, &edited)?;
        for kind in [
            ErrorKind::StorageFull,
            ErrorKind::ConnectionReset,
            ErrorKind::TimedOut,
        ] {
            let result = publish(&path, Some(hash), &edited, |file| {
                file.write_all(&edited)?;
                Err(kind.into())
            });
            assert_eq!(
                result
                    .unwrap_err()
                    .downcast_ref::<std::io::Error>()
                    .unwrap()
                    .kind(),
                kind
            );
            assert_eq!(fs::read(&path)?, original);
            assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        }
        drop(store);
        let mut next = crate::recovery::Store::new(&copies)?;
        let (entries, warnings) = next.scan()?;
        assert!(warnings.is_empty());
        assert_eq!(entries.len(), 1);
        let restored = next.read(&entries[0])?;
        assert_eq!(restored, edited);
        write(&path, &restored, Some(hash))?;
        assert_eq!(fs::read(path)?, edited);
        Ok(())
    }

    #[test]
    fn a_second_process_cannot_replace_a_pdf_during_the_final_check() -> Result<()> {
        const CHILD: &str = "ASHINA_SAVE_CONFLICT_CHILD";
        if let Some(path) = std::env::var_os(CHILD) {
            let path = Path::new(&path);
            let expected = existing(path)?;
            assert_eq!(expected, Some(fingerprint(b"original")));
            assert!(write(path, b"competing save", expected).is_err());
            std::process::exit(75);
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shared.pdf");
        let hash = write(&path, b"original", None)?;
        let meta = fs::symlink_metadata(&path)?;
        let (_, guard) = checked_destination(&path, hash, Some(&meta))?;
        let result = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "file_save::tests::a_second_process_cannot_replace_a_pdf_during_the_final_check",
            ])
            .env(CHILD, &path)
            .output()?;
        assert_eq!(result.status.code(), Some(75), "{result:?}");
        assert_eq!(fs::read(&path)?, b"original");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        drop(guard);
        // Unix readers can keep the old inode open through the replacement.
        // A Windows reader may prevent replacement until it closes.
        #[cfg(unix)]
        let mut reader = File::open(&path)?;
        write(&path, b"mine", Some(hash))?;
        assert_eq!(fs::read(path)?, b"mine");
        #[cfg(unix)]
        {
            let mut previous = Vec::new();
            reader.read_to_end(&mut previous)?;
            assert_eq!(previous, b"original");
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn a_reader_denying_rename_preserves_the_original_and_allows_a_later_retry() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shared.pdf");
        let hash = write(&path, b"original", None)?;
        // Allow verification but deterministically deny deletion/rename.
        let reader = File::options().read(true).share_mode(1).open(&path)?;
        let error = write(&path, b"mine", Some(hash)).unwrap_err();
        assert!(error.to_string().contains("Save As"), "{error:#}");
        assert_eq!(fs::read(&path)?, b"original");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        drop(reader);
        write(&path, b"mine", Some(hash))?;
        assert_eq!(fs::read(path)?, b"mine");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn replacement_while_hashing_cannot_pass_on_the_old_file_handle() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("synced.pdf");
        let update = root.path().join("new-version");
        fs::write(&path, b"original").unwrap();
        let before = fs::symlink_metadata(&path).unwrap();
        let mut opened = File::open(&path).unwrap();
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
        let error = hash_open_destination(&path, &before, &mut opened).unwrap_err();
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
