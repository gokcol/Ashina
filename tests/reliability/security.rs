use super::fixture::*;
use lopdf::Permissions;
use mypdf_milestone0::security;
#[test]
fn owner_password_decrypts_the_actual_streams() {
    for case in CASES {
        let bytes = encrypted(case, Permissions::PRINTABLE, USER);
        let clear = security::unlock(&bytes, OWNER).unwrap_or_else(|e| panic!("{case:?} {e}"));
        assert_eq!(text(&clear).unwrap().trim(), "Synthetic", "{case:?}");
    }
}
#[test]
fn restricted_user_cannot_obtain_an_unprotected_editable_copy() {
    for case in CASES {
        let bytes = encrypted(case, Permissions::PRINTABLE, USER);
        assert!(security::unlock(&bytes, USER).is_err(), "{case:?}");
    }
}

use mypdf_milestone0::{
    content, pages,
    viewer::{Event, RasterKey, Worker},
};
use proptest::prelude::*;
use std::time::Duration;

fn perm(bytes: &[u8]) -> i64 {
    let doc = lopdf::Document::load_mem(bytes).unwrap();
    doc.get_encrypted()
        .unwrap()
        .get(b"P")
        .unwrap()
        .as_i64()
        .unwrap()
}

#[test]
fn standard_security_handler_credentials_and_saved_permissions() {
    for case in CASES {
        let bytes = encrypted(case, Permissions::PRINTABLE, USER);
        assert!(security::needs_password(&bytes));
        assert!(security::open(bytes.clone().into(), "invalid").is_err());
        let user = security::open(bytes.clone().into(), USER).unwrap();
        assert!(user.protection().restricted());
        assert!(!user.protection().supports_recovery());
        assert_eq!(user.protection().save(&bytes).unwrap(), bytes);
        let clear = security::unlock(&bytes, OWNER).unwrap();
        let edited = pages::apply(
            &clear,
            &pages::Operation::Rotate {
                pages: vec![0],
                clockwise: true,
            },
        )
        .unwrap();
        assert!(user.protection().save(&edited).is_err());
        let owner = security::open(bytes.clone().into(), OWNER).unwrap();
        assert!(!owner.protection().restricted());
        assert_eq!(
            owner.protection().supports_recovery(),
            case.1.starts_with("AES"),
            "{case:?}"
        );
        let saved = owner.protection().save(&edited).unwrap();
        assert_eq!(perm(&saved), perm(&bytes), "{case:?}");
        let doc = lopdf::Document::load_mem(&saved).unwrap();
        doc.authenticate_owner_password(OWNER).unwrap();
        doc.authenticate_user_password(USER).unwrap();
        assert!(
            security::open(saved.clone().into(), USER)
                .unwrap()
                .protection()
                .restricted()
        );
        let copy = security::unlock(&saved, OWNER).unwrap();
        assert_eq!(text(&copy).unwrap().trim(), "Synthetic", "{case:?}");
        let doc = content::editable(&copy).unwrap();
        assert_eq!(
            doc.get_dictionary(doc.get_pages()[&1])
                .unwrap()
                .get(b"Rotate")
                .unwrap()
                .as_i64()
                .unwrap(),
            90
        );
        if std::env::var_os("ASHINA_CHECK_POPPLER").is_some() {
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            for (flag, pw) in [("-upw", USER), ("-opw", OWNER)] {
                for tool in ["pdfinfo", "pdftotext"] {
                    if flag == "-upw" && tool == "pdftotext" {
                        continue;
                    }
                    let mut cmd = Command::new(tool);
                    cmd.args([flag, pw, "-"]);
                    if tool == "pdftotext" {
                        cmd.arg("-");
                    }
                    let mut child = cmd
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .spawn()
                        .unwrap();
                    child.stdin.take().unwrap().write_all(&saved).unwrap();
                    let output = child.wait_with_output().unwrap();
                    assert!(output.status.success(), "{case:?}");
                    let out = String::from_utf8(output.stdout).unwrap();
                    assert!(
                        out.contains(if tool == "pdfinfo" {
                            "print:yes copy:no change:no addNotes:no"
                        } else {
                            "Synthetic"
                        }),
                        "{case:?} {out}"
                    );
                }
            }
        }
    }
}

#[test]
fn empty_user_password_does_not_bypass_security_or_disable_owner_login() {
    for case in CASES {
        let bytes = encrypted(case, Permissions::PRINTABLE, "");
        let owner = security::open(bytes.clone().into(), OWNER).unwrap();
        assert!(
            !owner.protection().supports_recovery(),
            "permission-only protection is insufficient for recovery"
        );
        assert!(security::needs_password(&bytes), "{case:?}");
        assert!(content::editable(&bytes).is_err());
        assert!(
            security::open(bytes.clone().into(), "")
                .unwrap()
                .protection()
                .restricted()
        );
        assert!(security::open(bytes.clone().into(), "wrong").is_err());
        assert_eq!(
            text(&security::unlock(&bytes, OWNER).unwrap())
                .unwrap()
                .trim(),
            "Synthetic"
        );
    }
}

#[test]
fn viewer_requests_unlock_before_loading_or_indexing_protected_sources() {
    for case in CASES {
        for password in [USER, ""] {
            let source: std::sync::Arc<[u8]> =
                encrypted(case, Permissions::PRINTABLE, password).into();
            let worker = Worker::from_bytes(source.clone(), || {});
            let first = worker.events.recv_timeout(Duration::from_secs(10)).unwrap();
            let Event::PasswordNeeded(locked) = first else {
                panic!("Expected the password prompt for {case:?}");
            };
            assert!(std::sync::Arc::ptr_eq(&locked, &source));
            assert!(matches!(
                worker.events.recv_timeout(Duration::from_secs(10)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            ));
        }
    }
}

#[test]
fn protected_worker_renders_without_exposing_restricted_content() {
    for copy in [false, true] {
        let p = if copy {
            Permissions::COPYABLE
        } else {
            Permissions::PRINTABLE
        };
        let bytes = encrypted(CASES[5], p, USER);
        let (worker, _) = security::open(bytes.clone().into(), USER)
            .unwrap()
            .into_worker(|| {});
        let mut index = false;
        let mut render = false;
        let mut done = false;
        while !done || !render {
            match worker.events.recv_timeout(Duration::from_secs(10)).unwrap() {
                Event::Loaded {
                    bytes: b,
                    annotations,
                    capabilities,
                    ..
                } => {
                    assert_eq!(&*b, bytes);
                    assert!(!capabilities.rewritable() && annotations.is_empty());
                    assert!(worker.request(RasterKey {
                        page: 0,
                        scale: 50,
                        thumbnail: false
                    }));
                }
                Event::Indexed { text, .. } => {
                    assert_eq!(text.text.trim(), "Synthetic");
                    index = true
                }
                Event::IndexFinished { .. } => done = true,
                Event::Raster { image, .. } => {
                    assert!(image.pixels.iter().any(|p| p.r() < 180));
                    render = true
                }
                _ => panic!("Unexpected worker event"),
            }
        }
        assert_eq!(index, copy);
    }
}

proptest! {
    #![proptest_config(super::config::cases(12))]
    #[test]
    fn permission_bits_roundtrip(case in 0..6usize, mask in any::<u16>()) {
        let perms = Permissions::from_bits_truncate(mask as u64);
        let bytes = encrypted(CASES[case], perms, USER);
        let owner = security::open(bytes.clone().into(), OWNER).unwrap();
        let clear = security::unlock(&bytes, OWNER).unwrap();
        let saved = owner.protection().save(&clear).unwrap();
        prop_assert_eq!(perm(&bytes), perm(&saved));
        prop_assert_eq!(
            text(&security::unlock(&saved, OWNER).unwrap()),
            text(&clear)
        );
    }
}

#[test]
fn print_access_is_independent_of_copy_and_never_returns_source_objects() {
    let input = encrypted(CASES[5], Permissions::COPYABLE, USER);
    assert!(
        security::open(input.into(), USER)
            .unwrap()
            .protection()
            .print_copy()
            .is_err()
    );
    let input = encrypted(CASES[5], Permissions::PRINTABLE, USER);
    let print = security::open(input.into(), USER)
        .unwrap()
        .protection()
        .print_copy()
        .unwrap();
    let doc = content::editable(&print).unwrap();
    assert_eq!(doc.get_pages().len(), 1);
    assert!(text(&print).unwrap().is_empty());
    assert!(
        doc.objects
            .values()
            .any(|obj| obj.as_stream().is_ok_and(|s| s
                .dict
                .get(b"Subtype")
                .and_then(lopdf::Object::as_name)
                .ok()
                == Some(b"Image".as_slice())))
    );
}

#[test]
fn changing_a_permission_bit_invalidates_authentication() {
    for case in CASES {
        let bytes = encrypted(case, Permissions::PRINTABLE, USER);
        for bit in [4, 24] {
            let mut doc = lopdf::Document::load_mem(&bytes).unwrap();
            let id = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
            doc.get_dictionary_mut(id)
                .unwrap()
                .set("P", perm(&bytes) ^ (1_i64 << bit));
            let altered = write(doc);
            for pw in [USER, OWNER] {
                assert!(
                    security::open(altered.clone().into(), pw).is_err(),
                    "{case:?}"
                );
            }
        }
    }
}

#[test]
fn unrestricted_user_edits_preserve_both_credentials() {
    for case in CASES {
        let bytes = encrypted(case, Permissions::all(), USER);
        let user = security::open(bytes.clone().into(), USER).unwrap();
        assert_eq!(
            user.protection().supports_recovery(),
            case.1.starts_with("AES"),
            "{case:?}"
        );
        let clear = security::unlock(&bytes, USER).unwrap();
        let saved = user.protection().save(&clear).unwrap();
        for pw in [USER, OWNER] {
            assert_eq!(text(&security::unlock(&saved, pw).unwrap()), text(&clear));
        }
        assert!(security::open(saved.into(), "typo").is_err());
    }
}

/// An unrelated writer uses an indirect stream length, unlike our fixture generator.
#[test]
fn externally_generated_owner_login_and_resave() {
    let bytes = include_bytes!("fixtures/ghostscript-r3.pdf").as_slice();
    assert!(
        security::open(bytes.into(), USER)
            .unwrap()
            .protection()
            .restricted()
    );
    let owner = security::open(bytes.into(), OWNER).unwrap();
    let clear = security::unlock(bytes, OWNER).unwrap();
    assert_eq!(text(&clear).unwrap().trim(), "Synthetic");
    let saved = owner.protection().save(&clear).unwrap();
    assert_eq!(perm(&saved), perm(bytes));
    assert!(security::unlock(&saved, USER).is_err());
    assert_eq!(
        text(&security::unlock(&saved, OWNER).unwrap()),
        text(&clear)
    );
}
