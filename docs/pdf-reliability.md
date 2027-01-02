# PDF engine and interface reliability

The checks below use synthetic documents and test identities. They run locally and require no customer files or release signing keys. This guide describes regression coverage. It does not certify every possible PDF, viewer, font, device, or interface action.

## Security policy

Ashina asks for a password before opening encrypted content. Submit an empty password for files that allow it. A restricted user can view pages, copy text when allowed, and print a rasterized copy when printing is allowed. Low-quality printing uses 72 dpi. Other permitted print jobs on restricted files use 144 dpi. Save As keeps the original encrypted bytes. Restricted sessions do not receive a writable document or an autosave copy.

**Compatibility trade-off.** Partial permissions are handled conservatively. For example, a user allowed only to fill forms or annotate cannot perform those edits in this build. An owner or unrestricted user can edit an unsigned document. Protected documents carrying signatures or certification remain read-only.

Ordinary saves preserve both password roles, the existing encryption method and permission bits. Old documents using RC4 remain on RC4. New password protection uses AES-256 revision 6. A change to protection takes effect only after a successful write. Previously saved files are not retroactively repaired. For background on file keys and viewer-enforced permissions, see [qpdf’s PDF encryption guide](https://qpdf.readthedocs.io/en/stable/encryption.html).

## What is exercised

| Area | Assertions and limits | Tests |
| --- | --- | --- |
| Stream filters | Lossless round trips, predictors, filter chains, image decoding and bounded lossy error. Some encoders exist only in the test harness. | [Filter matrix](pdf-stream-filters.md) |
| Standard security handler | R2 and R3 RC4, R4 RC4 and AES-128, R5 and R6 AES-256. Test both credentials, wrong and empty passwords, altered permissions, copying, printing and independent reads of edited files. | [Security](../tests/reliability/security.rs) |
| PDF objects | Broken offsets, missing trailers, incomplete references, strict reopening, shared streams, metadata, full and incremental writes. Reconstructed unsigned documents default to Save As. Missing-trailer recovery deliberately rejects ambiguous catalogs, incomplete page trees and encryption or signature markers. | [Objects](../tests/reliability/objects.rs), [history](../tests/reliability/history.rs) |
| Page organization | Track page identities, labels, bookmark destinations and text through combining, moving, cropping, rotating, resizing, deleting, extracting and splitting. Reopen each output file. | [Pages](../tests/reliability/pages.rs) |
| Fonts and appearances | Check character mappings, glyph IDs, metrics, widths and Unicode mappings against the selected font. Exercise Latin, Turkish and German samples. | [Appearances](../tests/reliability/appearances.rs) |
| Existing multilingual text | Reopen partial and complete edits, compare copy and search with logical text, check glyph locations and style ownership, test vertical spacing, and exercise desktop commit, undo and redo. | [Input and round trips](../src/desktop/tests/multilingual.rs), [ordering](../src/text_order.rs), [shaped preview](../src/script_preview.rs) |
| Comments and forms | Check notes, text markup, boxes, shapes, ink, replies, status and appearance streams after repeated edits. Fill text and checkbox fields, clear twice and compare rendered output with blank controls. | [Appearances](../tests/reliability/appearances.rs), [Android instrumentation](../android/app/src/androidTest/java/io/github/gokcol/ashina/AndroidSmoke.kt) |
| Rendering and extraction | Shuffle horizontal line paint order and test aligned two-column layouts, search rectangles, glyph offsets and style spans. Arbitrary tables, rotated scripts and complex reading order still need document-specific review. | [Objects](../tests/reliability/objects.rs) |
| Sessions and output | Compare randomized edits, undo, redo, branching and saved revisions against an independent history model. Reject conflicting writes and invalid edits. Exercise compression, sanitization, redaction, signature verification and tampering. | [History](../tests/reliability/history.rs), [output](../tests/reliability/output.rs) |
| Desktop and CLI | Exercise all eight mode controls through mouse and touch events at generated widths, resolve every command palette label, keep restricted tabs read-only, protect recovered inputs, and check real CLI edit/reopen and destination collisions. | [Desktop](../src/desktop/tests/reliability.rs), [command palette](../src/desktop/workbench.rs), [CLI](../tests/reliability/cli.rs) |
| Android and iPad | Send the same generated document operations, conflicting writes and malformed requests through both Rust bridges. Native Kotlin and Swift tests exercise generated page changes with annotations and form associations. | [Shared checks](../tests/support/mobile_contract.rs), [Android](../android/README.md), [iPad](../ipad/Tests/NativeTests.swift) |

## Public interactive forms

[3.6.3 compatibility checks and measurements](reliability-3.6.3.md) lists the public blank samples, their hashes, expected outcomes and commands. The optional tests read local files and use synthetic field values. The independent check reopens each saved PDF with pypdf, extracts display text with Poppler and compares both page renderings outside the edited widgets. The normal test suite uses generated PDFs without any external downloads.

## Existing PDF text

The low-level run API returns decoded PDF operators in paint order. The desktop editor assembles complete horizontal lines, maps graphemes back to their style ranges and retains the original operators as replacement keys. Search and clipboard extraction use logical order. A matching inline UTF-16BE `ActualText` can disambiguate a row. Without it, multiple logical strings can produce the same painted row. Compare the result with the original for complex mixed-direction documents.

The tests cover punctuation, repeated digits, Arabic ligatures and combining marks, Hebrew, and mixed Latin and right-to-left runs. They also exercise all 16 combinations of UniJIS, UniKS, UniGB and UniCNS with UCS2 and UTF16 in horizontal and vertical writing. Vertical replacement uses the original font and preserves the spacing adjustments in a `TJ` array. Use a single run and keep the same character count. Unsupported mappings, unmapped characters and partial edits of a shared inline text description can be refused. Vertical paragraph reflow and arbitrary custom CMaps are outside this coverage.

The shaped desktop preview applies to individual lines that fit the editor. Wrapped and multiline input still uses the ordinary text layout. Synthetic keyboard events exercise selection, typing, commit and history. Check platform input methods and cursor navigation separately. Font substitution depends on the installed fonts.

Run a longer randomized pass and optionally check independent PDFs from other producers.

```sh
PROPTEST_CASES=64 cargo test --locked --bin ashina multilingual
ASHINA_TEXT_CORPUS=/path/to/samples cargo test --locked --bin ashina multilingual::external_corpus -- --ignored --nocapture
```

The corpus directory contains single-line PDFs and a `cases.json` object. Map each filename stem to a two-element array of original and replacement strings. Use alphanumeric names with optional hyphens. Set `ASHINA_TEXT_OUTPUT` to an empty directory to retain the saved PDFs for visual review in another renderer. The test refuses to overwrite an existing file.

## Desktop performance and failure recovery

The [3.6.7 checks](reliability-3.6.7.md) cover inactive tabs, large workspaces, rendering priority, interrupted saves and 50 successive revisions of signed and unsigned documents.

The [3.6.6 desktop checks](reliability-3.6.6.md) time real window updates and GPU callbacks with synthetic inputs, exercise interrupted saves and repeated edits, and track texture ownership after closing tabs.

The [3.6.5 round-trip checks](reliability-3.6.5.md) compare original PDF objects and independently rendered pages through editing, Save As, recovery and a second save. They also exercise 1,000 unique scans and panel shortcuts on a zoomed document.

See the [3.6.4 performance baseline](reliability-3.6.4.md) for the paired comparison, raw samples and the rule for flagging slowdowns. Use a separate profile for each test executable. The [performance workflow](../.github/workflows/performance.yml) builds the previous release and current source on the same runner.

The regular suite runs a workflow on pages sharing the same image. It checks the output page count, rotations, text, metadata and shared image references. A desktop worker processes 50 files, including five damaged inputs and one output name collision. A separate test cancels between processing and publication. All originals and earlier outputs must survive.

The protected edit test saves and reopens an encrypted PDF, rejects a stale write and a wrong password, then signs a separate unlocked copy with a synthetic identity. It checks signature integrity and coverage, verifies that the text survived, and checks that both files remain unchanged after disallowed operations. The crash test terminates a child process after committed snapshots. Recovery must return the latest revision of each open tab and omit a tab whose snapshot was cleared.

Use optimized builds and run these larger checks one at a time.

```sh
cargo test --release --locked --test automation_load large_automation_report -- --ignored --nocapture --test-threads=1
cargo test --release --locked --bin ashina editor_responsiveness -- --ignored --nocapture --test-threads=1
cargo test --release --locked --bin ashina desktop_navigation -- --ignored --nocapture --test-threads=1
cargo test --release --locked --bin ashina repeated_tab_lifetime -- --ignored --nocapture --test-threads=1
cargo run --release --locked --example history_memory_stress -- --cycles 18 --hold-seconds 0
```

- **Automations** runs five passes over a 300-page report with a shared 4096 × 4096 grayscale scan. Each pass numbers the pages, applies a watermark, sets the author and rotates two pages. Elapsed time excludes fixture generation and output validation.
- **Editor** opens eight 120-page documents with separate 2048 × 2048 scans. Both timers start before document generation. `ready_ms` ends when all sessions are available. `editor_indexed_ms` also includes waiting for the font catalogue and all 960 pages to finish indexing. The test then measures 1,000 alternating insertions and backspaces followed by 1,000 drag events and checks the committed text and final coordinates. The per-frame times include input handling, layout, tessellation and cache trimming. They exclude native event delivery, GPU presentation and the VM display.
- **Navigation** indexes a 1,000-page PDF and seven smaller documents. Each run warms up page lookup, then reports the median time for 31 batches of 10,000 lookups, checking the result of each batch. Scrolling and switching between warm tabs each use 1,000 events.
- **Session lifetime** opens, edits and closes 200 PDFs in groups of eight and waits for the workers to release all tracked source buffers.
- **History** cycles image updates and checks the retained history budget, undo, redo and release of the source buffer after closing.

The [GitHub comparison](../.github/workflows/performance.yml) uses the same benchmark code on both revisions. After one warm-up pair it alternates the order for 15 measured pairs. A median slowdown above 10% triggers review and fails the job if at least 12 of the 15 pairs also exceed 10%. Inspect the raw pairs before attributing a change to the application. Reproduce with `python3 -B scripts/performance.py previous . results.json --pairs 15` after [matching the test sources](reliability-3.6.4.md#reproduce-locally).

For Mac process memory, run `/usr/bin/time -l` on the compiled test executable with the same filter and test arguments. Running it on Cargo would include compilation. Use the same target, fixture, number of passes and profile when comparing revisions. Report medians from repeated alternating runs and separate native and emulated Windows results.

## Running the checks

From the project root, use the Rust version in [the CI workflow](../.github/workflows/check.yml).

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --no-fail-fast
cargo test --locked --manifest-path android/core/Cargo.toml --target-dir target --lib
cargo test --locked --manifest-path ipad/core/Cargo.toml --target-dir target --lib
```

Set `PROPTEST_CASES=64` or higher to override quick per-test defaults. Record the failing seed and minimized input when reporting a regression. Use only synthetic passwords with the external reader check because the test passes them as command arguments.

```sh
PROPTEST_CASES=64 cargo test --locked --test reliability --test pdf_stream_filters
PROPTEST_CASES=64 cargo test --locked --bin ashina tests::reliability
ASHINA_CHECK_POPPLER=1 cargo test --locked --test reliability standard_security_handler_credentials_and_saved_permissions
```

The optional interoperability check needs Poppler’s `pdfinfo` and `pdftotext`. It reads permissions as each role and extracts text only as the owner. An additional permanent input, [ghostscript-r3.pdf](../tests/reliability/fixtures/ghostscript-r3.pdf), was generated independently with Ghostscript 10.08.0 using the command below. File IDs vary between runs.

```sh
gs -q -dSAFER -dBATCH -dNOPAUSE -sDEVICE=pdfwrite -dCompatibilityLevel=1.4 \
  -dEncryptionR=3 -dKeyLength=128 -sOwnerPassword=synthetic-owner \
  -sUserPassword=synthetic-user -dPermissions=-3900 -sOutputFile=ghostscript-r3.pdf \
  -c '/Helvetica findfont 16 scalefont setfont 70 400 moveto (Synthetic) show showpage'
```

### Desktop interface scenes

The default suite checks a short set of independent scenes, including Home, the image context menu and the stamp editor. To exercise every scene in both themes without writing screenshots, run the following in a fresh PowerShell session. These tests check application state, visible text and interactions. Human review is still needed for visual quality.

```powershell
$run = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$env:MYPDF_DATA_DIR = Join-Path $run 'profile'
$env:MYPDF_PREVIEW_DIR = Join-Path $run 'preview'
$env:MYPDF_PREVIEW_VALIDATE_ONLY = '1'
foreach ($theme in 'light', 'dark') {
    $env:MYPDF_PREVIEW_THEME = $theme
    cargo test --locked --bin ashina -- --ignored --exact desktop::preview::native_visual_preview
    if ($LASTEXITCODE) { throw "Desktop scene check failed in $theme mode" }
}
```

### Windows checks

On Windows with Microsoft Print to PDF enabled, run this additional test to verify page selection and annotation colors. It sends a synthetic document to the virtual printer and reads the resulting temporary PDF. The test allows up to 15 seconds for Windows to finish writing the file.

```powershell
cargo test --locked --bin ashina -- --ignored --exact desktop::print::windows::tests::windows_virtual_printer_outputs_the_selected_page
```

For test executables copied to a Windows guest, set `ASHINA_TEST_CLI` to the absolute path of the matching test build of `mypdf-milestone0.exe`. Set `MYPDF_DATA_DIR` to a fresh temporary directory. Leave `ASHINA_TEST_CLI` unset for normal Cargo runs. Record the Windows architecture, executable target and toolchain separately. Running an x64 executable on Windows ARM64 exercises Windows emulation and cannot establish native x64 performance.

## Platform boundaries

The workflow defines desktop jobs for macOS, Windows x64 and Windows ARM64, both host bridge suites, Android ARM64 compilation, the iOS simulator target, and Swift app and test type-checking. These build checks cannot demonstrate native device behavior. Run Android instrumentation on a dedicated clean ARM64 emulator. The test intercepts sharing and checks the print workflow without sending a document or printing paper. To run the iPad tests, use an installed simulator runtime or a test device. Live translation downloads, real hardware, manual visual previews and other opt-in checks are outside the default suite.

Local dependency changes are documented in [lopdf](../vendor/lopdf/ASHINA-PATCH.md), [Hayro syntax](../vendor/hayro-syntax/ASHINA-PATCH.md) and [Hayro interpretation](../vendor/hayro-interpret/MYPDF-PATCH.md).
