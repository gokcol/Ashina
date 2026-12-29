# Ashina 4.0.4 performance and reliability

## Reading and memory

During rapid tab changes, a page that fits its share of the cache can go straight to the final resolution. Larger pages still get a preview. The quiet interval before requesting sharp pixels has dropped from 64 to 32 ms. Only one speculative page can occupy the render queue, leaving space for the next visible page.

Quiet background tabs now share 16 MiB of page textures, down from 32 MiB. The most recently used return page can exceed that allowance to keep it sharp. This is a cache budget, not a cap on process memory. The active page, document source, undo history and unsaved edits stay available.

Text edit previews keep the original page transform and scene bounds. The renderer skips allocating output pixels beyond the right and bottom edges of a small preview. Tests compare the resulting pixels with full-page renders of text and an image at fractional zoom and at the edges of a page.

Reading history omits default values that previous versions can restore. A repeated checkpoint can skip writing only after checking the current history on disk under the existing lock.

## Saving and recovery

Save verifies the temporary file's identity as well as its contents before replacing the PDF. On Unix, the final check uses an advisory lock when the filesystem supports one. On Windows, the destination stays open with restricted sharing until immediately before replacement. Applications that ignore advisory locks or replace paths after the final check can still race a save.

Recovery distinguishes a write in progress from a completed snapshot. If Undo returns to a previously saved revision while a newer autosave finishes, Ashina queues a replacement for the revision still on screen. Failed writes keep the recovery warning and retry.

The save tests cover a second process, an external change, an exchanged temporary file and simulated storage and connection errors. To test an actual mounted folder, set `ASHINA_TEST_SAVE_ROOT` to an existing absolute directory and run the following command. It creates blank PDFs in its own temporary subdirectory. It tests the local filesystem view. Verification of remote synchronization requires a second client.

```sh
cargo test --locked --test file_save mounted_folder_save_reopen_and_conflict -- --ignored --nocapture
```

## PDF fidelity

Untouched annotation lists retain their references. An edit that needs to append to a damaged list fails safely. Adding several annotations to the same page no longer copies the growing list for each addition.

The [mixed document test](../tests/fidelity/mixed.rs) checks signed revisions with edited text, form values, embedded fonts and a four-color gradient. Each renderer compares its own before and after images. Only the edited regions may change. The [Mac workflow](../.github/workflows/check.yml) also opens these revisions in Apple PDFKit.

## Reproducing the desktop measurements

Use the same benchmark sources, separate optimized binaries and the same display scale for each version. The [comparison script](../scripts/performance.py) alternates the running order. The windowed test uses synthetic PDFs and temporary profiles. The menu workload adds 48 Read menu openings and dismissals to the existing typing, dragging, scrolling and switching sequences. It records delays over 50 ms separately from the 95th percentile.

```sh
cargo test --locked --release --bin ashina mixed_session_latency -- --ignored --nocapture --test-threads=1
cargo test --locked --release --bin ashina two_hours_of_ui_time repeated_tab_lifetime -- --ignored --nocapture --test-threads=1
cargo bench --locked --bench desktop_frames --no-run
python3 scripts/performance.py --windowed --menus --pairs 5 "$BASE_PROBE" "$CANDIDATE_PROBE" windowed.json
python3 scripts/performance.py --memory --pairs 5 "$BASE_PROBE" "$CANDIDATE_PROBE" memory.json
```

The mixed session measures when the sharp page appears in the draw list. The windowed test measures graphics completion. The tab lifetime tests advance simulated time and check that closing tabs releases their document sources and page textures.
