# Ashina 3.7.1 reliability checks

## Mac window movement

Mac build 299 supersedes test builds 297 and 298. The measurements below come from 297. The follow-up fixes the handoff from the tab bar to macOS. It retains the original press and waits for the physical release before disabling native window movement again. Build 299 starts tracking at the initial press and removes the timed fallback that made the first movement jump.

The automated checks cover the logo, title, empty tab strip, buttons, tab reordering, menus, full screen, a missing mouse-up event, a declined handoff and fresh touch samples at different scale settings. To check a physical Mac, drag the logo and empty strip, release outside the window, then drag a document tab. Only the last gesture should reorder tabs. Repeat after leaving full screen.

## Mac responsiveness

Build 297 was compared with 3.7.0 (`867446c`) on Apple silicon. [Seven paired window runs](performance/3.7.1-macos-arm64-297-windowed.json) alternated the order of two optimized builds. Each entry below is the median of per-run 95th percentiles in milliseconds. The real window used Metal and scripted actions on synthetic PDFs. Frame intervals measure pacing. Physical input latency and display scan-out are outside this test.

| Action | UI time, 3.7.0 → 3.7.1 | Frame interval, 3.7.0 → 3.7.1 |
| --- | --- | --- |
| Scroll | 0.417 → 0.416 | 8.774 → 8.756 |
| Switch tabs | 0.479 → 0.466 | 8.981 → 8.878 |
| Type | 1.063 → 1.056 | 9.086 → 9.137 |
| Drag | 0.762 → 0.762 | 8.739 → 8.590 |

None of the twelve measurements crossed the 10% review threshold. The largest upward shift was the typing GPU completion callback, from 11.176 to 12.145 ms (+8.67%).

## Drawing and memory

[Seven alternating pairs](performance/3.7.1-macos-arm64-297-drawings.json) after one warmup used the same `dense_fill_interaction_cost` test on each revision. Four rotated rectangles and ellipses used dots and crosshatching at three-point spacing. The median time for 400 hit tests and 200 bounds checks fell from 322.824 to 0.190 ms. Building 80 sets of paint paths fell from 42.842 to 23.342 ms. These timings cover geometry only.

Selection checks use the outline even between stripes. Tests cover concave shapes, flipped axes, rotation, stroke styles, spacing and hatch clipping. The artwork cache checks that a changed image gets a fresh fingerprint and cached metadata cannot keep its pixels alive. History budgeting includes gradient stops, stroke lists and reply records.

## Save and recovery

The desktop tests simulate two overdue tabs and a disk-full error. The oldest deadline runs first. Success in another tab leaves the warning visible until the affected document recovers. A new edit following an idle period gets the normal five-second delay. Continuous edits still have a thirty-second deadline.

File tests cover interrupted and short writes, corrupt staging data, competing changes and termination during a write. Recovery checks cover a killed process, stale claims, live sessions, unreadable folders and recovery of signed edits. The tests inject storage errors without filling a real disk.

## Document fidelity

A mixed document goes through undo, redo and four saves. Each reopen checks the rotated and mirrored group, translucent four-color gradient, hatch spacing, multilingual reply, form rules, link and bookmark. The object count must stay stable. Poppler independently compares the first and fourth exports and checks that the untouched page still matches the source. A separate signed document goes through 50 incremental revisions, checking the signed prefix, signature verification and visibility of later changes.

## Session lifetime

A two-hour simulation advanced the interface clock while real workers rendered and indexed documents. Closing 32 tabs released all 155 tracked textures. At 64 tabs all 157 were released. A separate 125-cycle test closed 1,000 documents and released all 2,000 tracked textures. No tracked source buffer survived closing. These counts measure ownership of specific allocations.

The scan tests indexed 1,000 separate full-page images, verified 40 renders and checked 32 renders of 16 color scans across zoom changes.

[Seven CPU pairs](performance/3.7.1-macos-arm64-297-cpu.json) kept peak resident memory within 1% of the previous release on all three workloads. Typing took 37 µs at the 95th percentile, scrolling took 93 µs and switching tabs took 90 µs. [Seven scan pairs](performance/3.7.1-macos-arm64-297-scans.json) measured a 71 ms median to the first rendered page and 848 ms to close after indexing and rendering. Neither workload crossed the 10% review threshold.

The full Mac run passed 1,089 tests with 37 marked as ignored, counting the child process once. Opt-in measurements ran separately. Formatting, Clippy with warnings treated as errors, release tooling tests and native updater bridge checks passed. These measurements apply to macOS ARM64.

## Reproduction

Run from the repository root with Rust 1.93.1. The independent visual check uses Poppler. The full desktop test suite needs access to native platform services for OCR and certificate trust.

```sh
cargo test --locked --no-fail-fast
ASHINA_CHECK_POPPLER=1 cargo test --release --locked --test fidelity
cargo test --release --locked --test markup_and_fill -- --include-ignored --nocapture
cargo test --release --locked --bin ashina default_and_expanded_sessions -- --ignored --nocapture
ASHINA_TAB_CYCLES=125 cargo test --release --locked --bin ashina repeated_tab_lifetime -- --ignored --nocapture
cargo test --release --locked --test scan_workload -- --include-ignored --test-threads=1 --nocapture
```
