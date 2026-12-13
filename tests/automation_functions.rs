#![cfg(not(any(target_os = "ios", target_os = "android")))]
use anyhow::{Context, Result};
use mypdf_milestone0::{
    annotations,
    automation::{FUNCTIONS, Flow, Inputs, Output, Step},
    content, convert,
    form_design::{self, FieldType, Properties},
    forms, navigation, security,
};
use std::sync::Arc;

fn blank() -> Vec<u8> {
    convert::blank(595., 842.).unwrap()
}
fn flow(code: &str) -> Flow {
    Flow {
        steps: vec![Step::Script { code: code.into() }],
        ..Flow::default()
    }
}
fn run(code: &str, pdf: Vec<u8>, inputs: &Inputs) -> Result<Output> {
    flow(code).run_with_inputs(pdf, Arc::default(), inputs)
}
fn resources() -> Inputs {
    let image = image::RgbaImage::from_pixel(60, 30, image::Rgba([65, 84, 150, 255]));
    let mut png = std::io::Cursor::new(vec![]);
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    Inputs {
        reference: Some(Arc::new(blank())),
        image: Some(Arc::new(png.into_inner())),
        ..Default::default()
    }
}
fn named_form() -> Vec<u8> {
    form_design::add(
        &blank(),
        0,
        [42., 480., 230., 510.],
        FieldType::Text,
        &Properties::new(FieldType::Text, "Name"),
    )
    .unwrap()
    .0
}

#[test]
fn browser_examples_are_real_functions() -> Result<()> {
    let mut inputs = resources();
    let rich = run(
        r#"
        doc.add_text(1,"Review Draft CONFIDENTIAL Report",50,340,490,48,14);
        doc.add_image(1,46,150,100,50);
        doc.add_bookmark("Existing",1);
        doc.add_note(1,260,220,"Existing");
        doc.add_header("Review");
        doc.watermark("Example",10);
        doc.append_blank();
        doc.add_text(2,"Page with searchable content",32,100,400,48,14);
    "#,
        named_form(),
        &inputs,
    )?
    .bytes;
    let check = include_str!("../examples/automations/document-check.rhai");
    let report = run(check, rich.clone(), &inputs)?;
    assert_eq!(report.bytes, rich);
    assert_eq!(report.changes, 0);
    assert!(
        report
            .log
            .iter()
            .any(|s| s.starts_with("First CONFIDENTIAL match on page 1"))
    );
    assert!(report.log.iter().any(|s| s.starts_with("Changed regions")));
    let plain = blank();
    assert_eq!(run(check, plain.clone(), &Inputs::default())?.bytes, plain);
    let mut names = std::collections::HashSet::new();
    for func in FUNCTIONS {
        assert!(names.insert(func.name));
        assert!(!func.description.is_empty() && !func.signature().is_empty());
        let code = func.statement();
        flow(&code).check().with_context(|| code.clone())?;
        let example = format!("| `{code}` | {} |", func.description);
        assert!(
            include_str!("../docs/script-functions.md").contains(&example),
            "Update the reference for {}",
            func.name
        );
        if matches!(func.name, "ocr" | "ocr_pages") && !mypdf_milestone0::ocr::available() {
            continue;
        }
        if func.name == "protect" {
            inputs.password.push_str("local-test-password");
        }
        let result = run(&code, rich.clone(), &inputs).with_context(|| code.clone())?;
        inputs.password.clear();
        assert!(!result.bytes.is_empty());
        assert_eq!(result.protected, func.name == "protect");
    }
    Ok(())
}

#[test]
fn page_changes_are_visible_to_later_steps() -> Result<()> {
    let inputs = resources();
    let result = run(
        r#"
        doc.append_pdf();
        doc.insert_blank(2);
        doc.resize_pages("2",300,420);
        doc.move_page(2,1);
        doc.reorder_pages("2-3,1");
        doc.delete_pages("1");
        doc.extract_pages("2,1");
        if doc.page_count()!=2 || doc.page_width(1)!=300 { throw "page order"; }
        doc.pages_per_sheet(2,1);
        if doc.page_count()!=1 {throw "sheet count";}
    "#,
        blank(),
        &inputs,
    )?;
    assert_eq!(content::editable(&result.bytes)?.get_pages().len(), 1);
    Ok(())
}

#[test]
fn form_comments_navigation_and_links_round_trip() -> Result<()> {
    let inputs = resources();
    let out = run(
        r#"
        doc.fill_field(doc.field_name(1),"Ada");
        if doc.field_value("Name") != "Ada" {throw "field";}
        doc.add_note(1,35,42,"Question");
        doc.reply_to_comment(1,"Reviewer","Done");
        doc.resolve_comment(1,true);
        if doc.comment_count()!=1 || doc.comment_text(1)!="Question"{throw "note";}
        doc.rotate("1",true);
        doc.add_link(1,72,72,120,32,"https://example.org");
        doc.add_page_link(1,120,62,80,22,1);
        doc.add_bookmark("Contents",1);
        doc.rename_bookmark(1,"Guide");
        if doc.bookmark_title(1)!="Guide" || doc.link_count()!=2 {throw "links";}
    "#,
        named_form(),
        &inputs,
    )?;
    let marks = annotations::load(&content::editable(&out.bytes)?);
    assert!(marks[0].object.review.resolved);
    assert_eq!(marks[0].object.review.replies[0].text, "Done");
    assert_eq!(
        navigation::links(&out.bytes)?[0].rect,
        [72., 72., 192., 104.]
    );
    let out = run(
        "doc.remove_links(); doc.delete_comment(1); doc.flatten_form();",
        out.bytes,
        &inputs,
    )?;
    assert!(navigation::links(&out.bytes)?.is_empty());
    assert!(forms::fields(&out.bytes)?.is_empty());
    assert!(annotations::load(&content::editable(&out.bytes)?).is_empty());
    Ok(())
}

#[test]
fn text_and_image_changes_can_be_verified() -> Result<()> {
    let mut inputs = resources();
    let orig = run(
        r#"doc.add_text(1,"Draft Draft",36,60,300,48,14);"#,
        blank(),
        &inputs,
    )?
    .bytes;
    inputs.reference = Some(Arc::new(orig.clone()));
    let out = run(
        r#"
        if doc.compare_visual()!=0 || doc.compare_text()!=0 {throw "self comparison";}
        if doc.replace_text("Draft","Final")!=2 {throw "replacements";}
        if doc.count_text("Final")!=2 || doc.find_page("Draft")!=0 {throw "search";}
        if doc.compare_text()<1 || doc.compare_visual()<1 {throw "comparison";}
        doc.add_image(1,40,200,100,60);
        doc.extract_image(1,1);
        doc.delete_image(1,1);
        if doc.image_count(1)!=0 {throw "image";}
        if doc.redact_text("Final")!=2 || doc.contains("Final"){throw "redaction";}
    "#,
        orig,
        &inputs,
    )?;
    assert_eq!(out.images.len(), 1);
    assert_eq!(image::load_from_memory(&out.images[0])?.width(), 60);
    assert!(!out.log.is_empty());
    Ok(())
}

#[test]
fn host_only_resources_and_fail_closed_encryption() -> Result<()> {
    for code in [
        r#"doc.add_link(1,10,10,20,20,"file:///private");"#,
        r#"doc.add_link(1,10,10,20,20,"javascript:alert(1)");"#,
        r#"doc.delete_pages("");"#,
        r#"doc.extract_pages("1,1");"#,
        "doc.protect();",
        "doc.protect(\"password\");",
        "doc.image_count(-1);",
        "doc.add_image(1,32,40,32,32);",
        "doc.append_pdf();",
        "doc.compare_text();",
        "doc.capture_area(1,0,0,600,900);",
        "doc.redact_area(1,-1,0,10,10);",
    ] {
        assert!(run(code, blank(), &Inputs::default()).is_err(), "{code}");
    }
    let password = "one-time-test-only";
    let mut inputs = resources();
    inputs.password.push_str(password);
    assert!(run("doc.page_count();", blank(), &inputs).is_err());
    assert!(
        run(
            "doc.capture_area(1,0,0,16,16); doc.protect();",
            blank(),
            &inputs
        )
        .is_err()
    );
    let protected = run("doc.protect(); doc.set_title(\"Test\");", blank(), &inputs)?;
    assert!(security::needs_password(&protected.bytes));
    assert!(security::unlock(&protected.bytes, "wrong").is_err());
    assert!(security::unlock(&protected.bytes, password).is_ok());
    assert!(!protected.log.join("").contains(password));
    Ok(())
}
