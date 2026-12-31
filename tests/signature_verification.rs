//! Independently generated OpenSSL 4.1 test certificates and detached CMS.
//! All samples were verified by OpenSSL at creation. No private keys, user
//! documents, external programs or machine trust settings are required.
use mypdf_milestone0::{document, signature_edit, signing};
use underskrift::{
    DigestAlgorithm,
    error::VerifyError,
    trust::TrustStoreSet,
    verify::{SignatureVerifier, cms_verify::verify_cms, integrity},
};

// One blank page, implicit widget, nested field, inline signature value,
// PKCS#7 detached, rsaEncryption with SHA-384. Includes a synthetic issuer.
const NESTED: &[u8] = include_bytes!("signature_verification/nested-rsa.pdf");

#[tokio::test]
async fn command_line_signing_reuses_the_named_request_and_its_position() -> anyhow::Result<()> {
    use mypdf_milestone0::{
        content, convert,
        form_design::{self, FieldType, Properties},
        forms, identity, pages,
    };
    let name = "Reviewer";
    let rect = [134., 390., 482., 460.];
    let blank = pages::apply(
        &convert::blank(595., 842.)?,
        &pages::Operation::InsertBlank {
            at: 1,
            width: 595.,
            height: 842.,
        },
    )?;
    let (source, id) = form_design::add(
        &blank,
        1,
        rect,
        FieldType::Signature,
        &Properties::new(FieldType::Signature, name),
    )?;
    let identity = identity::create("Review QA", "signature-test-only", true)?;
    let signer = identity::FileSigner::load(&identity.pkcs12, "signature-test-only", None)?;
    for visible in [true, false] {
        let mut doc = lopdf::Document::load_mem(&source)?;
        let bounds = doc.get_dictionary(id)?.get(b"Rect")?.clone();
        let indirect_bounds = doc.add_object(bounds);
        doc.get_dictionary_mut(id)?.set("Rect", indirect_bounds);
        if !visible {
            let indirect = doc.add_object(lopdf::Object::string_literal(name));
            doc.get_dictionary_mut(id)?.set("T", indirect);
        }
        let input = content::serialize(&mut doc)?;
        let signed = signing::sign(&input, &signer, name, visible).await?;
        assert!(signed.starts_with(&input));
        let fields = forms::fields(&signed)?;
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].widgets[0].page, 1);
        assert_eq!(fields[0].widgets[0].rect, rect);
        assert_eq!(
            signature_edit::signature_fields(&signed)?[0].rect,
            Some(rect)
        );
        let report = signing::verify(&signed, Some(&identity.certificate_der))?;
        assert_eq!(report.len(), 1);
        let sig = &report[0];
        assert_eq!(sig.field_id, id);
        assert_eq!(sig.field, name);
        assert!(sig.crypto_valid && sig.digest_matches && sig.byte_range_valid);
        assert!(sig.covers_current_file && sig.trusted);
        assert!(
            signing::sign(&signed, &signer, name, visible)
                .await
                .is_err()
        );
        let cleared = signature_edit::remove_signature(&signed, name)?;
        assert!(cleared.starts_with(&signed));
        assert!(signing::verify(&cleared, None)?.is_empty());
        assert_eq!(signing::empty_signature_field(&cleared, name), Some(id));
    }
    let mut locked = lopdf::Document::load_mem(&source)?;
    locked.get_dictionary_mut(id)?.set("Ff", 1);
    let locked = content::serialize(&mut locked)?;
    assert!(signing::empty_signature_field(&locked, name).is_none());
    assert!(signing::sign(&locked, &signer, name, true).await.is_err());
    let (conflicting, second) = form_design::add(
        &source,
        0,
        rect,
        FieldType::Signature,
        &Properties::new(FieldType::Signature, "Other"),
    )?;
    let mut doc = lopdf::Document::load_mem(&conflicting)?;
    doc.get_dictionary_mut(second)?
        .set("T", lopdf::Object::string_literal(name));
    let ambiguous = content::serialize(&mut doc)?;
    assert!(signing::empty_signature_field(&ambiguous, name).is_none());
    assert!(
        signing::sign(&ambiguous, &signer, name, true)
            .await
            .is_err()
    );
    Ok(())
}

#[test]
fn rsa_digest_and_exact_leaf_trust_are_independent_of_issuer_trust() {
    let report = SignatureVerifier::new(&TrustStoreSet::new())
        .allow_online(false)
        .verify_pdf(NESTED)
        .unwrap();
    let signature = &report.signatures[0];
    assert_eq!(
        signature.signature_algorithm_oid.as_deref(),
        Some("1.2.840.113549.1.1.1")
    );
    let leaf = signature.signer_cert_der.as_deref().unwrap();
    let issuer = &signature.chain_certs_der[0];
    let checked = signing::verify(NESTED, Some(leaf)).unwrap();
    assert_eq!(checked.len(), 1);
    let result = &checked[0];
    assert!(result.crypto_valid && result.digest_matches && result.byte_range_valid);
    assert!(!result.binding_required && !result.verification_incomplete);
    assert_eq!(result.status, "Valid");
    assert_eq!(
        result.trusted_by.as_deref(),
        Some("your trusted certificates")
    );
    assert!(
        !result
            .issues
            .iter()
            .any(|issue| issue.contains("digest") || issue.contains("messageDigest")),
        "{:?}",
        result.issues
    );
    let other = signing::verify(NESTED, Some(issuer)).unwrap();
    assert!(!other[0].trusted);
    assert_eq!(other[0].status, "ValidButUntrusted");
}

#[test]
fn nested_inline_signature_protects_document_and_matches_its_field() {
    let doc = lopdf::Document::load_mem(NESTED).unwrap();
    assert!(document::has_signatures(&doc));
    assert!(!signature_edit::is_unlocked(&doc));
    let fields = signature_edit::signature_fields(NESTED).unwrap();
    assert_eq!(fields.len(), 1);
    assert!(fields[0].signed);
    let evidence = signing::verify(NESTED, None).unwrap();
    assert_eq!(evidence[0].field_id, fields[0].id);
    assert_eq!(evidence[0].field, fields[0].name);
    assert_eq!(evidence[0].revision_end, Some(NESTED.len()));
    assert_eq!(
        signature_edit::signed_revision(NESTED, &fields[0].name).unwrap(),
        NESTED
    );
    signature_edit::unlock(NESTED).unwrap();
    assert!(signature_edit::is_unlocked(&doc));
}

#[test]
fn cms_requires_one_signer_per_pdf_field() {
    // Ordinary co-signature of the same message by two synthetic people.
    let both = include_bytes!("signature_verification/two-signers.der");
    let digest = DigestAlgorithm::Sha256.digest(b"Ashina CMS test");
    assert!(matches!(verify_cms(both, &digest),
        Err(VerifyError::CmsVerification(reason)) if reason.contains("exactly one signer")));
}

#[test]
fn missing_attributes_and_unsupported_digest_are_inconclusive() {
    let no_attrs = include_bytes!("signature_verification/without-attributes.der");
    let digest = DigestAlgorithm::Sha256.digest(b"Ashina CMS test");
    assert!(matches!(
        verify_cms(no_attrs, &digest),
        Err(VerifyError::MissingEvidence(_))
    ));
    // SHA-224 is a valid OpenSSL option outside the supported digest list.
    let unsupported = include_bytes!("signature_verification/unsupported-digest.der");
    assert!(matches!(
        verify_cms(unsupported, &[]),
        Err(VerifyError::UnsupportedAlgorithm(_))
    ));
}

#[test]
fn truncated_ranges_never_produce_partial_hashes() {
    let bytes = b"ABC<0000>DEF";
    for range in [[0, 3, 9, 4], [0, 3, usize::MAX, 1], [usize::MAX, 1, 9, 3]] {
        assert!(!integrity::verify_byte_range(bytes, &range, DigestAlgorithm::Sha256).valid);
        assert!(
            integrity::compute_byte_range_hash(bytes, &range, DigestAlgorithm::Sha384).is_empty()
        );
        assert!(
            integrity::compute_byte_range_hash(bytes, &range, DigestAlgorithm::Sha512).is_empty()
        );
    }
    assert!(!integrity::verify_byte_range(bytes, &[0, 3, 3, 9], DigestAlgorithm::Sha256).valid);
}
