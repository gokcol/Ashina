# Ashina 3.6.5 reliability checks

This maintenance build targets five parts of the desktop workflow. It keeps the existing feature set. The measurements below use synthetic PDFs and public blank forms.

## PDF round-trip fidelity

The [round-trip test](../tests/fidelity.rs) builds a two-page PDF with shared resources and a rotated, cropped second page. It exports the unedited document, inserts text, edits the new text, exercises Undo and Redo, saves a copy, restarts the recovery store and saves the recovered file again. It checks that the source file is byte-for-byte unchanged.

- Every original indirect object is compared after export. The edited page may append one annotation reference. Original annotation references must stay in order. Encoded streams and their dictionaries must match, even if their offsets change.
- The fixture includes a WinAnsi font and accented text, a color image, a visible optional content group, a link, an outline, page labels, Info and XMP metadata, a foreign note and reply, and a field with a separate widget and appearance. After reopening, a JavaScript validation rule must reject an invalid code and normalize a valid one.
- Poppler independently renders each crop box at 72 dpi. The no-op export and second save matched their respective inputs. The first edit changed 481 pixels inside the intended rectangle on this Mac. No pixels changed outside it or on page two. The test requires a visible change inside the rectangle without depending on a specific font rasterizer's pixel count.
- Seven [public forms](reliability-3.6.3.md#reproduction) passed independent pypdf and Poppler checks for 20 widgets across ten pages. No unrelated pixels changed.
- Fourteen full-line and three partial multilingual edits passed. Poppler renders at 144 dpi matched the local 3.6.4 reference outputs. The cases include CJK, vertical text, Arabic, Hebrew and mixed-direction text. Results depend on the fonts available on the host.

These checks cover the fixtures and supported edit paths. They cannot guarantee identical results for arbitrary PDFs or every third-party reader.

## Maintenance changes

1. **Editing** reuses the parsed PDF for a text-layer update and applies its rotation in the same write. Plain replacements get a full-length style span. Rotating native text checks the replacement for unmapped characters and confirms neighboring text did not move.
2. **Saving and recovery** reject output beyond the reader's size limit and verify the snapshot payload before discarding a listed copy. A simulated restart recovers all 70 files in a large session. The scan reports truncation at 512 directory entries or 1,024 snapshots including unreadable ones. Tests cover moves during staging, stale saves and an incremental signed edit after recovery. The original signature still verifies for the previously signed bytes. Later edits remain outside its coverage.
3. **Large files** use a shared input allocation and skip intermediate render requests for the same page and raster type during rapid zoom changes. The [scan workload](../tests/scan_workload.rs) indexed 1,000 different 2,400 × 3,200 monochrome images and verified 40 sampled renders, alternating thumbnails and larger views. It also checked that the worker released the source on close. Each synthetic page encodes its index using ten bands. This workload does not represent photographic scans.
4. **Memory** accounts for voice clips, ink, text and replies in the undo budget. Shared recordings and PNGs count once. An 18-cycle image test stayed within budget and released its source after closing. These checks cover tracked payloads. GPU allocations and other caches are separate.
5. **Interface** tests exercise both panel toggles through pointer, synthetic touch and keyboard shortcuts at 125% zoom on the middle page of a three-page PDF. They check that the page, zoom, source allocation and revision survive. The extended suite runs mode switching and multilingual properties with 64 cases per property.

## Reproduction

Use Rust 1.93.1 and Poppler. The normal suite runs the structural checks and a smaller 17-page scan test. macOS CI also runs the independent rendering comparison. The [performance workflow](../.github/workflows/performance.yml) runs the larger scan after timing each platform.

```sh
cargo test --locked --no-fail-fast
ASHINA_CHECK_POPPLER=1 cargo test --locked --test fidelity -- --nocapture
PROPTEST_CASES=64 cargo test --locked --bin ashina -- desktop::tests::reliability desktop::content::multilingual
cargo test --locked --release --test scan_workload -- --include-ignored --nocapture
cargo test --locked --release --bin ashina repeated_tab_lifetime -- --ignored --nocapture
cargo run --locked --release --example history_memory_stress -- --cycles 18 --hold-seconds 0
```

See the [engine test guide](pdf-reliability.md) for the independent input corpora, platform dependencies and failure injection tests.

## Local results for Mac ARM64 build 286

Using Rust 1.93.1, the [first 11 pairs](performance/3.6.5-macos-arm64-286-initial.json) flagged typing, dragging and scrolling for review. Their sample times varied widely. None crossed the [repeatability threshold](reliability-3.6.4.md#performance-baseline). A [second run of 31 pairs](performance/3.6.5-macos-arm64-286.json) with the same binaries cleared all 12 measurements. The table pools all 42 pairs from both runs, excluding each run's warm-up. The comparison used the local 3.6.4 checkout at `8953831` and the uncommitted 3.6.5 candidate. Both used identical benchmark sources.

| Median across 42 pairs | 3.6.4 | 3.6.5 |
| --- | ---: | ---: |
| Apply text edit in memory | 6 ms | 5 ms |
| Type or delete, p95 | 39 µs | 39 µs |
| Drag text, p95 | 11 µs | 11 µs |
| Open eight documents | 24 ms | 23 ms |
| Index and render the shared-image report | 78 ms | 78 ms |
| Scroll, p95 | 86 µs | 88.5 µs |
| Switch tabs, p95 | 91 µs | 91 µs |
| Look up 10,000 viewports | 158.5 µs | 157.5 µs |
| Apply the 300-page automation | 31 ms | 31 ms |
| Peak editor process memory | 167.1 MiB | 163.3 MiB |
| Peak navigation process memory | 150.4 MiB | 150.6 MiB |
| Peak automation process memory | 128.6 MiB | 128.9 MiB |

The editor and navigation timings measure CPU work. Screen refresh, GPU presentation and device latency are outside these measurements. The previous hosted macOS commit time of 29 ms did not reproduce locally. Hosted comparisons are still needed to evaluate that result. The 200-document lifetime check passed before each timed run.

The macOS default suite passed 1,029 tests and skipped 32 opt-in cases, counting the signed recovery child only once. Additional runs covered the two bridge suites (four host tests each), the iPad Swift interface and XCTest compile check, Poppler encryption checks, the larger scan, public forms, lifetime tests and extended properties. Windows x64 and ARM64 passed cross-target Rust checks including tests. Windows executables and physical touchscreen input were not exercised in this local run.
