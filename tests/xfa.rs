//! View-only XFA regression coverage. All regular tests use generated PDFs.
use anyhow::{Result, ensure};
use lopdf::{Document, Object, Stream, dictionary};
use mypdf_milestone0::{
    content, convert,
    form_design::{self, FieldType, Properties},
    forms::{
        self,
        xfa::{Item, Preview},
    },
    viewer::{self, Event, Worker},
};
use proptest::prelude::*;
use std::{fs, path::PathBuf, time::Duration};

const TEMPLATE: &str = r#"<template xmlns="http://www.xfa.org/schema/xfa-template/3.3/">
<subform name="Root"><draw><font weight="bold"/><value><text>Roster</text></value></draw>
<subform name="Row"><occur max="-1"/>
<field name="Name"><caption><value><text>Participant</text></value></caption><ui><textEdit/></ui></field>
<field name="Selected"><ui><checkButton/></ui><items><text>Yes</text><text>No</text></items></field>
<field name="District"><ui><choiceList/></ui><items><text>North</text><text>East</text></items><items save="1"><text>N</text><text>E</text></items></field>
</subform><field name="Secret" presence="hidden"/><field name="Pass"><ui><passwordEdit/></ui></field>
<event><script>untrusted()</script></event></subform></template>"#;
const DATA: &str = r#"<xfa:datasets xmlns:xfa="http://www.xfa.org/schema/xfa-data/1.0/"><xfa:data><Root>
<Row><Name>A &amp; B</Name><Selected>No</Selected><District>E</District></Row>
<Row><Name>İzmir</Name><Selected>Yes</Selected><District>N</District></Row>
<Secret>internal</Secret><Pass>protected</Pass><Other>unrelated</Other></Root></xfa:data></xfa:datasets>"#;

fn fixture(template: &str, data: &str, single: bool, fixed: bool) -> Result<Vec<u8>> {
    let pdf = convert::blank(400., 500.)?;
    let mut doc = if fixed {
        let (bytes, _) = form_design::add(
            &pdf,
            0,
            [10., 10., 380., 42.],
            FieldType::Text,
            &Properties::new(FieldType::Text, "Name"),
        )?;
        Document::load_mem(&bytes)?
    } else {
        Document::load_mem(&pdf)?
    };
    let xfa = if single {
        let xdp =
            format!(r#"<xdp:xdp xmlns:xdp="http://ns.adobe.com/xdp/">{template}{data}</xdp:xdp>"#);
        Object::Reference(doc.add_object(Stream::new(dictionary! {}, xdp.into_bytes())))
    } else {
        let mut list = vec![];
        for (name, text) in [("template", template), ("datasets", data)] {
            if text.is_empty() {
                continue;
            }
            let mut stream = Stream::new(dictionary! {}, text.as_bytes().to_vec());
            stream.compress()?;
            list.push(Object::string_literal(name));
            list.push(doc.add_object(stream).into());
        }
        Object::Array(list)
    };
    if fixed {
        let id = doc.catalog()?.get(b"AcroForm")?.as_reference()?;
        doc.get_dictionary_mut(id)?.set("XFA", xfa);
    } else {
        let form = doc.add_object(dictionary! {"Fields"=>Object::Array(vec![]),"XFA"=>xfa});
        doc.catalog_mut()?.set("AcroForm", form);
        doc.catalog_mut()?.set("NeedsRendering", true);
    }
    content::serialize(&mut doc)
}

fn load(bytes: &[u8]) -> Result<Preview> {
    let worker = Worker::from_bytes(bytes.into(), || {});
    let Event::Loaded {
        bytes: source,
        capabilities,
        xfa: Some(preview),
        pages,
        ..
    } = worker.events.recv_timeout(Duration::from_secs(20))?
    else {
        anyhow::bail!("Missing XFA preview")
    };
    ensure!(!pages.is_empty() && capabilities.xfa && !capabilities.rewritable());
    ensure!(source.as_ref() == bytes, "XFA original was changed");
    Ok(preview)
}

#[test]
fn reflow_shows_saved_values_and_leaves_pdf_untouched() -> Result<()> {
    for single in [false, true] {
        let pdf = fixture(TEMPLATE, DATA, single, false)?;
        let preview = load(&pdf)?;
        assert!(preview.dynamic && preview.partial);
        assert_eq!(
            preview.items[0],
            Item::Text {
                text: "Roster".into(),
                heading: true
            }
        );
        let fields: Vec<_> = preview
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Field { label, value } => Some((label.as_str(), value.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            fields,
            [
                ("Participant", "A & B"),
                ("Selected", "Unchecked"),
                ("District", "East"),
                ("Participant", "İzmir"),
                ("Selected", "Checked"),
                ("District", "North")
            ]
        );
        assert_eq!(preview.items.len(), 7);
    }
    Ok(())
}

#[test]
fn fixed_and_dynamic_are_read_only_and_standard_forms_remain_editable() -> Result<()> {
    for fixed in [true, false] {
        let pdf = fixture(TEMPLATE, DATA, false, fixed)?;
        let view = load(&pdf)?;
        assert_eq!(view.dynamic, !fixed);
        ensure!(forms::fields(&pdf).is_err() && forms::fill(&pdf, (1, 0), "Test").is_err());
        ensure!(form_design::clear(&pdf).is_err() && form_design::flatten(&pdf).is_err());
        ensure!(content::editable(&pdf).is_err());
        ensure!(mypdf_milestone0::signature_edit::unlock(&pdf).is_err());
    }
    let (pdf, id) = form_design::add(
        &convert::blank(400., 500.)?,
        0,
        [10., 10., 380., 42.],
        FieldType::Text,
        &Properties::new(FieldType::Text, "Name"),
    )?;
    let filled = forms::fill(&pdf, id, "Editable")?;
    assert_eq!(forms::fields(&filled)?[0].value, "Editable");
    let (cleared, _) = form_design::clear(&filled)?;
    assert!(forms::fields(&cleared)?[0].value.is_empty());
    Ok(())
}

#[test]
fn unsupported_layout_or_untrusted_packet_falls_back_to_original_pages() -> Result<()> {
    for xml in [
        "<template>",
        "<!DOCTYPE template><template/>",
        "<template><subform><draw><value><image>binary</image></value></draw></subform></template>",
        &format!(
            "<template>{}{}</template>",
            "<subform>".repeat(70),
            "</subform>".repeat(70)
        ),
    ] {
        let view = load(&fixture(xml, "", false, false)?)?;
        assert!(view.items.is_empty() && view.partial);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    #[test]
    fn scalar_values_do_not_become_template_code(value in "[a-zA-Z&<>İä0-9]{1,48}", single in any::<bool>()) {
        let data=DATA.replace("A &amp; B",&quick_xml::escape::escape(&value));
        let preview=load(&fixture(TEMPLATE,&data,single,false).unwrap()).unwrap();
        prop_assert_eq!(&preview.items[1],&Item::Field{label:"Participant".into(),value});
    }
}

#[test]
#[ignore = "requires ASHINA_FORM_CORPUS and ASHINA_XFA_CORPUS"]
fn public_xfa_previews() -> Result<()> {
    for file in ["fw9", "fw9sp", "fw4", "fw4sp", "f1040"] {
        let pdf = fs::read(
            PathBuf::from(std::env::var("ASHINA_FORM_CORPUS")?).join(format!("{file}.pdf")),
        )?;
        let form = load(&pdf)?;
        let count = form
            .items
            .iter()
            .filter(|i| matches!(i, Item::Field { .. }))
            .count();
        eprintln!(
            "{file} fields {count}, dynamic {}, partial {}",
            form.dynamic, form.partial
        );
        ensure!(!form.dynamic && count > 0);
        let (size, pixels) = viewer::render_page(&pdf, 0, 0.75)?;
        ensure!(size[0] > 100 && pixels.chunks_exact(4).any(|p| p[3] > 0 && p[0] < 128));
    }
    let root = PathBuf::from(std::env::var("ASHINA_XFA_CORPUS")?);
    let name = load(&fs::read(root.join("xfa_without_dr_fonts.pdf"))?)?;
    assert!(
        name.dynamic
            && name.items.contains(&Item::Field {
                label: "Name".into(),
                value: "Filled in".into()
            })
    );
    let rich = load(&fs::read(root.join("xfa_issue22023.pdf"))?)?;
    assert!(
        rich.dynamic
            && rich.items.len() == 3
            && rich
                .items
                .iter()
                .any(|i| matches!(i,Item::Text{text,..} if text=="Important: bold rich text."))
    );
    let graphics = load(&fs::read(root.join("xfa_issue14315.pdf"))?)?;
    assert!(graphics.items.is_empty() && graphics.partial);
    Ok(())
}

#[test]
fn hidden_values_never_shift_into_the_next_visible_field() -> Result<()> {
    let template = r#"<template><subform name="Record">
       <field name="Item" presence="hidden"/><field name="Item"/>
       <field name="Code"><ui><picture>999</picture><passwordEdit/></ui></field>
       </subform></template>"#;
    let data = "<datasets><data><Record><Item>private</Item><Item>public</Item><Code>secret</Code></Record></data></datasets>";
    let pdf = fixture(template, data, true, false)?;
    let preview = load(&pdf)?;
    assert_eq!(
        preview.items,
        [Item::Field {
            label: "Item".into(),
            value: "public".into()
        }]
    );
    assert!(
        mypdf_milestone0::signature_edit::incremental_update(&pdf, &pdf)
            .unwrap_err()
            .to_string()
            .contains("XFA")
    );
    Ok(())
}
