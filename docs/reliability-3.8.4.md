# Ashina 3.8.4 editing and reliability checks

## Text editing

Dragging a side handle changes the wrap width and preserves the font sizes. Only **Fit font** shrinks the text. It scales mixed sizes and baseline spacing together, stops at 4 pt, and leaves the draft untouched if it cannot find a fit. The next text box retains the previous size. No other block or page moves.

Likely overlaps are advisory. Ashina estimates line extents against the current page inspection, excluding the source text and page-sized backgrounds. Complex rotated content can trigger a warning even when the visible shapes miss each other. Text inside PDF Form XObjects and letters drawn as outlines can escape detection. Page-edge and character-width checks use the writer’s layout even before inspection finishes.

The desktop tests exercise pointer resizing, an attempted close during overflow, Fit font, Done, recovery, reopening and Undo. They compare the second page’s content with the original. Other checks cover mixed styles, stale inspections, blank table borders, unchanged rendered pixels after cache eviction and 50 successive saves on a signed review document.

## Performance

These measurements compare optimized 3.8.4 builds on the same Apple silicon Mac. The editing and navigation baseline predates word caching. The pointer test compares the builds immediately before and after deferring text copies until selection. These checks measure CPU work on generated PDFs. They exclude display latency and GPU presentation.

| Workload | Before | After |
| --- | ---: | ---: |
| Typing and backspace | 58 µs | 26 µs |
| Pointer movement over a dense page | 415.5 µs | 44 µs |
| Dragging a text block | 15 µs | 15 µs |
| Scrolling a loaded page | 105 µs | 103.5 µs |
| Switching tabs | 110.5 µs | 109 µs |

Each entry is the median of 20 paired runs of the 95th percentile over 200 events. Run order alternated after a warmup pair. The [editor benchmark](../src/desktop/edit_benchmark.rs) opens eight 120-page PDFs. The dense page simulates 2,000 text fragments at 400% zoom and checks the hovered fragment. Typing and pointer movement improved in all 20 pairs. Navigation uses a 1,000-page PDF and seven shorter documents. A separate 20-cycle close test released 320 textures and retained zero document sources after closing 160 tabs.

The [paragraph benchmark](../tests/rich_text_layout.rs) compares layout with and without cached measurements on every edit. A repeated 210-word paragraph alternates insertion and deletion while changing width. Over five runs of 200 edits, median p95 layout time fell from 2,164 µs to 32 µs. Repeated words favor caching. Each draft retains at most 512 short tokens across four font faces. Font fallback continues through the original shaping path.

Run the paragraph check with `cargo test --locked --release --test rich_text_layout -- --ignored --exact paragraph_edit_measurements --nocapture`. Run the desktop checks with `cargo test --locked --release --bin ashina desktop::content::edit_benchmark:: -- --ignored --nocapture --test-threads=1`. Set `ASHINA_TAB_CYCLES=20` for the longer close test.
