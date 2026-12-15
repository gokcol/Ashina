# Ashina 3.6.7 reliability checks

## Document tabs

Open **Settings → Appearance → Document tabs** to adjust the limit across all groups. The default is 32 and the range is 1–64. Reducing the limit keeps current tabs open. At the next session restore, the last active file takes priority if the limit would exclude it. A one-time suggestion at ten tabs explains how to create a group without interrupting other status messages.

**Close inactive saved tabs after** is off by default. When enabled, the interval starts at seven days. Enter any whole number of days from one upward. A day is 24 elapsed hours. Selecting a tab, leaving it or saving successfully restarts its timer. The workspace stores the time locally. Older sessions without this information start fresh when restored.

Ashina checks inactive tabs about once a minute while running. It skips the active document, unsaved work, unfinished edits and files that have not finished opening. The file must still match its saved fingerprint on disk. Verification runs in the background. A visit, edit or change in settings can cancel a pending close. The PDF stays on disk and **Reopen Closed Tab** works during the same session.

## Reliability coverage

Before the compression update, the full macOS run with Poppler enabled passed 1,054 tests, failed none and skipped 34 marked as ignored. The long session and large scan checks below ran separately in release mode. Clippy passed with warnings treated as errors.

- **Compression.** The follow-up passed 587 desktop tests and 68 integration tests across automation, basic PDF operations, stream filters and reliability. The [dialog tests](../src/desktop/shrink.rs) compare the preview with the saved byte count after an unsaved annotation, exercise Cancel, quality changes and Undo, and reject outdated results. Password-protected documents show an approximate size because fresh encryption can slightly vary the output length. The [image test](../tests/basics.rs) checks the five resolution limits and the resulting sizes on the same synthetic photo.
- **Sessions.** The [workspace tests](../src/desktop/workspace/inactive.rs) cover the exact day boundary, clock rollback, long intervals, old sessions, a missing file, an external change, pending verification and reopening. The [desktop workload](../src/desktop/tests/reliability.rs) stepped through 120 minutes of simulated UI time across 50 documents and 1,000 pages with zoom, navigation, edits, undo and redo. Closing released all 141 tracked page textures in the final run. Another 125 cycles closed 1,000 documents and released 2,000 tracked textures. Both runs released all tracked source buffers. Total system memory was outside the scope of these ownership checks.
- **Viewer.** Visible pages take priority over sidebar thumbnails and nearby pages. Each tab may have two raster requests outstanding. Rapid scrolling drops unsubmitted work from the previous viewport. Opening a disk file of at least 4 MiB overlaps fingerprinting and PDF parsing. The first worker event must have the matching save baseline.
- **Save and export.** The [file tests](../src/file_save.rs) inject failures including truncation, same-length corruption across 64 KiB boundaries, timeouts and connection resets. They check the previous destination and temporary files. These are simulated failures. A separate process can still modify a file between the final check and replacement.
- **PDF round trips.** The [fidelity tests](../tests/fidelity.rs) alternate text over 50 save and reopen cycles and check unrelated objects, forms, reading structure, metadata and object counts. Poppler checks the rendered edit region and the untouched page. A second document goes through 50 incremental review revisions with multilingual replies and status changes. The original signed bytes and digest remain valid. Each verification must report that later changes fall outside the signature. An invisible signature field remains present without a clickable rectangle.
- **Undo history.** A single pass counts shared PDF and image data while trimming history. A reference test compares the retained history with stepwise eviction across six budgets and five undo positions.

## Initial macOS results on Apple silicon

Measurements compare 3.6.6 with build 288 using synthetic files and temporary profiles. The [windowed probe](../benches/desktop_frames.rs) drives eight 120-page documents with 264 scripted inputs per run. The table shows medians of per-run 95th percentiles in milliseconds across [five alternating pairs](performance/3.6.7-macos-arm64-288-frames.json). The graphics callback includes queue time. It does not measure display presentation or OS input delivery.

| Action | UI update | Graphics completion | Frame interval |
| --- | ---: | ---: | ---: |
| Scroll | 0.203 → 0.197 | 11.614 → 11.638 | 9.248 → 9.584 |
| Switch tabs | 0.243 → 0.226 | 13.563 → 13.568 | 9.768 → 9.836 |
| Type and erase | 0.775 → 0.756 | 13.643 → 12.741 | 11.905 → 10.970 |
| Drag | 0.550 → 0.563 | 12.053 → 12.996 | 10.455 → 11.114 |

Graphics completion for dragging rose 7.8%. Monitor this in the next comparison. Neither the windowed run nor the [21-pair CPU and memory run](performance/3.6.7-macos-arm64-288.json) crossed the [regression threshold](../scripts/performance.py). Peak resident memory changed by less than 0.3% in each measured workload.

The [scan comparison](performance/3.6.7-macos-arm64-288-scans.json) used nine alternating pairs after one warmup pair. The input contained 1,000 distinct monochrome scans. Median time from opening to the loaded event changed from 53 to 50 ms, the first thumbnail from 75 to 71 ms and completion of indexing, 40 renders and close from 859 to 850 ms. A separate correctness test exercised 16 large RGB JPEG scans.

## Initial Windows 11 results in Parallels

The [ARM64](performance/3.6.7-windows-arm64-288-frames.json) and [x64](performance/3.6.7-windows-x64-288-frames.json) probes ran in the same Windows 11 ARM guest. The guest ran ARM64 natively and emulated x64. Both builds used a DX12 CPU adapter, one queued frame and the software backdrop optimization. These results are specific to that environment. The host was also running PDF fidelity tests during the first comparison.

All 20 runs completed. Each architecture used five pairs with alternating order. The measurements use the same units and workload as the macOS windowed comparison.

| Action | ARM64 UI | ARM64 graphics completion | x64 UI | x64 graphics completion |
| --- | ---: | ---: | ---: | ---: |
| Scroll | 0.464 → 0.423 | 50.181 → 50.605 | 0.796 → 0.787 | 50.065 → 50.143 |
| Switch tabs | 0.544 → 0.592 | 91.531 → 91.558 | 0.978 → 1.807 | 91.426 → 98.840 |
| Type and erase | 1.667 → 1.320 | 49.814 → 49.850 | 2.424 → 2.401 | 49.956 → 49.951 |
| Drag | 0.659 → 0.625 | 49.838 → 49.835 | 1.111 → 1.144 | 49.840 → 49.854 |

The x64 tab-switch UI time rose 84.8% in the median, with three of five pairs more than 10% slower. That triggers review. Four pairs would be required for the regression threshold. The corresponding median frame interval rose 2.1%, from 49.893 to 50.933 ms. ARM64 typing improved in the UI phase while graphics completion remained close to 50 ms.

### x64 follow-up

The [second x64 comparison](performance/3.6.7-windows-x64-288-frames-repeat.json) started after the Mac test suite finished. Both executable hashes matched the first comparison. All 16 runs completed with the same emulated x64 architecture, DX12 CPU adapter and rendering options. We excluded one warmup run per version and compared seven pairs, alternating which version ran first. Each measured run included 72 tab switches. The table shows medians of run-level P95 times in milliseconds, with 3.6.6 first.

| Action | UI update | Graphics completion | Frame interval |
| --- | ---: | ---: | ---: |
| Scroll | 1.156 → 1.255 | 70.982 → 79.085 | 40.927 → 42.878 |
| Switch tabs | 1.653 → 2.598 | 123.839 → 138.751 | 69.308 → 79.150 |
| Type and erase | 3.353 → 3.090 | 70.539 → 66.066 | 39.471 → 33.904 |
| Drag | 2.049 → 1.891 | 68.273 → 66.205 | 39.382 → 33.860 |

**Tab switching exceeded the regression threshold on emulated x64.** The UI phase took 0.945 ms longer (+57.2%) and exceeded the 10% threshold in six of seven pairs. The median tab-switch graphics completion time increased 12.0% (four pairs over 10%) and the interval increased 14.2% (five pairs over 10%). Scroll graphics completion also warrants review at +11.4% (four pairs over 10%). The latter three measurements fell short of the six pairs needed to flag a repeatable slowdown.

Absolute times varied between sessions for both versions. Compare versions within each session. The probe measures application updates, graphics callbacks and frame intervals separately. These results identify the affected interaction, but cannot establish the cause or predict timings on native x64 hardware.

## Rapid tab switching

An instrumented x64 run showed that only four full-size page images survived in the shared 128 MiB cache while cycling through eight documents. Each revisit triggered more work. A single switch still requests full resolution. When a second switch follows within 180 ms, Ashina reuses the closest cached page image. For a missing image it requests a smaller preview sized to share half the cache across the open tabs. Nearby pages can wait. After the last switch the viewer requests full detail at the original zoom and position. The underlying document and editing coordinates stay unchanged.

Reading and workspace preferences wait for a quiet moment during a burst. The existing ten-second checkpoint and exit flush still apply. The [viewer tests](../src/desktop/reading.rs) check preview reuse, return to full resolution, stable positioning, the preview budget and the checkpoint during continuous switching.

Two diagnostic x64 runs per candidate counted cached images and pending requests after cache trimming on each switch. We excluded the first circuit of eight tabs in each run. All 128 subsequent observations per candidate showed the same pattern. The initial candidate had four images and one pending request. The revised build had eight images and no pending requests. Timing measurements below used the regular benchmark without per-frame diagnostics.

### Balanced Windows comparison

The same guest ran 3.6.6, the initial 3.6.7 candidate and the revised candidate. We checked the first two executable hashes against the original runs. After one warmup per build, six rounds covered all six possible orders. Each build ran twice in each position, with 432 measured tab switches per build and architecture. The reports record the order and total Mac CPU utilization sampled every two seconds. This includes the VM and other apps. No Mac builds or test suites ran concurrently. CPU utilization alone cannot identify the effect of any particular app.

The table shows the median of the six per-run P95 times in milliseconds. The final column compares the two 3.6.7 candidates.

| Platform and stage | 3.6.6 | Initial 3.6.7 | Revised 3.6.7 | Change |
| --- | ---: | ---: | ---: | ---: |
| x64 UI | 2.157 | 1.956 | 1.260 | −35.6% |
| x64 graphics completion | 140.726 | 139.345 | 107.561 | −22.8% |
| x64 frame interval | 78.720 | 75.374 | 57.894 | −23.2% |
| ARM64 UI | 1.025 | 0.883 | 0.775 | −12.3% |
| ARM64 graphics completion | 148.713 | 149.472 | 113.630 | −24.0% |
| ARM64 frame interval | 76.861 | 76.419 | 58.243 | −23.8% |

On emulated x64 the earlier slowdown relative to 3.6.6 did not recur even with the initial candidate. The revised build had shorter tab-switch frame intervals in all six rounds against both the [3.6.6 baseline](performance/3.6.7-windows-x64-288-frames-balanced.json) and the [initial candidate](performance/3.6.7-windows-x64-288-frames-fix.json). Median host CPU busy time across runs was 28.9%, 28.8% and 27.5%, respectively. The slowest frames still exceeded a 60 Hz frame budget.

On ARM64 the revised build also had shorter tab-switch frame intervals than both earlier builds in all six rounds. Median host CPU utilization was 26.4%, 26.9% and 27.4%, respectively. Timing changed markedly during the session. For instance, the [3.6.6 baseline](performance/3.6.7-windows-arm64-288-frames-balanced.json) ranged from 42.6 to 83.2 ms for the tab-switch frame interval.

The ARM64 typing UI phase improved 10.4% relative to 3.6.6 but rose from 1.892 to 2.239 ms relative to the [initial 3.6.7 candidate](performance/3.6.7-windows-arm64-288-frames-fix.json). Five of six pairs were over 10% slower. The drag UI phase also warranted review against both versions. The corresponding frame intervals changed by at most 1.2%.

### ARM64 follow-up under background load

The [repeat with the same two 3.6.7 binaries](performance/3.6.7-windows-arm64-288-frames-confirm.json) used one warmup per build and six alternating pairs while the Mac ran the signed PDF fidelity test. Median host CPU utilization rose to 55.1% for the initial candidate and 52.8% for the revised build. The revised build had shorter tab-switch frame intervals in all six pairs. The median P95 fell from 49.746 to 33.608 ms. Typing UI time fell from 1.337 to 1.188 ms and drag UI time fell from 0.682 to 0.665 ms. The earlier typing slowdown did not reproduce. Keep monitoring it. Total host CPU utilization does not explain all variation across these sessions.

### macOS follow-up

In [five alternating pairs](performance/3.6.7-macos-arm64-288-frames-fixed.json) against 3.6.6, tab-switch graphics completion fell from 15.058 to 12.153 ms and the frame interval fell from 10.013 to 9.645 ms. The UI portion rose from 0.244 to 0.382 ms for switching and from 0.562 to 0.927 ms for typing. Both warrant review, with three out of five pairs over the threshold. Typing frame intervals rose 5.7%. No Mac metric met the repeatable regression criterion.

The [six-pair repeat](performance/3.6.7-macos-arm64-288-frames-confirm.json) ran while the signed PDF fidelity test continued. Median CPU utilization was 37.5%. Tab-switch graphics completion fell from 15.215 to 11.814 ms and frame intervals fell from 10.116 to 9.846 ms. The previous increases in tab-switch and typing UI time did not recur. Typing frame intervals rose 4.4%, below the review threshold.

## Reproduction

Use Rust 1.93.1 and Poppler for the independent pixel check. Run each workload separately. The [previous test guide](reliability-3.6.6.md) describes how to compare the windowed probes from two revisions.

```sh
ASHINA_CHECK_POPPLER=1 cargo test --locked --no-fail-fast
cargo test --release --locked --test scan_workload -- --include-ignored --nocapture --test-threads=1
cargo test --release --locked --bin ashina fifty_documents_over_two_hours_of_ui_time -- --ignored --nocapture
ASHINA_TAB_CYCLES=125 cargo test --release --locked --bin ashina repeated_tab_lifetime -- --ignored --nocapture
```

To compare scan timings, run `cargo test --release --locked --test scan_workload --no-run` on each revision and keep the two test executables under separate names. Both must use the same scan fixture. Run `python3 scripts/performance.py --scans --pairs 9 path/to/base path/to/candidate scans.json`. The runner discards one warmup pair and checks that every sample indexed 1,000 pages and rendered 40 views.
