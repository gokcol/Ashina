use lopdf::{
    Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary,
    encryption::crypt_filters::{
        Aes128CryptFilter, Aes256CryptFilter, CryptFilter, Rc4CryptFilter,
    },
};
use mypdf_milestone0::viewer;
use std::{collections::BTreeMap, sync::Arc};

pub fn make_pdf(ops: &[u8]) -> Document {
    let mut doc = Document::with_version("1.7");
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let parent = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let stream = doc.add_object(Stream::new(dictionary! {}, ops.to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => parent,
        "Resources" => dictionary!{"Font" => dictionary!{"F" => font}},
        "MediaBox" => vec![0.into(),0.into(),500.into(),500.into()],
        "Contents" => stream,
    });
    doc.objects.insert(
        parent,
        dictionary! {"Type"=>"Pages", "Kids"=>vec![page.into()], "Count"=>1}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>parent});
    doc.trailer.set("Root", catalog);
    let id = Object::string_literal("ashina-audit-012");
    doc.trailer.set("ID", vec![id.clone(), id]);
    doc
}
pub fn write(mut doc: Document) -> Vec<u8> {
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}
pub fn text(bytes: &[u8]) -> Option<String> {
    let pdf = hayro::hayro_syntax::Pdf::new(bytes.to_vec()).ok()?;
    let page = pdf.pages().first()?;
    Some(viewer::extract_page(page, &hayro::hayro_interpret::InterpreterCache::new()).text)
}
pub const OPS: &[u8] = b"BT /F 14 Tf 30 300 Td (Synthetic) Tj ET";
pub const OWNER: &str = "synthetic-owner";
pub const USER: &str = "synthetic-user";
pub const CASES: [(i64, &str); 6] = [
    (2, "RC4-40"),
    (3, "RC4-128"),
    (4, "RC4-128"),
    (4, "AES-128"),
    (5, "AES-256"),
    (6, "AES-256"),
];
#[allow(deprecated)]
pub fn encrypted((r, alg): (i64, &str), permissions: Permissions, user_password: &str) -> Vec<u8> {
    let owner_password = OWNER;
    let file_encryption_key = &[12u8; 32];
    let mut doc = make_pdf(OPS);
    let document = &doc;
    let f: Arc<dyn CryptFilter> = match alg {
        "AES-256" => Arc::new(Aes256CryptFilter),
        "AES-128" => Arc::new(Aes128CryptFilter),
        _ => Arc::new(Rc4CryptFilter),
    };
    let crypt_filters = BTreeMap::from([(b"StdCF".to_vec(), f)]);
    let stream_filter = b"StdCF".to_vec();
    let string_filter = stream_filter.clone();
    let encrypt_metadata = true;
    let v = match r {
        2 => EncryptionVersion::V1 {
            document,
            owner_password,
            user_password,
            permissions,
        },
        3 => EncryptionVersion::V2 {
            document,
            owner_password,
            user_password,
            key_length: 128,
            permissions,
        },
        4 => EncryptionVersion::V4 {
            document,
            owner_password,
            user_password,
            permissions,
            crypt_filters,
            string_filter,
            stream_filter,
            encrypt_metadata,
        },
        5 => EncryptionVersion::R5 {
            owner_password,
            user_password,
            permissions,
            crypt_filters,
            string_filter,
            stream_filter,
            encrypt_metadata,
            file_encryption_key,
        },
        _ => EncryptionVersion::V5 {
            owner_password,
            user_password,
            permissions,
            crypt_filters,
            string_filter,
            stream_filter,
            encrypt_metadata,
            file_encryption_key,
        },
    };
    let state = EncryptionState::try_from(v).unwrap();
    assert_eq!(state.revision(), r);
    doc.encrypt(&state).unwrap();
    write(doc)
}
