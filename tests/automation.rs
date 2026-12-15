#![cfg(not(any(target_os = "ios", target_os = "android")))]
use mypdf_milestone0::{
    automation::{Flow, MAX_SOURCE, MAX_STEPS, Quality, Step},
    content, convert, ocr, properties, security, workflows,
};
use std::sync::Arc;

fn script(code: &str) -> Step {
    Step::Script { code: code.into() }
}
fn flow(code: &str) -> Flow {
    Flow {
        steps: vec![script(code)],
        ..Flow::default()
    }
}
fn blank() -> Vec<u8> {
    convert::blank(595., 842.).unwrap()
}

#[test]
fn all_five_quality_choices_match_batch_indices_and_script_names() -> anyhow::Result<()> {
    assert_eq!(
        Quality::ALL.map(Quality::name),
        ["high", "balanced", "small", "smaller", "minimum"]
    );
    assert_eq!(
        Quality::ALL.map(Quality::level),
        mypdf_milestone0::compress::Level::ALL
    );
    for quality in Quality::ALL {
        let recipe = Flow {
            steps: vec![Step::Compress { quality }],
            ..Flow::default()
        };
        assert_eq!(Flow::decode(&recipe.encode()?)?, recipe);
        recipe.run(blank(), Arc::default())?;
    }
    Ok(())
}

#[test]
fn visual_and_script_steps_share_state_and_are_repeatable() -> anyhow::Result<()> {
    let mut flow = Flow::default();
    flow.steps.insert(
        0,
        Step::SetAuthor {
            text: "Orhan Gökçöl".into(),
        },
    );
    flow.steps
        .push(script("if pages == 1 { doc.set_title(\"Reviewed\"); }"));
    let encoded = flow.encode()?;
    let loaded = Flow::decode(&encoded)?;
    assert_eq!(loaded, flow);
    loaded.check()?;
    let original = blank();
    for _ in 0..2 {
        let out = loaded.run(original.clone(), Arc::default())?;
        assert!(
            out.log.iter().any(|l| l == "Page count = 1"),
            "{:?}",
            out.log
        );
        assert!(!out.log.iter().any(|l| l.contains("Numbered")));
        assert_eq!(out.changes, 4);
        let fields = properties::read(&out.bytes)?.metadata.fields;
        assert_eq!(&fields[0], "Reviewed");
        assert_eq!(&fields[1], "Orhan Gökçöl");
    }
    assert_eq!(properties::read(&original)?.metadata.fields[1], "");
    Ok(())
}

#[test]
fn text_conditions_see_current_contents_and_ranges_are_one_based() -> anyhow::Result<()> {
    let pdf = content::add_text(&blank(), 1, "Approved", [55., 70., 350., 60.], 18., [0.; 3])?;
    let recipe = flow(
        r#"
        if doc.has_text() && doc.contains("Approved") {
            doc.add_page_numbers();
            doc.rotate("1", true);
            doc.set_author("QA");
        }
    "#,
    );
    let out = recipe.run(pdf, Arc::default())?;
    assert_eq!(out.changes, 3);
    let doc = content::editable(&out.bytes)?;
    assert_eq!(
        doc.get_dictionary(doc.get_pages()[&1])?
            .get(b"Rotate")?
            .as_i64()?,
        90
    );
    assert_eq!(properties::read(&out.bytes)?.metadata.fields[1], "QA");
    let no_match = recipe.run(blank(), Arc::default())?;
    assert_eq!(no_match.changes, 0);
    assert!(
        flow("doc.rotate(\"0\", true);")
            .run(blank(), Arc::default())
            .is_err()
    );
    Ok(())
}

#[test]
fn visual_strings_cannot_introduce_code() -> anyhow::Result<()> {
    let literal = r#"\"); doc.set_author("Oops"); // ` ${123} İ"#;
    let recipe = Flow {
        steps: vec![Step::SetTitle {
            text: literal.into(),
        }],
        ..Flow::default()
    };
    let result = recipe.run(blank(), Arc::default())?;
    let fields = properties::read(&result.bytes)?.metadata.fields;
    assert_eq!(fields[0], literal);
    assert_eq!(fields[1], "");
    Ok(())
}

#[test]
fn limits_and_no_external_capabilities() {
    let bytes = blank();
    for code in [
        "loop { }",
        "eval(\"doc.set_title(1)\");",
        "import \"external\" as x;",
        r#"read_file("/tmp/input")"#,
        r#"doc.save_copy("out.pdf");"#,
        "exit(1);",
        "let s = \"x\"; for n in 0..20 { s += s; }",
        "for n in 0..65 { doc.has_text(); }",
        "doc.watermark(\"x\", -5);",
        "doc.compress(\"unknown\");",
        "doc.set_title(\"before error\"); throw \"Stop\";",
    ] {
        assert!(
            flow(code).run(bytes.clone(), Arc::default()).is_err(),
            "{code}"
        );
    }
    let cancel = Arc::new(ocr::Cancellation::default());
    cancel.cancel();
    assert!(Flow::default().run(bytes, cancel).is_err());
}

#[test]
fn metadata_cleanup_protected_input_and_non_overwriting_copies() -> anyhow::Result<()> {
    let recipe = Flow {
        steps: vec![
            Step::SetAuthor { text: "A".into() },
            Step::RemoveMetadata,
            Step::Rotate {
                pages: String::new(),
                clockwise: false,
            },
            Step::Compress {
                quality: Quality::High,
            },
        ],
        ..Flow::default()
    };
    let bytes = blank();
    let encrypted = security::protect(&bytes, "password1234")?;
    assert!(recipe.run(encrypted, Arc::default()).is_err());
    let out = recipe.run(bytes.clone(), Arc::default())?;
    assert!(properties::read(&out.bytes)?.metadata.fields[1].is_empty());
    let root = tempfile::tempdir()?;
    let dest = tempfile::tempdir()?;
    let src = root.path().join("Report.pdf");
    std::fs::write(&src, &bytes)?;
    let first = workflows::batch_output(&src, dest.path(), &out.bytes)?;
    let second = workflows::batch_output(&src, dest.path(), &out.bytes)?;
    assert_ne!(first, second);
    assert_eq!(std::fs::read(&src)?, bytes);
    Ok(())
}

#[test]
fn malformed_imports_and_compile_errors() {
    assert!(Flow::decode(br#"{"version":2,"name":"Test","steps":[{"action":"ocr"}]}"#).is_err());
    assert!(Flow::decode(br#"{"version":1,"name":"Test","steps":[{"action":"shell"}]}"#).is_err());
    assert!(
        Flow::decode(br#"{"version":1,"name":"Test","steps":[{"action":"ocr"}],"autorun":true}"#)
            .is_err()
    );
    assert!(flow(&"x".repeat(MAX_SOURCE + 1)).check().is_err());
    assert!(
        Flow {
            steps: vec![Step::PageNumbers; MAX_STEPS + 1],
            ..Flow::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        flow("let n = 2;\nif {")
            .check()
            .unwrap_err()
            .to_string()
            .contains("line 2")
    );
}

#[test]
fn example_workflows_run_against_different_documents() -> anyhow::Result<()> {
    use mypdf_milestone0::pages::{self, Operation};
    let recipe = Flow::decode(include_bytes!("../examples/automations/inceleme.ashflow"))?;
    let two = pages::apply(
        &blank(),
        &Operation::InsertBlank {
            at: 1,
            width: 595.,
            height: 842.,
        },
    )?;
    let out = recipe.run(two, Arc::default())?;
    assert_eq!(out.log[0], "Sayfa sayısı = 2");
    assert_eq!(out.log[1], "Numbered pages");
    assert_eq!(
        properties::read(&out.bytes)?.metadata.fields[0],
        "İnceleme kopyası"
    );
    let script = flow(include_str!("../examples/automations/denetim.rhai"));
    let one = blank();
    let no_match = script.run(one.clone(), Arc::default())?;
    assert_eq!(no_match.bytes, one);
    let pdf = content::add_text(
        &one,
        1,
        "Denetim raporu ve inceleme",
        [55., 70., 410., 60.],
        14.,
        [0.; 3],
    )?;
    let result = script.run(pdf, Arc::default())?;
    assert_eq!(
        properties::read(&result.bytes)?.metadata.fields[0],
        "Denetim raporu"
    );
    if ocr::available() {
        let out = flow("doc.ocr();").run(result.bytes.clone(), Arc::default())?;
        assert_eq!(out.bytes, result.bytes);
        assert!(out.log[0].contains("Skipped OCR"));
    }
    Ok(())
}

#[tokio::test]
async fn signed_input_is_rejected_even_for_a_read_only_script() -> anyhow::Result<()> {
    use mypdf_milestone0::{identity, signing};
    let created = identity::create("Workflow synthetic test", "test-passphrase", true)?;
    let signer = identity::FileSigner::load(&created.pkcs12, "test-passphrase", None)?;
    let signed = signing::sign(&blank(), &signer, "WorkflowTest", false).await?;
    assert!(
        flow("print(doc.page_count());")
            .run(signed, Arc::default())
            .is_err()
    );
    Ok(())
}
