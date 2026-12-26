# Ashina 3.8.6 desktop checks

The local macOS run passed 1,218 tests with zero failures. The standard test command skipped 47 opt-in cases. Separate runs covered the dialog images, document lifetime, responsiveness and PDF readers described below. The Android and iPad bridge suites passed four tests each on the host. Formatting, Clippy and 16 checks for the performance and release scripts passed.

Both Windows targets passed compilation checks for the desktop application and tests. Windows runtime checks and the hosted workflow are still unverified for this revision.

## Interface

The [dialog tests](../src/desktop/tests/dialogs.rs) cover 56 in-app views. They exercise mouse, touch, Escape and applicable footer controls. Additional cases check focus order, disabled actions, nested windows, unsaved drafts and destructive prompts. Resizable utility windows retain their inner size and position across restarts. The placement test includes a smaller display.

The layout matrix checks key controls in Settings, My Details and Save Changes at 720 × 480 logical points. Five visual styles, light and dark appearances and four display scales produce 120 cases. All passed. Four [image comparisons](../tests/visual-baselines/README.md) cover My Details and Save Changes in Studio light and dark. Native file pickers, system alerts and physical touch input are outside this automated coverage.

## Saving, recovery and fidelity

- Save All checks each file in turn. The tests cover conflicts with external changes, cancellation in the same frame as a write completes, newer edits during a batch and saving only checked documents. A failed batch leaves the tabs open. Successful earlier writes remain on disk.
- Comparing against the saved file uses a read-only reference and preserves the working copy. Tests exercise an external replacement, undo and redo, and keeping the comparison snapshot out of the tab bar.
- Previewing a recovery copy preserves the copy. Tests cover two tabs sharing a suggested name and a real PDF whose name matches a recovery tab.
- All 11 [round-trip cases](../tests/fidelity.rs) passed with Poppler checks enabled. Two same-named forms in separate directories went through recovery, inspection and three verified saves apiece. The checks include multilingual titles, field validation, links, bookmarks and exact pixels on the untouched rotated appendix. Apple PDFKit independently recognized fields, comments and bookmarks in both the signed and subsequently reviewed files.

## Document health and search

Health tests cover inherited required fields, review state, fonts, page boundaries, attachments, hidden content, signed documents and incomplete scans. A finding can jump to its page. Editing the PDF invalidates old results. The report offers guidance. It cannot certify that content is safe to disclose or validate a digital signature.

Search tests cover tab groups, inactive tabs, changed indexes, closing tabs during a query, matching and keyboard navigation. Search reports when the index or result limits are reached. The result list draws visible rows only.

## Performance

The [paired benchmark](../scripts/performance.py) compared the 3.8.5 source at `704a140` with the local 3.8.6 changes on the same Apple silicon Mac. Both optimized builds used the same benchmark code and synthetic PDFs. The run alternated order and used seven measured pairs after one warm-up pair.

| Metric | 3.8.5 | 3.8.6 |
| --- | ---: | ---: |
| Typing and backspace, p95 | 16 µs | 17 µs |
| Dragging text, p95 | 10 µs | 10 µs |
| Scrolling a loaded page, p95 | 73 µs | 74 µs |
| Switching tabs, p95 | 77 µs | 77 µs |
| Committing an edit | 5 ms | 5 ms |
| Indexing the navigation fixture | 76 ms | 74 ms |
| Automation report | 24 ms | 24 ms |

Each p95 value is the median of seven runs of 200 events. These are CPU timings. They exclude physical input, GPU presentation and display latency. All 12 reported metrics stayed within the comparison threshold. Median peak resident memory changed by less than 1% in each of the three workloads.

In separate optimized runs, sessions with 32, 50 and 64 PDFs advanced through two hours of simulated interaction each. After closing, the tests found no retained PDF sources or tracked page textures. Repeated zooming retains at most two full-page scales per page, independently of thumbnails. Three runs of five interactions with 200 events each recorded no samples over 100 ms. These accelerated checks do not measure two hours of real-world memory use.

## Repeat selected checks

```sh
cargo test --locked --no-fail-fast
ASHINA_UI_CAPTURES="$PWD/artifacts/dialogs" cargo test --locked --bin ashina reviewed_dialog_screenshots -- --ignored --nocapture
cargo test --locked --release --bin ashina two_hours_of_ui_time -- --ignored --test-threads=1 --nocapture
review=$(mktemp -d)
ASHINA_CHECK_POPPLER=1 ASHINA_REVIEW_OUTPUT="$review" cargo test --locked --test fidelity
swift scripts/check-apple-reader.swift "$review/signed.pdf" "$review/reviewed.pdf"
```

The last two commands require Poppler and macOS with Swift and PDFKit. The [performance workflow](../.github/workflows/performance.yml) prepares the same workload in both source trees for a release comparison.
