# Ashina 3.6.8 reliability checks

## Text editing and preview

- The [layout tests](../tests/rich_text_layout.rs) replace the first word on an indented line, wrap a word containing multiple styles, and fit a word that uses the entire available width before a space. They compare the height needed for a positioned edit with the baselines read from the resulting PDF.
- The editor and the surrounding-text picker use the same [font matching](../src/text_style.rs). They recognize subset prefixes, bold and italic variants, and common serif and monospace substitutes. An unavailable original font can still change letter widths and line breaks.
- The [preview tests](../src/desktop/script_preview.rs) check wrapping, blank lines, right-to-left cursor placement and rotated text layers after reopening. [Input tests](../src/desktop/tests/multilingual.rs) commit edits and check undo and redo against the original and updated bytes. The Mac run includes Arabic, Hebrew and horizontal and vertical Japanese.
- The horizontal preview uses the PDF writer's shaping, line breaks and alignment for Arabic, Hebrew and CJK text. The native editor handles input and keyboard navigation. Very long blocks, tabs, missing fonts or excessive texture sizes can trigger the basic display. The shaped preview allows 8,192 UTF-8 bytes, 256 rows and four million pixels per block. Vertical CJK retains the single-column preview.

## Save, restore and compatibility

[Recovery](../src/recovery.rs) now checks the header and the entire PDF after flushing a snapshot and before replacing the previous one. [Normal saves](../src/file_save.rs) use the same verification with a 64 KiB buffer. Tests simulate same-length corruption at the header, payload, block boundary and final byte, then reopen the previous recovery copy. Separate tests terminate a worker and reopen the saved data. They cannot simulate every storage failure or exclude changes from another process after verification.

The [invoice test](../tests/form_javascript.rs) creates a calculated and formatted form, signs it with a temporary identity, recovers it after restarting the store and saves five incremental updates. Each update checks rejected input, the calculated amount, widget appearance, a multilingual review note and its status. The original signed file remains byte-identical. The signature still verifies for the original revision and is reported as excluding subsequent edits.

The [fidelity tests](../tests/fidelity.rs) also exercise 50 local edits and 50 incremental signed review revisions. Poppler independently renders the edited and untouched areas for the local-edit test.

## Apple silicon measurements

Optimized builds used synthetic documents and separate temporary profiles. The [runner](../scripts/performance.py) discards a warmup pair and alternates execution order. Each CPU timing below is the median across [15 pairs](performance/3.6.8-macos-arm64-289.json). Interaction rows report per-run 95th percentiles over 200 operations. These measurements cover application work on the CPU. They exclude input delivery, GPU completion and display presentation.

| Workload | 3.6.7 | 3.6.8 |
| --- | ---: | ---: |
| 10,000 visible-page queries in a 1,000-page document | 196 µs | 106 µs |
| Warm scroll | 101 µs | 105 µs |
| Switch among eight tabs | 96 µs | 100 µs |
| Type and erase | 42 µs | 41 µs |
| Drag text | 11 µs | 11 µs |
| Commit an edit | 4 ms | 4 ms |

An [initial seven-pair run](performance/3.6.8-macos-arm64-289-initial.json) flagged tab switching for review at 85 → 95 µs. The final build checks the current page before searching and verifies a direct page estimate against actual page edges, falling back to binary search for mixed sizes and rounding. The repeat showed a 46% reduction in lookup time. Scrolling and tab switching were each 4 µs slower, below the 10% review threshold. Peak resident memory changed by less than 1% in each CPU workload.

In [seven scan pairs](performance/3.6.8-macos-arm64-289-scans.json), first raster time moved from 71 to 70 ms. Loading, indexing 1,000 distinct scans, rendering 40 pages and closing took 864 → 833 ms. A separate color test verified 32 renders of 16 large JPEG pages at different zoom levels.

The tab lifetime test closed 1,000 documents across 125 cycles and released all 2,000 tracked textures. A second test simulated two hours across 50 documents and released all 140 tracked textures in the final run. Neither retained a tracked source buffer. These checks track resource ownership. They do not measure total process memory.

## Verification scope

The final macOS ARM64 suite passed **1,066 tests** with zero failures and 34 marked as ignored in the standard run. This includes the 50-revision signed test run separately and counts the recovery subprocess only once. The opt-in workloads above ran separately in release mode. Formatting, Clippy with warnings treated as errors, and both release-note checks passed.

The measurements are local macOS ARM64 results. Windows x64, Windows ARM64 and physical keyboard or IME testing remain separate checks.
