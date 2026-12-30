//! Password-protected PDFs: opening them with their password, and protecting
//! a copy with AES-256 (PDF 2.0 security handler, revision 6).
use anyhow::{Context, Result, ensure};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Permissions};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Whether the PDF asks for a password before it can be opened.
pub fn needs_password(bytes: &[u8]) -> bool {
    matches!(
        hayro::hayro_syntax::Pdf::new(bytes.to_vec()),
        Err(hayro::hayro_syntax::LoadPdfError::Decryption(_))
    )
}

/// Credentials and file permissions travel with a document, never with a global editor.
#[derive(Clone)]
pub struct Protection(Arc<Policy>);

enum Policy {
    New(zeroize::Zeroizing<String>),
    Existing {
        state: Box<EncryptionState>,
        recovery: bool,
    },
    // Do not expose the decrypted source through save, export or a normal editing session.
    Restricted {
        original: Arc<[u8]>,
        permissions: Permissions,
        capabilities: crate::annotations::Capabilities,
        print: Option<(Arc<[u8]>, f32)>,
    },
}

pub struct Opened {
    clear: Arc<[u8]>,
    protection: Protection,
}

impl Opened {
    pub fn protection(&self) -> &Protection {
        &self.protection
    }

    pub fn into_worker(
        self,
        wake: impl Fn() + Send + 'static,
    ) -> (crate::viewer::Worker, Protection) {
        let worker = match self.protection.0.as_ref() {
            Policy::Restricted {
                original,
                permissions,
                capabilities,
                ..
            } => crate::viewer::Worker::restricted(
                self.clear,
                original.clone(),
                permissions.contains(Permissions::COPYABLE),
                capabilities.clone(),
                wake,
            ),
            _ => crate::viewer::Worker::from_bytes(self.clear, wake),
        };
        (worker, self.protection)
    }
}

impl Protection {
    pub fn new(password: zeroize::Zeroizing<String>) -> Self {
        Self(Arc::new(Policy::New(password)))
    }
    pub fn same_policy(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn restricted(&self) -> bool {
        matches!(self.0.as_ref(), Policy::Restricted { .. })
    }
    /// Only provide rasterized pages to the native print dialog. Its own
    /// "Save as PDF" must never expose the source objects or text.
    pub fn print_copy(&self) -> Result<Vec<u8>> {
        let Policy::Restricted {
            print: Some((clear, dpi)),
            ..
        } = self.0.as_ref()
        else {
            anyhow::bail!("Printing is not permitted for this PDF.");
        };
        let options = crate::sanitize::Options {
            comments: false,
            dpi: *dpi,
            ..Default::default()
        };
        Ok(crate::sanitize::prepare(clear, options, |_, _| true)?.0)
    }

    /// Recovery must never downgrade a protected document or leave readable
    /// metadata on disk. A permission password alone does not protect a copy.
    pub fn supports_recovery(&self) -> bool {
        match self.0.as_ref() {
            Policy::New(password) => !password.is_empty(),
            Policy::Existing { recovery, .. } => *recovery,
            Policy::Restricted { .. } => false,
        }
    }

    pub fn save(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        match self.0.as_ref() {
            Policy::New(password) => protect(bytes, password),
            Policy::Restricted { original, .. } => {
                ensure!(
                    bytes == original.as_ref(),
                    "The owner password is required to change this PDF."
                );
                Ok(original.to_vec())
            }
            Policy::Existing { state, .. } => {
                let mut doc = document_to_protect(bytes)?;
                if state.revision() <= 4 {
                    fresh_id(&mut doc);
                    let renewed = state.renew_legacy(&doc)?;
                    encrypt(doc, &renewed)
                } else {
                    encrypt(doc, state)
                }
            }
        }
    }
}

fn unrestricted(state: &EncryptionState) -> bool {
    let basic = Permissions::PRINTABLE
        | Permissions::COPYABLE
        | Permissions::MODIFIABLE
        | Permissions::ANNOTABLE;
    let required = if state.revision() == 2 {
        basic
    } else {
        basic
            | Permissions::PRINTABLE_IN_HIGH_QUALITY
            | Permissions::ASSEMBLABLE
            | Permissions::FILLABLE
    };
    state.permissions().contains(required)
}

/// Authenticate against the original dictionary before exposing any usable content.
pub fn open(bytes: Arc<[u8]>, password: &str) -> Result<Opened> {
    const WRONG: &str = "That password is not right. Try again.";
    let locked = Document::load_mem(&bytes)?;
    ensure!(locked.is_encrypted(), "Expected a password-protected PDF.");
    let owner = !password.is_empty() && locked.authenticate_owner_password(password).is_ok();
    let requires_password =
        !password.is_empty() && (!owner || locked.authenticate_user_password("").is_err());
    drop(locked);
    let mut doc =
        Document::load_mem_with_options(&bytes, lopdf::LoadOptions::with_password(password))
            .context(WRONG)?;
    let state = doc.encryption_state.take().context(WRONG)?;
    ensure!(
        !doc.is_encrypted() && !doc.get_pages().is_empty(),
        "Could not decrypt this PDF."
    );
    if state.revision() >= 4 {
        ensure!(
            [state.default_stream_filter(), state.default_string_filter()]
                .iter()
                .all(|name| state.crypt_filters().contains_key(*name)),
            "The PDF uses an unsupported encryption filter."
        );
    }
    let mut capabilities = crate::annotations::inspect(&doc);
    let restricted =
        (!owner && !unrestricted(&state)) || capabilities.signed || capabilities.certified;
    let clear: Arc<[u8]> = crate::content::serialize(&mut doc)?.into();
    let policy = if restricted {
        let permissions = if owner {
            Permissions::all()
        } else {
            state.permissions()
        };
        let print = permissions.contains(Permissions::PRINTABLE).then(|| {
            let high = state.revision() == 2
                || permissions.contains(Permissions::PRINTABLE_IN_HIGH_QUALITY);
            (clear.clone(), if high { 144. } else { 72. })
        });
        capabilities.encrypted = true;
        capabilities.unlocked = false;
        Policy::Restricted {
            original: bytes,
            capabilities,
            permissions,
            print,
        }
    } else {
        let recovery = requires_password
            && state.encrypt_metadata()
            && matches!(state.get_string_filter().method(), b"AESV2" | b"AESV3")
            && matches!(state.get_stream_filter().method(), b"AESV2" | b"AESV3");
        Policy::Existing {
            state: Box::new(state),
            recovery,
        }
    };
    Ok(Opened {
        clear,
        protection: Protection(Arc::new(policy)),
    })
}

/// Only an owner or an unrestricted user may obtain unprotected bytes.
pub fn unlock(bytes: &[u8], password: &str) -> Result<Vec<u8>> {
    let opened = open(bytes.into(), password)?;
    ensure!(
        !opened.protection.restricted(),
        "This document cannot be exported without its protection."
    );
    Ok(opened.clear.to_vec())
}

fn fresh_id(doc: &mut Document) {
    let id = lopdf::Object::String(
        rand::random::<[u8; 16]>().to_vec(),
        lopdf::StringFormat::Hexadecimal,
    );
    doc.trailer.set("ID", vec![id.clone(), id]);
}

fn document_to_protect(bytes: &[u8]) -> Result<Document> {
    let mut doc = Document::load_mem(bytes)?;
    ensure!(!doc.is_encrypted(), "This PDF is already protected.");
    ensure!(
        !crate::document::has_signatures(&doc),
        "Protecting a signed PDF would break its signatures."
    );
    if doc.trailer.get(b"ID").is_err() {
        fresh_id(&mut doc);
    }
    Ok(doc)
}

/// A copy that opens only with `password`. Anyone who opens it may print,
/// copy and edit it.
pub fn protect(bytes: &[u8], password: &str) -> Result<Vec<u8>> {
    ensure!(
        !password.is_empty() && password.chars().count() <= 127,
        "Choose a password of 1 to 127 characters"
    );
    let doc = document_to_protect(bytes)?;
    let key: [u8; 32] = rand::random();
    let owner = format!("{:032x}", rand::random::<u128>());
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: &owner,
        user_password: password,
        permissions: Permissions::all(),
    })
    .context("Could not set up the password")?;
    encrypt(doc, &state)
}

fn encrypt(mut doc: Document, state: &EncryptionState) -> Result<Vec<u8>> {
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    doc.prune_objects();
    let pages = doc.get_pages();
    ensure!(
        !pages.is_empty(),
        "The protected PDF would have no readable pages."
    );
    let file_id = doc
        .trailer
        .get(b"ID")?
        .as_array()?
        .first()
        .context("Missing document identifier")?
        .as_str()?
        .to_vec();
    let objects = doc
        .objects
        .values()
        .filter(|obj| !matches!(obj.type_name(), Ok(b"ObjStm" | b"XRef" | b"Linearized")))
        .count();
    doc.encrypt(state).context("Could not protect the PDF")?;
    doc.trailer.remove(b"Prev");
    doc.trailer.remove(b"XRefStm");
    let mut out = vec![];
    doc.save_to(&mut out)?;
    drop(doc);
    Document::verify_encrypted_save(&out, state, &pages, objects, &file_id)
        .context("The protected copy could not be verified. The original was left unchanged")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_save_reopens_and_detects_incomplete_or_mismatched_output() -> Result<()> {
        let clear = crate::convert::blank(220., 310.)?;
        let password = "test-only-secret";
        let bytes = protect(&clear, password)?;
        let opened = open(bytes.clone().into(), password)?;
        let protection = opened.protection();
        assert!(protection.supports_recovery());
        let next = protection.save(&clear)?;
        assert!(open(next.clone().into(), "incorrect").is_err());
        assert!(open(next.clone().into(), password).is_ok());
        let Policy::Existing { state, .. } = protection.0.as_ref() else {
            unreachable!()
        };
        let doc =
            Document::load_mem_with_options(&next, lopdf::LoadOptions::with_password(password))?;
        let id = doc.trailer.get(b"ID")?.as_array()?[0].as_str()?;
        let count = doc.objects.len();
        let pages = doc.get_pages();
        Document::verify_encrypted_save(&next, state, &pages, count, id)?;
        assert!(Document::verify_encrypted_save(&clear, state, &pages, count, id).is_err());
        assert!(Document::verify_encrypted_save(&next[..10], state, &pages, count, id).is_err());
        assert!(Document::verify_encrypted_save(&next, state, &pages, count + 1, id).is_err());
        assert!(
            Document::verify_encrypted_save(&next, state, &BTreeMap::new(), count, id).is_err()
        );
        assert!(Document::verify_encrypted_save(&next, state, &pages, count, b"wrong id").is_err());
        Ok(())
    }
}
