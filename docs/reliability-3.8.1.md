# Ashina 3.8.1 reliability checks

These results cover the local build 310 changes on Apple silicon, macOS 27.3 and Rust 1.93.1. The tests use generated documents and public blank forms. No customer files or personal certificates are needed.

The final macOS run passed 1,141 tests with zero failures. The default suite skipped 43 opt-in tests. Separate runs covered the independent form and text collections, long sessions, scans, drawing fills, page operations, reader measurements, light and dark previews, and DOCX, RTF and HEIC conversions. All 35 focused checks passed in an optimized build with 64 cases per property test. Translation downloads and live update service checks were outside this local run.

## Existing text and page fidelity

- A spacing regression put the start of a number at 40 pt instead of 52.6 pt. The [native edit tests](../tests/fidelity.rs) now verify the starting position, the following currency label, and the page sharing the same streams. A separate test lengthens and then shortens an indented word. When a change would shift the next text run, Ashina asks for a whole-line selection. It declines to replace text used as a clipping mask.
- The page writer checks that every content stream can be read completely before replacing a page. Truncated instructions, missing streams and unsupported inline images stop the edit. Reading damaged documents remains tolerant. Inline image coverage includes raw samples, ASCII hexadecimal, ASCII85, and a one-bit mask. A CRLF after the image data marker must survive saving because readers disagree on where the first pixel starts.
- Poppler at 72 dpi checked each image fixture against its original. Only the edited text region changed. The second page was identical. The separate save, recover and resave test changed 481 pixels inside its edit region and zero on the second page. A separate run used 512 generated rows containing whitespace, arbitrary bytes and a false end marker.
- A six-page sample went through reordering, insertion, deletion, rotation and cropping. At 144 dpi all three appended pages matched their sources, all three extracted pages matched the selected pages, and all six pages in the three split files matched the organized PDF.
- The multilingual checks reopened 14 whole-line edits and three partial edits. They covered Chinese, Japanese, Korean, vertical Japanese, Arabic, Hebrew, mixed directions and Latin text. Poppler output at 144 dpi matched the corresponding saved 3.6.5 reference images for all 17. These cases exercise supported mappings. Other fonts and encodings can still prevent safe editing.

## Other readers

The [form checks](../tests/form_compatibility.rs) passed on seven independent forms. The [independent check](../scripts/check-form-corpus.py) verified saved values and visible text. Across ten pages no pixels changed outside the 20 expected widgets. The large form test imported 24 values on each of three runs.

The signed fixture uses a disposable identity. Fifty successive review updates kept the preceding bytes intact. Ashina checked the signature after each update. Poppler verified the signed bytes before and after, distinguishing full coverage from changes made after signing. These tests do not establish certificate trust. [Apple PDFKit](../scripts/check-apple-reader.swift) read the original and new comments, names, field value and bookmark. A separate pypdf inspection confirmed the two reply references. PDF Expert 3.13.6 displayed the review copy, the AB-123 form value, the original note and the multilingual note. Its reply presentation and signature validation remain unverified.

## Reusing images and export resources

Ashina remembers up to 32 recent image references and retains the processed pixels only on a second use. A single pass over distinct scans retained zero image pixels. Up to 16 prepared images share 8 MiB per document cache, with a 4 MiB limit per image and a 32 MiB process-wide ceiling on cached pixels. These limits exclude active page buffers, document data, fonts and other application memory. Sleeping tabs drop their render cache, and closing a document or finishing an export releases its remaining cache allocations.

The [memory and appearance tests](../tests/image_cache.rs) filled four caches to the limit, confirmed a fifth could render without retaining extra pixels, and verified that dropping a cache made space available again. The tests cover eviction, equal image dictionaries with different contents, changed palettes between pages, clipping, soft masks, rotation, scaling, interpolation and reopening a document. Context-dependent images use the original drawing path.

Batch exports reuse font and outline data for up to 16 pages at a time. In the [export checks](../tests/viewer_memory.rs), 35 pages at alternating scales matched fresh renders across two resets. PNG and JPEG files for pages 1, 3, 16, 17 and 18 matched individual exports byte for byte. All 1,440 viewer and export buffers across six synthetic workloads matched the corresponding pre-change SHA-256 digests. Another 186 renders across 26 form, multilingual and review files matched fresh renders with the cache cold.

## Responsiveness

The [30 paired runs](performance/3.8.1-macos-arm64-310-cpu.json) used unmodified workloads from 3.8.0 build 309. Each of two series alternated execution order after a warm-up pair. Page lookup now stops once a page fills the visible height and lets the compiler inline the lookup. Mixed-page tests compare the result against a complete scan. The new lookup was faster in all 30 pairs.

| Median measurement | 3.8.0 | 3.8.1 |
| --- | ---: | ---: |
| Open eight documents | 22 ms | 22 ms |
| Typing, 95th percentile | 38 µs | 38 µs |
| Dragging, 95th percentile | 10 µs | 10 µs |
| Apply an edit | 4.5 ms | 4 ms |
| 10,000 page lookups | 55 µs | 33.5 µs |
| Scroll, 95th percentile | 78 µs | 86.5 µs |
| Switch tabs, 95th percentile | 80 µs | 84.5 µs |
| Peak resident memory during navigation | 117.8 MiB | 121.0 MiB |
| 300-page automation | 29 ms | 28 ms |

The first nine pairs flagged scrolling and tab switching for review. All 12 metrics passed in the next 21 pairs. Across all 30 pairs, 11 metrics passed and scrolling remained under review. The median of the scroll times rose 10.9%, while the median of the differences within each pair was 0 µs. Five pairs exceeded the 10% slowdown threshold. The existing regression rule requires at least 24 of 30 pairs to exceed it. Keep tracking scrolling on the next native runs.

These timings measure local processing. The display and physical input add latency. Simulated two-hour sessions at 32, 50 and 64 tabs released all tracked sources after close. The scan workloads passed, including 1,000 distinct monochrome pages and 16 large color JPEG scans.

### Independent rendering comparison

An [initial comparison](performance/readers/3.8.1-macos-arm64-310-before.json) exposed a gap on a [120-page report](../tests/reader_comparison.rs) that draws the same scan on every page. The [paired measurements](performance/readers/3.8.1-macos-arm64-310-images.json) compare the local 3.8.1 renderer before and after resource reuse, alongside Apple PDFKit. Each engine ran in four processes in varying order. Each process opened the PDF from memory eight times. The medians use the last seven passes per process, or 28 timed passes per engine and file.

Times in milliseconds include parsing and rendering all 120 pages at 800 × 1,000 pixels. The viewer uses the display rendering path. Export measures page buffers before PNG or JPEG encoding. Disk access, user input and window presentation are excluded. The first four fixtures use the same 1 MiB report with selected drawing commands omitted. The last two each contain 120 uncompressed 1,024 × 1,024 grayscale images. Only the references change between them.

| Synthetic PDF | Viewer before | Viewer now | Export before | Export now | PDFKit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Text and shared scan | 85.10 | 37.62 | 98.35 | 37.40 | 24.67 |
| Shared scan only | 83.04 | 35.70 | 82.23 | 34.57 | 24.54 |
| Text only | 15.35 | 15.43 | 28.37 | 15.36 | 20.32 |
| Blank pages | 12.99 | 12.97 | 12.03 | 12.03 | 19.35 |
| 120 MiB, one image referenced | 87.63 | 40.01 | 102.42 | 41.45 | 25.26 |
| 120 MiB, distinct image per page | 88.02 | 86.86 | 102.57 | 88.57 | 231.52 |

On the original report the viewer took 55.8% less time and export rendering took 62.0% less time. First-page viewer time was effectively unchanged at 0.93 to 0.95 ms. PDFKit rendered the first page in 2.17 ms and still finished the full report sooner. Results depend on the document. With distinct scans the viewer changed little and export rendering took 13.6% less time.

Median peak resident memory for the combined viewer and export process changed from 31.6 to 31.5 MiB on the report. The large shared-image case went from 434.4 to 435.7 MiB and the distinct-image case from 419.4 to 426.8 MiB. These totals include source bytes, parser allocations and transient buffers. The cache limits apply only to retained image pixels.

PdfCraft 0.23.2 and PDF Expert opened the report and displayed page 120. These were compatibility checks. No desktop app timings or Acrobat validation are included.

## First use and platform scope

The inspector and status message use the current page and document revision. A review text box no longer hides guidance on how to add text. The tests cover an image-only page, a blank page, stale inspection results and existing text. Checked light and dark captures of blank, populated and actively edited pages. This pass adds no controls.

Windows x64 and ARM64 passed cross-target checks with the GNU LLVM targets. Native Windows execution and the MSVC builds still need verification. The Android and iPad bridge tests ran on the Mac host. Neither mobile UI was tested.

## Repeating the checks

Use a new temporary directory for each run. The review test exports only the synthetic PDFs. Poppler needs pdftoppm, pdfsig and pdfinfo. The Swift command uses the macOS SDK.

```sh
qa="$(mktemp -d)"
ASHINA_CHECK_POPPLER=1 ASHINA_REVIEW_OUTPUT="$qa/review" cargo test --locked --no-fail-fast
swift scripts/check-apple-reader.swift "$qa/review/signed.pdf" "$qa/review/reviewed.pdf"
PROPTEST_CASES=512 cargo test --locked --test fidelity inline_pixels
PROPTEST_CASES=64 cargo test --locked --release --bin ashina -- desktop::tests::reliability desktop::content::multilingual desktop::reading::tests
MYPDF_PAGE_PROOF_DIR="$qa/pages" cargo test --locked --test pages page_operations_visual_proof -- --ignored
cargo test --locked --release --bin ashina over_two_hours_of_ui_time -- --ignored --test-threads=1
cargo test --locked --release --test scan_workload -- --include-ignored --test-threads=1
ASHINA_READER_OUTPUT="$qa/readers" cargo test --locked --release --test reader_comparison -- --ignored --nocapture
swiftc -O scripts/check-apple-reader.swift -o "$qa/reader"
"$qa/reader" "$qa/readers/Ashina-120-pages.pdf"
python3 scripts/performance.py "$ASHINA_380_CHECKOUT" "$PWD" "$qa/paired.json" --pairs 9
python3 scripts/performance.py "$ASHINA_380_CHECKOUT" "$PWD" "$qa/repeat.json" --pairs 21
```

For the last two commands, set `ASHINA_380_CHECKOUT` to a clean checkout of `032a0991` and use distinct build directories. Run timings on an idle machine. To reproduce the combined summary, concatenate both reports' `samples` arrays in order and call `compare` in `scripts/performance.py` on the complete list. The reader commands run the shared-scan report. The five additional diagnostic variants are described in the comparison above. The independent form and language corpora are separate local fixtures described in [the compatibility guide](reliability-3.6.3.md).
