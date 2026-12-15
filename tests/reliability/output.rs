use super::fixture::*;
use mypdf_milestone0::{
    compress, content, document, identity, properties, redact, sanitize, signing, viewer,
};
use proptest::prelude::*;
use std::sync::OnceLock;

proptest! {
    #![proptest_config(super::config::cases(8))]
    #[test]
    fn signature_covers_the_input_and_detects_changes(
        field in "Sig[A-Za-z0-9_]{1,12}",
        visible in any::<bool>()
    ) {
        static SIGNER: OnceLock<identity::FileSigner> = OnceLock::new();
        static SOURCE: OnceLock<Vec<u8>> = OnceLock::new();
        let input =
            SOURCE.get_or_init(|| document::fixture(&document::default_font().unwrap()).unwrap());
        let password = "synthetic-test-password-only";
        let signer = SIGNER.get_or_init(|| {
            let id = identity::create("Ashina QA", password, true).unwrap();
            identity::FileSigner::load(&id.pkcs12, password, None).unwrap()
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut signed = runtime
            .block_on(signing::sign(input, signer, &field, visible))
            .unwrap();
        prop_assert!(signed.starts_with(input));
        let checks = signing::verify(&signed, None).unwrap();
        prop_assert_eq!(checks.len(), 1);
        prop_assert!(checks[0].crypto_valid && checks[0].digest_matches);
        prop_assert!(
            runtime
                .block_on(signing::sign(&signed, signer, &field, visible))
                .is_err()
        );
        prop_assert!(content::editable(&signed).is_err());
        // The PDF header's minor version is covered by the byte range, but
        // changing it leaves all offsets and signature objects readable.
        signed[7] = if signed[7] == b'6' { b'7' } else { b'6' };
        prop_assert!(!signing::verify(&signed, None).unwrap()[0].digest_matches);
    }

    #[test]
    fn export_and_redaction_preserve_only_intended_content(
        word in "Private[A-Z]{3,8}", level in 0..compress::Level::ALL.len(), flatten in any::<bool>()
    ) {
        let cmd = format!("BT /F 14 Tf 30 300 Td ({word}) Tj 0 -100 Td (Keep) Tj ET");
        let original = write(make_pdf(cmd.as_bytes()));
        let mut metadata = properties::Metadata::default();
        metadata.fields[0] = word.clone();
        let original = properties::update(&original, &metadata).unwrap();
        let (smaller, _) = compress::reduce(&original, compress::Level::ALL[level]).unwrap();
        prop_assert_eq!(text(&smaller), text(&original));
        let options = sanitize::Options { hidden: false, ..Default::default() };
        let (clean, _) = sanitize::prepare(&smaller, options, |_, _| true).unwrap();
        prop_assert_eq!(text(&clean), text(&original));
        prop_assert!(properties::read(&clean).unwrap().metadata.fields[0].is_empty());
        let area = redact::Area { page: 0, rect: [15., 170., 300., 220.] };
        let method = if flatten { redact::Method::Flatten } else { redact::Method::Precise };
        let options = redact::Options { method, ..Default::default() };
        let (removed, _) = redact::apply(&clean, &[area], &options).unwrap();
        let after = text(&removed).unwrap();
        prop_assert!(!after.contains(&word));
        if !flatten { prop_assert!(after.contains("Keep")); }
        let pdf = content::editable(&removed).unwrap();
        for stream in pdf.objects.values().filter_map(|o| o.as_stream().ok()) {
            let data = stream.get_plain_content().unwrap_or_else(|_| stream.content.clone());
            prop_assert!(!data.windows(word.len()).any(|w| w == word.as_bytes()));
        }
        let ([w,h], rgba) = viewer::PageRenderer::new(&removed).unwrap().render(0, 1.).unwrap();
        prop_assert_eq!((w, h), (500, 500));
        let offset = 4 * (190*500+25);
        prop_assert!(rgba[offset..offset+3].iter().all(|v| *v < 20));
    }
}
