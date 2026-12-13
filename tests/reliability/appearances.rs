use lopdf::{Document, Object};
use mypdf_milestone0::{
    annotations::{self as ann, Annotation, Kind, Markup, Style},
    convert, document,
    form_design::{self, FieldType, Properties},
    forms,
    pdf_font::PdfFont,
    review::{Reply, Review},
    viewer::PageRenderer,
};
use proptest::prelude::*;

fn stream<'a>(doc: &'a Document, object: &Object) -> &'a lopdf::Stream {
    doc.get_object(object.as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap()
}
fn normal_appearance(doc: &Document, id: lopdf::ObjectId) -> Vec<u8> {
    let normal = doc
        .get_dictionary(id)
        .unwrap()
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap();
    stream(doc, normal).get_plain_content().unwrap()
}
fn rgba(bytes: &[u8]) -> Vec<u8> {
    PageRenderer::new(bytes).unwrap().render(0, 1.).unwrap().1
}

proptest! {
    #![proptest_config(super::config::cases(12))]
    #[test]
    fn generated_appearance_metrics_match_font_and_utf16(
        value in "[a-zA-Z çğİÖşÜÄß0-9?!]{1,32}",
        size in 6..72u32
    ) {
        let raw = std::fs::read(document::default_font().unwrap()).unwrap();
        let mut doc = Document::new();
        let font = PdfFont::embed_bytes(&mut doc, &value, raw.clone()).unwrap();
        let face = ttf_parser::Face::parse(&raw, 0).unwrap();
        let root = doc.get_dictionary(font.id).unwrap();
        let unicode = String::from_utf8(
            stream(&doc, root.get(b"ToUnicode").unwrap())
                .content
                .clone(),
        )
        .unwrap();
        let cid = doc
            .get_dictionary(
                root.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
                    .as_reference()
                    .unwrap(),
            )
            .unwrap();
        let widths = cid.get(b"W").unwrap().as_array().unwrap();
        let map = &stream(&doc, cid.get(b"CIDToGIDMap").unwrap()).content;
        let encoded = font.hex(&value).unwrap();
        prop_assert_eq!(encoded.len(), value.chars().count() * 4);
        let mut advance = 0.;
        for (i, ch) in value.chars().enumerate() {
            let code = &encoded[4 * i..4 * i + 4];
            let idx = usize::from_str_radix(code, 16).unwrap();
            let glyph = face.glyph_index(ch).unwrap();
            let width =
                face.glyph_hor_advance(glyph).unwrap() as f32 * 1000. / face.units_per_em() as f32;
            advance += width;
            prop_assert_eq!(
                u16::from_be_bytes([map[idx * 2], map[idx * 2 + 1]]),
                glyph.0
            );
            prop_assert_eq!(widths[2 * (idx - 1)].as_i64().unwrap(), idx as i64);
            prop_assert!(
                (widths[2 * idx - 1].as_array().unwrap()[0]
                    .as_float()
                    .unwrap()
                    - width)
                    .abs()
                    < 0.01
            );
            let mapping = format!("<{code}> <{:04X}>", ch as u32);
            prop_assert!(unicode.contains(&mapping));
        }
        prop_assert!(
            (font.width(&value, size as f32) - advance * size as f32 / 1000.).abs() < 0.01
        );
    }
    #[test]
    fn annotations_appearance_and_thread_survive_repeated_edits(
        label in "[a-zA-Z0-9ÄĞüß]{1,15}",
        resolved in any::<bool>(),
        height in 18..36u16
    ) {
        let source = convert::blank(350., 500.).unwrap();
        let kinds = [
            Kind::Note {
                text: label.clone(),
            },
            Kind::Rectangle,
            Kind::Ellipse,
            Kind::Ink {
                strokes: vec![vec![[0., 0.], [0.5, 1.], [1., 0.]]],
            },
            Kind::Text {
                text: label.clone(),
            },
        ];
        let mut marks: Vec<_> = kinds
            .into_iter()
            .chain(
                [
                    Markup::Highlight,
                    Markup::Underline,
                    Markup::Squiggly,
                    Markup::Strikeout,
                ]
                .map(|kind| Kind::Markup {
                    kind,
                    quads: vec![[0., 0., 1., 1.]],
                }),
            )
            .enumerate()
            .map(|(i, kind)| {
                let y = 10. + i as f32 * 50.;
                Annotation::new(0, [20., y, 290., y + height as f32], kind, Style::default())
            })
            .collect();
        marks[0].object.review = Review {
            author: "Review".into(),
            created: 1735000000,
            resolved,
            replies: vec![Reply {
                author: "Reviewer".into(),
                created: 1735000001,
                text: label.clone(),
            }],
        };
        let mut bytes = ann::export(&source, &marks).unwrap();
        for _ in 0..2 {
            let doc = Document::load_mem(&bytes).unwrap();
            prop_assert_eq!(ann::load(&doc), marks.clone());
            let items = doc
                .get_dictionary(doc.get_pages()[&1])
                .unwrap()
                .get(b"Annots")
                .unwrap()
                .as_array()
                .unwrap();
            let mut count = 0;
            for item in items {
                let id = item.as_reference().unwrap();
                let d = doc.get_dictionary(id).unwrap();
                if d.has(b"MyPDFData") {
                    prop_assert!(!normal_appearance(&doc, id).is_empty());
                    count += 1;
                }
            }
            prop_assert_eq!(count, marks.len());
            marks[0].object.review.resolved = !marks[0].object.review.resolved;
            marks[0].object.review.replies[0].text.push('!');
            bytes = ann::export(&bytes, &marks).unwrap();
        }
        prop_assert_ne!(rgba(&bytes), rgba(&source));
    }
    #[test]
    fn form_clear_restores_the_rendered_widgets_after_reopen(
        value in "[a-zA-Z0-9Çüß]{1,12}",
        x in 10..60u16
    ) {
        let blank = convert::blank(300., 200.).unwrap();
        let x = x as f32;
        let (empty, id) = form_design::add(
            &blank,
            0,
            [x, 10., x + 180., 44.],
            FieldType::Text,
            &Properties::new(FieldType::Text, "Answer"),
        )
        .unwrap();
        let (empty, check) = form_design::add(
            &empty,
            0,
            [x, 72., x + 22., 94.],
            FieldType::Checkbox,
            &Properties::new(FieldType::Checkbox, "Check"),
        )
        .unwrap();
        let filled = forms::fill(&empty, id, &value).unwrap();
        let filled = forms::fill(&filled, check, "Yes").unwrap();
        let doc = Document::load_mem(&filled).unwrap();
        let fields = forms::fields(&filled).unwrap();
        let field = fields.iter().find(|f| f.id == id).unwrap();
        prop_assert_eq!(&field.value, &value);
        prop_assert!(!normal_appearance(&doc, field.widgets[0].id).is_empty());
        let (clear, n) = form_design::clear(&filled).unwrap();
        prop_assert_eq!(n, 2);
        let fields = forms::fields(&clear).unwrap();
        prop_assert!(
            fields
                .iter()
                .all(|f| f.value.is_empty() || f.value == "Off")
        );
        prop_assert_eq!(form_design::clear(&clear).unwrap().1, 0);
        let a = rgba(&empty);
        prop_assert!(a != rgba(&filled));
        prop_assert!(a == rgba(&clear));
    }
}
