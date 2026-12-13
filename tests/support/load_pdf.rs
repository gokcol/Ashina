//! Synthetic multi-page text + shared uncompressed scan. No user data or system fonts.
use lopdf::{Document, Object, Stream, dictionary};

pub fn report(count: u32, side: u32) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let pixels = (0..side * side).map(|i| (i ^ (i >> 8)) as u8).collect();
    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type"=>"XObject","Subtype"=>"Image","ColorSpace"=>"DeviceGray",
            "Width"=>side,"Height"=>side,"BitsPerComponent"=>8
        },
        pixels,
    ));
    let resources = doc.add_object(dictionary! {
        "Font"=>dictionary!{"F1"=>font}, "XObject"=>dictionary!{"Scan"=>image}
    });
    let mut kids = Vec::new();
    for n in 1..=count {
        let contents = format!(
            "q 320 0 0 210 40 35 cm /Scan Do Q\nBT /F1 16 Tf 40 440 Td (Synthetic page {n}) Tj ET\n"
        );
        let stream = doc.add_object(Stream::new(dictionary! {}, contents.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages, "Resources"=>resources,
            "MediaBox"=> vec![0.into(),0.into(),400.into(),500.into()], "Contents"=>stream
        });
        kids.push(Object::Reference(page));
    }
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type"=>"Pages","Kids"=>kids,"Count"=>count
        }),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut pdf = vec![];
    doc.save_to(&mut pdf).unwrap();
    pdf
}
