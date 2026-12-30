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
