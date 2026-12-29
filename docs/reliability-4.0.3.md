# Ashina 4.0.3 performance and reliability

## What changed

- **Opening and navigating PDFs.** Completed opens share one history update per event batch. Reading positions still use a lock, a synced temporary file and replacement. Serializing before writing eliminates thousands of small writes with a full history. A locked document waits for user input without an indexing timer.
- **Save and recovery.** Saving compares the destination on disk with the file actually read. Windows limits concurrent writes during verification. Another application could still change the path between verification and replacement. A recovery result for an earlier edit can no longer acknowledge a newer copy after Undo and Redo. Normal shutdown gives queued cleanup and acknowledgment work up to two seconds to finish.
- **Editing.** Edit and Forms share one inspection of the page. The text preview keeps the original rasterization and uploads the affected pixels with an interpolation margin. The full background still exists temporarily during rendering. Tests compare the patch byte for byte with the full page and check zoom changes, pending clicks and form editability.
- **Memory.** Glyphs share font names during text extraction. Idle tabs share a 32 MiB allowance for return pages, down from 64 MiB during active use. The most recent return page can exceed that allowance. Active pages, edits and undo history are preserved.
- **PDF preservation.** Adding a digital signature retains fields and annotations referenced through indirect arrays. Broken lists fail safely. The verification and removal paths understand the same Unicode field names. The tests include a multilingual signature request, a second signing and a 50-save review cycle.

## Local results

Apple silicon Mac, optimized 4.0.2 and 4.0.3 builds. The mixed-session results are medians of five alternating pairs after warmup. The page inspection result compares separate and shared analysis in eleven pairs on page 60 of a 120-page PDF.

| Measurement | 4.0.2 or separate analysis | 4.0.3 |
| --- | ---: | ---: |
| First full page in a 15-document session | 79.6 ms | 42.0 ms |
| Switch to full page, median | 0.147 ms | 0.105 ms |
| Switch to full page, 95th percentile | 184.3 ms | 68.2 ms |
| Save reading position, median | 127.3 ms | 6.0 ms |
| Reading-position saves over 50 ms | 100 of 100 | 0 of 100 |
| Page inspection, median | 4.40 ms | 1.63 ms |

In both builds, 35 of 145 rapid switches took over 50 ms to show the sharp page. During those switches the interface can continue drawing previews. The new build had zero frames over 50 ms in the mixed test, down from five. A separate 15-PDF Metal test measured 87.2 MiB of idle page textures before and 58.1 MiB after. These texture counts exclude other process memory and come from one run per build.

All 24 metrics passed the existing regression checks in the [seven CPU pairs](performance/4.0.3-macos-arm64-342-cpu.json) and [five windowed pairs](performance/4.0.3-macos-arm64-342-windowed.json). Results depend on display refresh rate, system load and hardware.

The simulated two-hour sessions with 32, 50 and 64 tabs released every document source on close. The separate 200-document open/close test also released all 400 tracked textures. Poppler checks passed, and Apple PDFKit read the expected fields, comments and bookmarks in the signed and reviewed copies.

## Repeat the checks

Use separate build directories for the previous release and candidate, especially when their bundled PDF libraries differ. The comparison uses the same benchmark source on both builds and generated PDFs in temporary profiles.

```sh
cargo test --locked --release --bin ashina mixed_session_latency -- --ignored --nocapture --test-threads=1
cargo test --locked --release --test content page_inspection -- --include-ignored --nocapture --test-threads=1
cargo test --locked --release --bin ashina two_hours_of_ui_time repeated_tab_lifetime -- --ignored --nocapture --test-threads=1
cargo test --locked --release --test scan_workload -- --include-ignored --nocapture --test-threads=1
ASHINA_CHECK_POPPLER=1 cargo test --locked --release --test fidelity
```

The mixed session opens fifteen 40-page PDFs from disk, three with images larger than 10 MiB. It checks the active document, page and full-resolution texture in the draw list, then saves 20 positions with 1,024 history entries. A page can show a preview before the full-resolution measurement finishes. The separate [desktop benchmark](../benches/desktop_frames.rs) measures graphics completion.
