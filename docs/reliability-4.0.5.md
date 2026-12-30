# Ashina 4.0.5 reliability checks

These are local regression checks. Use synthetic documents and a temporary
profile. Native Windows execution, signing and notarization are separate
release checks.

| Area | Coverage | Boundary |
| --- | --- | --- |
| Redaction | Reopen output and inspect retained objects as well as visible pixels. Cover shared and inherited image resources, marked text, annotation replies, form values, accessibility text and empty marks. | Unmarked uses can retain the source. Review all occurrences, attachments and metadata. Text gaps retain their total width. |
| Signatures | Use independent OpenSSL fixtures for signer count, algorithms, byte ranges and exact signer trust. Check inline signatures, unsupported cases and mixed verdicts. | Offline verification does not establish revocation status or a trusted timestamp. Inline signature removal remains unsupported. |
| Document loading | Check structural streams, combined page streams, image dimensions, predictors, partial exports and interrupted workspace startup. | The 64 MiB structural and 256 MiB content limits apply to individual decoding operations. They do not cap total process memory. Large documents can exceed these limits. |
| Save and recovery | Reopen encrypted output, preserve permissions, retry interrupted saves, protect snapshots, keep unrelated autosaves running and skip automatic tab restoration after interruption. | Only editable PDFs requiring a password with supported AES protection of content and metadata qualify for encrypted recovery. A crash can lose edits after the latest completed snapshot. |
| Distribution | Check immutable action references, restricted write access, version and tag consistency, checksums, signing order and missing Mac notarization credentials. | Local release tests use temporary files and simulated services. [Direct Windows signing](windows-arm64.md#signing-direct-windows-releases) needs a configured identity. |

Run the desktop suite with `cargo test --locked --no-fail-fast`. On Mac, set
`ASHINA_CHECK_POPPLER=1` when Poppler is installed and point
`ASHINA_REVIEW_OUTPUT` at a new temporary directory. Run
`swift scripts/check-apple-reader.swift` with the generated `signed.pdf`,
`reviewed.pdf` and `mixed-source.pdf` files, in that order. The desktop checks
workflow also verifies the mobile engine bridges and reviewed dialog images.

Run `python3 -B scripts/test-windows-release.py` with Python 3.11 or later and
`python3 -B scripts/test-macos-packaging.py` on macOS. Neither command publishes
an artifact.
