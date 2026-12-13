use mypdf_milestone0::document;
use proptest::prelude::*;
use std::{fs, process::Command, sync::OnceLock};

fn cli() -> Command {
    // Cargo embeds the build host's absolute path. A test suite copied to
    // another OS must run the matching CLI from the staged test directory.
    let binary = std::env::var_os("ASHINA_TEST_CLI")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_mypdf-milestone0").into());
    Command::new(binary)
}

proptest! {
    #![proptest_config(super::config::cases(8))]
    #[test]
    fn cli_edits_reopen_and_refuse_collisions(replacement in "[a-zA-Z0-9]{1,14}") {
        static INPUT: OnceLock<Vec<u8>> = OnceLock::new();
        let bytes =
            INPUT.get_or_init(|| document::fixture(&document::default_font().unwrap()).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source file.pdf");
        let dst = dir.path().join("output.pdf");
        fs::write(&src, bytes).unwrap();
        let edit = || {
            cli()
                .arg("edit")
                .arg(&src)
                .arg(&dst)
                .args(["--find", document::ORIGINAL, "--replace", &replacement])
                .output()
                .unwrap()
        };
        let first = edit();
        prop_assert!(
            first.status.success(),
            "{}",
            String::from_utf8_lossy(&first.stderr)
        );
        let output = cli().arg("text").arg(&dst).output().unwrap();
        prop_assert!(output.status.success());
        let runs: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        prop_assert!(runs.iter().any(|r| r["text"] == replacement));
        prop_assert!(!runs.iter().any(|r| r["text"] == document::ORIGINAL));
        let saved = fs::read(&dst).unwrap();
        prop_assert!(!edit().status.success());
        prop_assert_eq!(saved, fs::read(&dst).unwrap());
        prop_assert_eq!(bytes, &fs::read(&src).unwrap());
    }
}
