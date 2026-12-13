//! Identical generated document transactions for the Android and iPad bridges.
#[path = "cases.rs"]
mod config;
use mypdf_milestone0::{annotations, convert, pages, security};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn send(input: &Path, output: &Path, mut operation: Value) -> bool {
    operation["input"] = json!(input);
    operation["output"] = json!(output);
    super::contract_request(&operation.to_string())
}

fn operation(kind: &str, payload: Value) -> Value {
    let mut operation = payload;
    if env!("CARGO_PKG_NAME") == "mypdf-ipad-core" {
        operation["command"] = json!("pages");
        operation["action"] = json!(kind);
    } else {
        operation["command"] = json!(kind);
    }
    operation
}

proptest! {
    #![proptest_config(config::cases(16))]
    #[test]
    fn bridge_reopen_and_destination_conflicts(
        width in 220..600u16,
        height in 630..940u16,
        clockwise in any::<bool>(),
        chosen in 0usize..2
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = |s: &str| dir.path().join(s);
        let blank = convert::blank(width as f32, height as f32).unwrap();
        let both = pages::apply(
            &blank,
            &pages::Operation::InsertBlank {
                at: 1,
                width: 400.,
                height: 502.,
            },
        )
        .unwrap();
        let input = path("input.pdf");
        let target = path("edited-ç.pdf");
        let dest = path("reopened.pdf");
        fs::write(&input, &both).unwrap();
        let turn = operation(
            "rotate",
            json!({"clockwise":clockwise,"pages":[chosen],"page":chosen}),
        );
        prop_assert!(send(&input, &target, turn.clone()));
        let edited = fs::read(&target).unwrap();
        prop_assert!(!send(&input, &target, turn));
        prop_assert_eq!(fs::read(&target).unwrap(), edited.clone());
        let expected = pages::apply(
            &both,
            &pages::Operation::Rotate {
                clockwise,
                pages: vec![chosen],
            },
        )
        .unwrap();
        prop_assert_eq!(
            annotations::page_geometry(&edited).unwrap(),
            annotations::page_geometry(&expected).unwrap()
        );
        let reorder = operation("reorder", json!({"order":[1,0]}));
        prop_assert!(send(&target, &dest, reorder));
        let mut geometry = annotations::page_geometry(&edited).unwrap();
        geometry.reverse();
        prop_assert_eq!(
            annotations::page_geometry(&fs::read(dest).unwrap()).unwrap(),
            geometry
        );
        prop_assert_eq!(fs::read(input).unwrap(), both);
    }

    #[test]
    fn invalid_requests_never_publish_a_partial_pdf(
        page in 1..50000u32,
        unknown in "[a-z]{1,8}"
    ) {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.pdf");
        let out = dir.path().join("out.pdf");
        let bytes = convert::blank(250., 450.).unwrap();
        fs::write(&input, &bytes).unwrap();
        for action in [
            operation(
                "rotate",
                json!({"clockwise":true,"pages":[page],"page":page}),
            ),
            operation("reorder", json!({"order":[0,0]})),
            json!({"command":format!("invalid-{unknown}")}),
        ] {
            prop_assert!(!send(&input, &out, action));
            prop_assert!(!out.exists());
        }
        prop_assert_eq!(fs::read(input).unwrap(), bytes);
    }
}

#[test]
fn encrypted_input_and_malformed_json_are_rejected() {
    for bad in ["null", "{}", "[", r#"{"command":true}"#] {
        assert!(!super::contract_request(bad));
    }
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("protected.pdf");
    let out = root.path().join("copy.pdf");
    let protected =
        security::protect(&convert::blank(200., 300.).unwrap(), "test password").unwrap();
    fs::write(&input, &protected).unwrap();
    assert!(!send(
        &input,
        &out,
        operation("rotate", json!({"clockwise":true,"pages":[0],"page":0}))
    ));
    assert!(!out.exists());
    assert_eq!(fs::read(input).unwrap(), protected);
}
