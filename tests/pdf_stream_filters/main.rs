//! Exercise the readers used for viewing (Hayro) and rewriting (lopdf), and
//! Ashina's own writers. All input PDFs are built in memory.
mod budgets;
#[path = "../support/cases.rs"]
mod config;
mod encode;
mod images;
mod predictors;

use hayro::hayro_syntax::{Filter, Pdf, object::Stream as ReadStream};
use lopdf::{Document, Stream, dictionary};
use mypdf_milestone0::{content, security};
use proptest::{prelude::*, test_runner::FileFailurePersistence};
use std::io::Read;

fn cases(n: u32) -> ProptestConfig {
    ProptestConfig {
        failure_persistence: Some(Box::new(FileFailurePersistence::WithSource("regressions"))),
        ..config::cases(n)
    }
}

// Keep arbitrary binary data out of the page operator stream. The custom page
// entry keeps the test stream reachable through pruning, encryption and save.
fn document(mut doc: Document, stream: Stream) -> Vec<u8> {
    let pages = doc.new_object_id();
    let image = stream.dict.has(b"Subtype");
    let probe = doc.add_object(stream);
    let mut page = dictionary! {
        "Type"=>"Page", "Parent"=>pages, "Probe"=>probe,
        "MediaBox"=>vec![0.into(), 0.into(), 100.into(), 100.into()],
        "Resources"=>dictionary!{},
    };
    if image {
        page.set(
            "Resources",
            dictionary! {"XObject"=>dictionary!{"Im"=>probe}},
        );
        let contents = Stream::new(dictionary! {}, b"q 100 0 0 100 0 0 cm /Im Do Q".to_vec());
        page.set("Contents", doc.add_object(contents));
    }
    let page = doc.add_object(page);
    doc.objects.insert(
        pages,
        dictionary! {
            "Type"=>"Pages", "Kids"=>vec![page.into()], "Count"=>1
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages});
    doc.trailer.set("Root", catalog);
    content::serialize(&mut doc).unwrap()
}

fn pdf(stream: Stream) -> Vec<u8> {
    document(Document::with_version("1.7"), stream)
}

fn probe(pdf: &Pdf) -> ReadStream<'_> {
    pdf.pages()[0].raw().get(b"Probe").unwrap()
}

fn read_probe(doc: &Document) -> &Stream {
    doc.get_dictionary(doc.get_pages()[&1])
        .unwrap()
        .get_deref(b"Probe", doc)
        .unwrap()
        .as_stream()
        .unwrap()
}

fn check_viewer(stream: Stream, expected: &[u8]) {
    let names = stream.filters().unwrap();
    let pdf = Pdf::new(pdf(stream.clone())).unwrap();
    let parsed = probe(&pdf);
    // Hayro can skip unknown filter names. Check dispatch even for empty inputs.
    assert_eq!(parsed.filters().len(), names.len());
    for (filter, name) in parsed.filters().iter().zip(names) {
        assert!(names_for(*filter).contains(&name));
    }
    assert_eq!(
        parsed.decoded().unwrap().as_ref(),
        expected,
        "Hayro {:?}",
        parsed.filters()
    );
}

// Exhaustive so a new filter in the PDF reader requires a coverage review.
fn names_for(filter: Filter) -> &'static [&'static [u8]] {
    match filter {
        Filter::AsciiHexDecode => &[b"ASCIIHexDecode", b"AHx"],
        Filter::Ascii85Decode => &[b"ASCII85Decode", b"A85"],
        Filter::FlateDecode => &[b"FlateDecode", b"Fl"],
        Filter::LzwDecode => &[b"LZWDecode", b"LZW"],
        Filter::RunLengthDecode => &[b"RunLengthDecode", b"RL"],
        Filter::CcittFaxDecode => &[b"CCITTFaxDecode", b"CCF"],
        Filter::Jbig2Decode => &[b"JBIG2Decode"],
        Filter::DctDecode => &[b"DCTDecode", b"DCT"],
        Filter::JpxDecode => &[b"JPXDecode"],
        Filter::Crypt => &[b"Crypt"],
    }
}

fn check_both(stream: Stream, expected: &[u8]) {
    assert_eq!(
        stream.get_plain_content().unwrap(),
        expected,
        "lopdf {:?}",
        stream.dict
    );
    check_viewer(stream, expected);
}

fn filtered(name: &str, encoded: Vec<u8>) -> Stream {
    Stream::new(dictionary! {"Filter"=>name}, encoded)
}

fn check_binary(bytes: &[u8], level: u32) {
    for (name, encoded) in [
        ("ASCIIHexDecode", encode::hex(bytes)),
        ("ASCII85Decode", encode::ascii85(bytes)),
        ("RunLengthDecode", encode::run_length(bytes)),
        ("FlateDecode", encode::flate(bytes, level)),
        ("LZWDecode", encode::lzw(bytes, true)),
    ] {
        let stream = filtered(name, encoded);
        assert_eq!(
            stream.get_plain_content_with_limit(bytes.len()).unwrap(),
            bytes,
            "{name}"
        );
        if !bytes.is_empty() {
            assert!(
                stream
                    .get_plain_content_with_limit(bytes.len() - 1)
                    .is_err(),
                "{name}"
            );
        }
        check_both(stream, bytes);
    }
    check_both(
        Stream::new(
            dictionary! {
                "Filter"=>"LZWDecode", "DecodeParms"=>dictionary!{"EarlyChange"=>0}
            },
            encode::lzw(bytes, false),
        ),
        bytes,
    );
}

fn binary() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        4 => prop::collection::vec(any::<u8>(), 0..1025),
        2 => (any::<u8>(), 0..520usize).prop_map(|(b, n)| vec![b; n]),
        1 => prop::collection::vec((any::<u8>(), 1..151usize), 1..15)
            .prop_map(|runs| runs.into_iter().flat_map(|(b, n)| std::iter::repeat_n(b, n)).collect()),
    ]
}

proptest! {
    #![proptest_config(cases(64))]

    #[test]
    fn lossless_filters(bytes in binary(), level in 0..=9u32) {
        check_binary(&bytes, level);
    }

    #[test]
    fn chains_decode_in_declared_order(bytes in binary()) {
        let encoded = encode::ascii85(&encode::flate(&encode::run_length(&bytes), 6));
        check_both(Stream::new(dictionary!{
            "Filter"=>vec!["ASCII85Decode".into(), "FlateDecode".into(), "RunLengthDecode".into()]
        }, encoded), &bytes);
    }

    #[test]
    fn brotli_lopdf_extension(bytes in binary()) {
        let mut encoded = Vec::new();
        brotli::CompressorReader::new(&bytes[..], 4096, 3, 16).read_to_end(&mut encoded).unwrap();
        let stream = filtered("BrotliDecode", encoded);
        assert_eq!(stream.get_plain_content().unwrap(), bytes);
    }

    #[test]
    fn crypt_methods(bytes in binary(), key in any::<[u8; 32]>(), id in 1..4096u32) {
        use lopdf::encryption::crypt_filters::{
            Aes128CryptFilter, Aes256CryptFilter, CryptFilter, IdentityCryptFilter, Rc4CryptFilter,
        };
        let methods: [(&dyn CryptFilter, usize); 4] = [
            (&IdentityCryptFilter, 0), (&Rc4CryptFilter, 16),
            (&Aes128CryptFilter, 16), (&Aes256CryptFilter, 32),
        ];
        for (method, n) in methods {
            let object_key = method.compute_key(&key[..n], (id, 0)).unwrap();
            let encrypted = method.encrypt(&object_key, &bytes).unwrap();
            if n == 0 {
                assert_eq!(encrypted, bytes);
            } else if method.method().starts_with(b"AES") {
                assert_eq!(encrypted.len(), 16 * (bytes.len() / 16 + 2));
            }
            assert_eq!(method.decrypt(&object_key, &encrypted).unwrap(), bytes);
        }
    }

    #[test]
    fn flate_writer_preserves_data_and_does_not_double_encode(bytes in binary()) {
        let mut plain = bytes;
        plain.extend([0; 1024]); // Force the writer's compression-savings threshold.
        let mut stream = Stream::new(dictionary!{}, plain.clone());
        stream.compress().unwrap();
        assert_eq!(stream.filters().unwrap(), [b"FlateDecode".as_slice()]);
        let encoded = stream.content.clone();
        stream.compress().unwrap();
        assert_eq!(stream.content, encoded);
        check_both(stream, &plain);
    }
}

#[test]
fn invalid_packets_do_not_succeed_as_plain_data() {
    for (filter, data) in [
        ("ASCIIHexDecode", b"X>".as_slice()),
        ("ASCII85Decode", b"uuuuu~>"),
    ] {
        let stream = filtered(filter, data.to_vec());
        assert!(stream.get_plain_content().is_err(), "{filter}");
        let parsed = Pdf::new(pdf(stream)).unwrap();
        assert!(probe(&parsed).decoded().is_err(), "{filter}");
    }
}

#[test]
fn truncated_repeat_does_not_invent_a_byte() {
    // lopdf salvages complete runs. Hayro rejects a missing repeat value.
    let stream = filtered("RunLengthDecode", vec![0, 42, 255]);
    assert_eq!(stream.get_plain_content().unwrap(), [42]);
    let parsed = Pdf::new(pdf(stream)).unwrap();
    assert!(probe(&parsed).decoded().is_err());
}

#[test]
fn code_width_changes_and_dictionary_resets() {
    use rand::{RngCore, SeedableRng, rngs::StdRng};
    let mut noise = [0; 16384];
    StdRng::seed_from_u64(42).fill_bytes(&mut noise);
    check_binary(&noise, 9);
}

#[test]
fn partial_groups_and_packet_boundaries() {
    for n in [0, 1, 2, 3, 4, 5, 127, 128, 129, 255, 256, 257] {
        check_binary(&vec![0; n], 0);
        check_binary(&(0..n).map(|i| i as u8).collect::<Vec<_>>(), 1);
    }
    check_both(
        filtered("ASCIIHexDecode", b"4a 6\r\nf F>ignored".to_vec()),
        b"Jo\xf0",
    );
    check_both(
        filtered("ASCII85Decode", b"z 87cUR\tDZ~>".to_vec()),
        b"\0\0\0\0Hello",
    );
    check_both(
        filtered("RunLengthDecode", vec![1, 9, 8, 255, 7, 128, 255, 6]),
        &[9, 8, 7, 7],
    );
    // Clear, literal 'A', EOD, packed most-significant bit first.
    check_both(filtered("LZWDecode", vec![0x80, 0x10, 0x60, 0x20]), b"A");
}

#[test]
fn short_filter_names_in_the_viewer() {
    let bytes = b"Hello\x00\xff";
    for (name, encoded) in [
        ("AHx", encode::hex(bytes)),
        ("A85", encode::ascii85(bytes)),
        ("RL", encode::run_length(bytes)),
        ("Fl", encode::flate(bytes, 6)),
        ("LZW", encode::lzw(bytes, true)),
    ] {
        check_viewer(filtered(name, encoded), bytes);
    }
}

proptest! {
    #![proptest_config(cases(6))]

    #[test]
    fn password_protection_round_trips_stream_bytes(bytes in binary(), password in "[a-zA-Z0-9]{4,18}") {
        let encoded = encode::flate(&bytes, 6);
        let protected = security::protect(&pdf(filtered("FlateDecode", encoded.clone())), &password).unwrap();
        assert!(security::needs_password(&protected));
        assert!(security::unlock(&protected, "wrong password").is_err());
        let opened = Pdf::new_with_password(protected.clone(), &password).unwrap();
        assert_eq!(probe(&opened).raw_data().as_ref(), encoded);
        assert_eq!(probe(&opened).decoded().unwrap().as_ref(), bytes);
        let unlocked = security::unlock(&protected, &password).unwrap();
        let doc = content::editable(&unlocked).unwrap();
        assert_eq!(read_probe(&doc).content, encoded);
        assert_eq!(read_probe(&doc).get_plain_content().unwrap(), bytes);
    }
}

#[test]
fn consecutive_line_feeds_in_the_encrypted_user_key_survive_reopening() {
    // A synthetic PDF from security::protect whose random 32-byte /UE contains
    // two adjacent LFs. A property-test seed alone cannot reproduce the key.
    let bytes = include_bytes!("adjacent-lf.pdf");
    assert!(Pdf::new_with_password(bytes.to_vec(), "wrong").is_err());
    let opened = Pdf::new_with_password(bytes.to_vec(), "test-copy").unwrap();
    assert_eq!(probe(&opened).decoded().unwrap().as_ref(), b"roundtrip");
}

#[test]
fn literal_strings_preserve_separate_line_endings() {
    use hayro::hayro_syntax::object::String as PdfString;
    use hayro::hayro_syntax::reader::{Reader, ReaderExt};

    for eol in [b"\r".as_slice(), b"\n", b"\r\n"] {
        for next in [b"\r".as_slice(), b"\n", b"\r\n"] {
            if eol == b"\r" && next.starts_with(b"\n") {
                continue; // A CR followed by LF forms a single marker.
            }
            for (prefix, expected) in [(b"(x".as_slice(), b"x\n\ny".as_slice()), (b"(x\\", b"x\ny")]
            {
                let raw = [prefix, eol, next, b"y)"].concat();
                let value = Reader::new(&raw)
                    .read_without_context::<PdfString<'_>>()
                    .unwrap();
                assert_eq!(value.as_bytes(), expected, "{raw:?}");
            }
        }
    }
}

#[test]
fn explicit_crypt_filter_is_not_silently_decoded_as_plaintext() {
    let stream = Stream::new(
        dictionary! {
            "Filter"=>"Crypt", "DecodeParms"=>dictionary!{"Name"=>"Identity"}
        },
        b"identity".to_vec(),
    );
    assert!(stream.decompressed_content().is_err());
    let parsed = Pdf::new(pdf(stream)).unwrap();
    assert_eq!(probe(&parsed).filters().as_slice(), &[Filter::Crypt]);
    assert!(probe(&parsed).decoded().is_err());
}
