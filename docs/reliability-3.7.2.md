# Ashina 3.7.2 memory and responsiveness

## How to read Performance

Open **Home → Performance**. The first number comes from the operating system. On macOS it measures the process’s physical footprint. On Windows it measures the working set, which includes resident shared pages. Compare runs on the same operating system and display scale.

The list sorts open PDFs by estimated memory. **PDF & edits** includes the current source and retained undo and redo data. The editor counts shared PDF and image buffers once within each editing session. **Text** includes the search index, glyph locations, styles and matches. **Page cache** estimates the size of cached page and thumbnail pixels. It can include graphics memory that the operating system accounts for separately.

**Shared & other** is the difference between the process reading and the estimated PDF total. Some resources can be shared across tabs, and some allocations can be outside the working set. If the process reading is unavailable or smaller than the estimates, the remaining amount is shown as a dash. Closing a PDF may release a different amount.

The published 3.7.2 build sampled every two seconds while Performance was open. In the original local debug test, 100 samples across 15 synthetic 40-page documents had a 95th percentile collection time of 0.075 ms. The snapshot held about 1.7 KiB of counters, labels and paths, excluding allocator overhead and interface rendering. Longer filenames can increase that figure.

### Updated Performance view after 3.7.2

The window takes a reading on opening, every 15 seconds while open and when the open tab count changes. Switching views reuses the same reading. Sampling does not read PDF files again, regenerate images, save changes, wake sleeping tabs or send measurements anywhere.

The ring compares estimated PDF memory with the rest of the process. **Memory trend** keeps up to 21 time-stamped process readings from the last five minutes while the panel is open. Hover or drag over the graph to inspect a reading. Gaps indicate unavailable readings or long pauses. Closing Performance clears the history.

The stacked bars in **Open PDFs** use the largest document as the scale. The bars in **Shared & other** use the shared total as the scale. If that total is unavailable or smaller than the sum of the categories, the panel keeps the available numbers and omits the percentages.

Choose **Shared & other** to see the loaded interface and PDF font files, cached characters used to draw text, Home thumbnails and other images used by tools and previews. The image counts use texture dimensions and pixel sizes. They exclude current and previous page textures already counted in the PDF list. **Unattributed** is the remaining estimate, which may include window buffers, temporary work and memory retained for reuse. A busy font cache is skipped until the next refresh, with a dash for the unavailable amounts.

**Whole app** gives a second view of the same process. On Mac, live heap allocations measure data still allocated through the system allocator. Metal reports graphics allocations on the active device. Windows shows private and shareable parts of the working set when the system provides both. These readings can include PDF data and app caches, so adding them to the first set of numbers would double-count memory.

With the new readings and Metal enabled, the same 100-sample debug test measured 0.117 ms at the 95th percentile and 1,866 bytes of snapshot storage. This measures collection only. A separate test allocated an 8 MiB graphics buffer and confirmed that Metal reported the increase.

## Cache policy

- After eight seconds of inactivity, the reader drops offscreen page textures. It leaves visible pages at their original resolution and protects animated page turns, comparison and page organization.
- After twelve seconds out of view, a tab can sleep once indexing and pending rendering finish. Sleeping tabs keep at most one cached return page each. The most recently used pages get priority within a 64 MiB allowance, with room for one oversized page under the existing global 128 MiB budget. Opening Home takes all PDF views out of sight.
- The worker releases its interpreter cache after indexing. Sleeping releases the render cache and keeps the original bytes, file fingerprint, search index, reading position and edits. Search, undo, redo and saving still use the same data.
- Page rendering writes directly into the display buffer. The parity test compares every RGBA byte against the independent export path at 27%, 100%, 137% and 202% on normal and rotated, cropped pages containing text and a scan, before and after cache release.

## Native Mac measurements

An optimized Apple silicon test build was compared with 3.7.1 (d7fc174) on the same Mac. The tests used temporary profiles, synthetic documents and 1200 × 820 windows. Results depend on the display, graphics driver and other processes.

### Memory

The window test opens 15 searchable 40-page reports in succession. Twelve have a 1408 × 1408 grayscale scan, three have a 3456 × 3456 scan, and each report reuses its image on every page. It waits for indexing and full-resolution rendering, idles for 20 seconds, goes back to the previous tab, closes the documents and waits another 12 seconds. It samples between frames, so short-lived allocations can go undetected.

[Five alternating runs per build](performance/3.7.2-macos-arm64-300-memory.json) gave the following medians. This initial experiment used a one-frame graphics queue on Mac. The final build keeps the original Mac graphics setting. It samples from inside the window update, while graphics buffers may still be live. Some other build and test work ran concurrently, so timings are indicative.

| Phase | 3.7.1 | 3.7.2 | Change |
| --- | ---: | ---: | ---: |
| Home | 319.0 MiB | 281.0 MiB | −11.9% |
| Three reports | 508.3 MiB | 431.5 MiB | −15.1% |
| All 15 visited | 665.3 MiB | 592.2 MiB | −11.0% |
| Settled with 15 open | 659.9 MiB | 565.2 MiB | −14.4% |
| Cached page pixels at rest | 116.2 MiB | 87.2 MiB | −25.0% |
| Highest frame sample per run | 694.2 MiB | 620.4 MiB | −10.6% |
| After closing all 15 | 537.2 MiB | 461.5 MiB | −14.1% |

The highest single sample in the five candidate runs was 634.0 MiB. Cached pixels are part of the working data. They should not be added to the process reading. The driver and allocator can retain storage after tabs close.

Time to see the previously visited full-resolution page after the idle pause rose from 8.4 to 11.7 ms. Three of five pairs rose by more than 10%, triggering a review. The candidate ranged from 8.2 to 24.6 ms.

In a separate launch check with the initial graphics setting, the optimized Mac executable opened a fresh profile with zero, one or all 15 reports from disk. The reports totalled 58.3 MiB. Sampling from outside the process every quarter second showed 120.1 MiB on Home and 214.2 MiB with one PDF after 18 seconds. Opening all 15 at once reached 514.0 MiB and settled at 355.2 MiB after 30 seconds. This test only displayed the front tab. It does not exercise a full-resolution visit to every document. These samples describe one workload and cannot bound all PDFs.

### Final graphics setting

The extra delay on returning to a tab prompted five follow-up runs with the default Mac graphics queue. These runs used the same workload and display. They were separate from the initial alternating comparison. The median after settling was **574.1 MiB**, about 13% below the 3.7.1 median. Median time back to the previous page was **7.8 ms**. Ashina keeps the original Mac queue and the existing Windows setting.

Repeating the external sampling check with the final Mac executable gave **157.8 MiB** on Home, **221.0 MiB** with one PDF, and **360.7 MiB** after opening all 15 from disk at once (highest sample **519.8 MiB**). The 150 MiB Home goal remains a target. The workload with all 15 visited is a better estimate for active readers.

| Follow-up run | Loaded, MiB | Settled, MiB | Highest sample, MiB | Back to previous tab, ms |
| --- | ---: | ---: | ---: | ---: |
| 1 | 612.0 | 573.5 | 642.3 | 8.043 |
| 2 | 614.6 | 578.7 | 642.9 | 7.604 |
| 3 | 608.9 | 576.8 | 641.5 | 7.799 |
| 4 | 610.7 | 572.0 | 639.7 | 11.745 |
| 5 | 610.0 | 574.1 | 639.0 | 7.795 |

### Responsiveness

The initial one-frame experiment used [seven paired runs](performance/3.7.2-macos-arm64-300-windowed.json) with alternating execution order. Values are medians of per-run 95th percentiles in milliseconds. The graphics column measures completion of submitted work, which is distinct from physical input latency and display scan-out.

| Action | UI time, 3.7.1 → 3.7.2 | Frame interval | Graphics completion |
| --- | --- | --- | --- |
| Scroll | 0.474 → 0.479 | 8.865 → 8.884 | 16.110 → 15.745 |
| Switch tabs | 0.550 → 0.534 | 8.819 → 8.879 | 14.387 → 15.648 |
| Type | 1.139 → 1.150 | 9.767 → 9.023 | 14.780 → 14.306 |
| Drag | 0.898 → 0.927 | 8.778 → 8.796 | 13.516 → 14.545 |

All 12 metrics stayed within the 10% regression threshold. Graphics completion for switching and dragging rose 8.8% and 7.6% respectively. The final build reverted the queue change. A single final smoke test recorded 95th percentile frame intervals of 8.67 ms scrolling, 8.47 ms switching tabs, 8.56 ms typing and 8.44 ms dragging. The automated window uses a native title bar so scripted input filtering cannot disable window movement. The normal app keeps the 3.7.1 Mac drag path.

## Repeating the checks

On a logged-in desktop, run `cargo bench --locked --bench desktop_frames --no-run` for each revision. Copy each reported executable to a distinct path. Both executables must support the same workload. The 3.7.1 reference used a backport of the memory workload and the process counter only, retaining its own graphics configuration. Use new output paths for each run.

```sh
python3 -B scripts/performance.py BASE CANDIDATE memory.json --memory --pairs 5
python3 -B scripts/performance.py BASE CANDIDATE frames.json --windowed --pairs 7
cargo test --locked --test viewer_memory
cargo test --locked --bin ashina memory_
cargo test --locked --bin ashina home_performance_does_not_wake
cargo test --locked --bin ashina performance_refresh_cost -- --ignored --nocapture
cargo test --locked --bin ashina performance_metal_reads_live_allocations -- --ignored --nocapture
```

The comparison rejects incomplete runs and mismatched memory-test architectures, graphics backends and display scales. A median increase over 10% requires review. It fails the comparison if the increase also exceeds 10% in at least four out of five pairs. Hosted checks compile the windowed workload. Actual desktop measurements require a display.
