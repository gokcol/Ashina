# Ashina 4.0.7 reliability checks

These checks use synthetic documents, public blank forms and temporary signing identities. No customer documents are required.

The local macOS run passed 1,391 tests with 51 optional tests skipped by default. Separate runs covered selected optional workloads, including the large scans, mixed sessions and dialog screenshots. The Details and Save Changes screenshots matched all four light and dark references pixel for pixel. Both decoding backends passed the 17 PDF filter checks. The Android and iPad bridges each passed four host tests.

## Existing text

An unchanged replacement preserves the original PDF bytes, including alternate text for accessibility. A correction to a single run can reuse its original font, position and spacing. The desktop editor checks the rendered bounds against the preview so a wider glyph cannot silently use the rest of the editing box. When the original run cannot represent the edit safely, the existing block editor handles it.

The tests cover rotated text with word spacing, Japanese character spacing, vertical writing, embedded font subsets, neighboring columns and editing with pending annotations. They check Undo and Redo as well as saved output. Complex shaping and paragraph reflow still have the existing editor’s limits.

## Saving and reopening

- The save test moves a temporary file and creates an unrelated replacement at its old name. It checks interruptions and short writes during both Save and Save As. The cleanup path preserves the replacement and reports the original failure.
- The [fidelity test](../tests/fidelity.rs) makes 100 alternating edits, saving and reopening after each one. Each cycle checks original objects and encoded streams, navigation, fields, comments and object counts. Every tenth cycle compares the untouched rotated page pixel for pixel.
- The separate signed review test appends 50 revisions. Each revision retains the preceding bytes and the original signature, with later edits reported separately. The [mixed fixture](../tests/fidelity/mixed.rs) also changes text, a form and a translucent gradient on a single page.

On macOS with Poppler installed, run the independent reader checks from the repository root.

```sh
review="$(mktemp -d)"
ASHINA_CHECK_POPPLER=1 ASHINA_REVIEW_OUTPUT="$review" cargo test --locked --test fidelity
swift scripts/check-apple-reader.swift "$review/signed.pdf" "$review/reviewed.pdf" "$review/mixed-source.pdf"
```

## Forms and signing

The invoice fixture uses indirect field names and dropdown options with separate labels and export values. A styling change must preserve the selected value, calculation result and appearance. The signature tests reuse a request on the second page, preserve its widget and reject an ambiguous, read-only or already signed request. Verification covers document integrity separately from signer trust. These offline checks do not establish online revocation status or validate trusted timestamps.

Local corpus checks used seven public AcroForms, five IRS XFA read-only cases and eight XFA previews. Independent checks with Poppler and pypdf covered 20 edited widgets on ten pages and found no changed pixels outside the expected regions. XFA remains view-only.

## Rendering and memory

The image cache waits for three distinct transforms before retaining decoded source samples for zoom changes. Retained buffers remain limited to 4 MiB per image, 8 MiB per document and 32 MiB across documents. Oversized scans bypass the cache. Sleeping tabs discard decoded page streams. Tests compare cached output, uncached output, sleep and wake, and exported images.

```sh
cargo test --locked --release --test scan_workload -- --include-ignored --test-threads=1 --nocapture
ASHINA_READER_OUTPUT="$(mktemp -d)" cargo test --locked --release --test reader_comparison -- --ignored --nocapture
cargo test --locked --release --bin ashina mixed_session_latency -- --ignored --test-threads=1 --nocapture
cargo test --locked --release --bin ashina two_hours_of_ui_time -- --ignored --test-threads=1 --nocapture
```

### Measurements on Apple silicon

[Recorded samples](performance/readers/4.0.7-macos-arm64-347.json) compare release builds 346 and 347 on the same Mac running macOS 27.3, using Rust 1.93.1. Four processes ran per version in alternating order. Each process discarded one warm-up and contributed seven timings. The table gives medians in milliseconds. These are rendering measurements with synthetic PDFs and exclude display compositing.

| Task | Ashina 4.0.6 | Ashina 4.0.7 | Apple PDFKit |
| --- | ---: | ---: | ---: |
| Parse and draw page 1 of a 120-page report | 2.51 | 2.33 | 4.10 |
| Parse and draw all 120 pages at 800 × 1,000 | 72.10 | 70.64 | 59.50 |
| Draw one 960 × 1,280 JPEG at 12 zoom levels | 117.61 | 55.15 | — |
| Draw ten distinct 2,400 × 3,200 monochrome scans | 229.99 | 22.56 | — |

All readers used identical PDF bytes for the report. PDFKit finished the full report faster. The 2% change between Ashina versions for this task is small enough to treat as inconclusive. Both Ashina versions produced the same sampled pixel checksums in the two scan workloads. Separate regression tests compare complete pixel buffers.

The [1,000-page scan test](../tests/scan_workload.rs) used five alternating pairs. Median time to load changed from 55 to 58 ms and time to the first raster from 81 to 62 ms. Indexing all 1,000 pages, rendering 40 requested views and closing the document took 153 ms compared with 966 ms. All times are cumulative from the start of the test.

### Memory trade-offs

The table shows median peak resident memory in MiB across four separate test processes per version, alternating order. The measurements include document generation and temporary buffers. The cache limits above apply only to retained image data.

| Workload | Ashina 4.0.6 | Ashina 4.0.7 |
| --- | ---: | ---: |
| 120-page report | 32.26 | 32.37 |
| 12 zoom levels on one JPEG | 31.68 | 43.89 |
| Ten monochrome pages | 17.60 | 17.62 |
| 1,000-page scan test | 104.67 | 127.19 |

The JPEG and 1,000-page runs traded higher peak memory for faster rendering. A separate check counted live Rust allocations across three repetitions in one process. The JPEG reused 3,686,400 bytes of decoded samples across nine zooms and released them on close. For 1,000 pages, both versions peaked near 93.4 MiB of live allocations on the warm runs and settled near 7.8 MiB after every close. These tests found no growth across repeated closes. The remaining difference in peak process memory is unexplained.

One local 4.0.7 run opened 15 generated 40-page documents from disk. Time to the full-page texture entering the draw list was 4.41 ms at the 95th percentile across 29 tab switches. Peak resident memory for the test process was 203 MiB, including setup. Real documents and display resources can require more memory. Simulated two-hour sessions with 32, 50 and 64 documents retained zero source buffers after closing the tabs.

## Distribution

[Store packaging](../packaging/windows/msix/README.md) defaults to x64. ARM64 and x64 have separate native build jobs, OCR bundles, translation runtimes, manifests and artifacts. A negative test requests the opposite architecture and requires rejection. Test identities are isolated from the existing Store product. Direct Windows downloads remain subject to [publisher signing](windows-arm64.md#signing-direct-windows-releases).

Both test packages passed Windows SDK 10.0.26100.0 packing and unpacking on Windows 11 in Parallels. The executables were cross-compiled on macOS with Rust 1.93.1. ARM64 ran natively in the guest and x64 ran under emulation. The tests used cached OCR and translation runtimes, verified binary architectures and checksums, loaded the translation library and recognized two scanned pages. For x64, a separate x64 process checked the DLL exports and ABI because ARM64 PowerShell cannot load an x64 DLL. The guest validation script marked the local source as a test build in place of a Git commit. Neither package was installed or submitted. Performance on physical Windows hardware remains unmeasured.
