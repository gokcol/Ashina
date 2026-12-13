# Ashina 3.6.4 reliability and performance

This maintenance build keeps the existing tools and workflows. It targets pauses during desktop editing and navigation, large-document work, save and recovery failures, multilingual edits and memory retention in long sessions.

## Performance baseline

The [benchmark runner](../scripts/performance.py) compares two optimized builds on the same machine. The [GitHub workflow](../.github/workflows/performance.yml) uses the previous release tag from the shared changelog. It runs on main when the changelog, viewer worker or benchmark files change, or on manual dispatch. It checks the native Rust host on macOS ARM64, Windows ARM64 and Windows x64. Each runner uploads its own JSON with toolchain, source revisions, measurements and verdicts. Store the reviewed JSON with each release in [performance](performance/) for long-term comparisons.

Use the change within each pair of builds to judge regressions. Absolute times on different machines, toolchains or VM configurations are not interchangeable. The paired runs use these rules.

1. Build each checkout with the same test sources. Run the 200-document lifetime check on the candidate. Reject missing, incomplete, failed or zero-resolution measurements.
2. Discard one warm-up pair. Alternate the order of the two builds for seven measured pairs, with a new process and private app profile per workload.
3. Compare medians. For typing, dragging, scrolling and tab switching each sample is the 95th percentile of 200 events. Each automation sample is the median of five runs. The JSON retains all seven pairs.
4. Flag a median increase over 10% for review. Fail the comparison if at least 80% of the pairs also exceed 10% for that metric. Inspect the raw samples and repeat noisy results on an idle host before drawing conclusions. An Actions failure is a signal to investigate. It does not automatically block publishing.

### Workloads and limits

- The editor test opens eight 120-page documents. It inserts and deletes text, drags it, commits the edit and verifies the resulting session text and position. The commit measurement ends when the in-memory edit finishes. It excludes writing a PDF to disk.
- The navigation test creates one 1,000-page report with a shared 2,048 × 2,048 grayscale image and seven 12-page documents. Readiness includes fixture generation, background indexing and waiting for requested rasters while polling the UI every two milliseconds. It checks the last page, looks up 10,000 viewports and times warm scrolling and tab switching. The repeated image keeps file size manageable. A scan with 1,000 unique images may behave differently.
- The UI tests include egui processing and tessellation. They exclude the physical input device, native menu delivery, GPU presentation and display refresh. They do not measure end-to-end latency. The tab and scroll tests use in-memory documents and do not measure shared-drive latency.
- The automation test numbers, watermarks, updates metadata and rotates pages in a 300-page report. It also verifies the shared scan, page count and resulting content.
- The runner records peak resident bytes on macOS and samples the peak process working set on Windows. The local Parallels launcher measures timings only. Memory comparisons should use matching operating systems.

### Measured results

Local paired comparisons use Rust 1.93.1 and synthetic documents. Times are medians for 3.6.3 → 3.6.4 build 283. Lower values are faster.

| Measurement | Mac ARM64 | Windows ARM64 | Windows x64 (emulated) |
| --- | ---: | ---: | ---: |
| Eight tabs ready | 25 → 25 ms | 63 → 67 ms | 113 → 127 ms |
| Typing p95 | 36 → 37 µs | 220 → 281 µs | 478 → 496 µs |
| Dragging p95 | 10 → 11 µs | 24 → 28 µs | 47 → 62 µs |
| Commit text | 6 → 6 ms | 19 → 19 ms | 41 → 39 ms |
| Index and render | 1,662 → 87 ms | 1,482 → 103 ms | 3,393 → 138 ms |
| 10,000 viewport lookups | 13,511 → 231 µs | 7,068 → 576 µs | 8,865 → 297 µs |
| Warm scroll p95 | 155 → 117 µs | 257 → 192 µs | 471 → 651 µs |
| Switch tabs p95 | 114 → 100 µs | 244 → 192 µs | 448 → 644 µs |
| Automation | 28 → 28 ms | 161 → 161 ms | 212 → 208 ms |

[Mac ARM64 samples](performance/3.6.4-macos-arm64.json) include memory readings. Peak resident memory medians changed by less than 2% in each workload.

### Windows investigation

The initial Windows 11 run used Parallels on Apple Silicon, with [native ARM64](performance/3.6.4-windows-arm64-initial.json) and [emulated x64](performance/3.6.4-windows-x64-initial.json) test binaries cross-compiled with the GNU LLVM targets. The emulated run exercises compatibility. Native x64 timing requires a separate x64 host. All 106 process invocations succeeded, including the functional tests for each architecture and one warm-up pair per workload.

In this first run, indexing and raster readiness fell from 1,604 to 125 ms on ARM64 and 3,591 to 159 ms under x64 emulation. ARM64 typing p95 fell from 497 to 437 µs and dragging from 77 to 41 µs. The x64 medians stayed at 325 and 40 µs respectively.

Three results needed review. ARM64 commit time rose from 33 to 41 ms, with three of seven pairs more than 10% slower. Tab switching rose from 306 to 383 µs on ARM64 and 509 to 610 µs on emulated x64, with four of seven pairs over the threshold on each. These measurements preceded a further change that reuses native menu entries when only the active tab changes. The table above uses the final builds for all three platforms.

### Second Windows VM check

The second Windows run completed all 106 invocations with zero failures. Both architectures passed the viewer, save, recovery, Unicode and 200-document lifetime checks. The performance comparison flagged six medians for review. None exceeded 10% in six of the seven pairs, the threshold for a repeatable slowdown.

- [Native ARM64 samples](performance/3.6.4-windows-arm64.json) show improved warm scrolling and tab switching. Text commit times were equal. Typing p95 increased by 61 µs and drag p95 by 4 µs. Three typing pairs and four dragging pairs exceeded the threshold. The first run moved in the opposite direction, so these results need additional measurement. The editor test starts as soon as sessions are available, while the indexer can still be working.
- [Emulated x64 samples](performance/3.6.4-windows-x64.json) show higher medians for opening the eight tabs, dragging, scrolling and switching tabs. The respective counts above 10% were three, three, one and two pairs. For example, scrolling was faster in six runs even though the median rose. Keep these flags open for the native x64 workflow.
- These tests use independent input profiles and identical workloads. They do not verify native x64 hardware, the packaging toolchain or the time a user waits for the screen to refresh.

### Native Windows follow-up

The [first native comparison](https://github.com/gokcol/Ashina/actions/runs/49136139701) flagged the time to open eight documents in build 283. The median rose from 87 to 97 ms on Windows x64 and from 49 to 57 ms on Windows ARM64. Both exceeded the 10% threshold in six of seven pairs. Index and render time fell by over 91% on each host.

Build 284 reuses the PDF parsed for the password check when the source is unchanged. Repaired PDFs and custom viewing copies still use the replacement bytes. Sending the first two pages separately lets the bounded queue hold back bulk indexing until the UI has received the document. The comparison workload and thresholds are unchanged.

In the [local Mac retest](performance/3.6.4-macos-arm64-284.json), eight-tab readiness went from 27 ms in 3.6.3 to 25 ms in build 284. Index and render time fell from 1,350 to 77 ms. All 12 measurements passed across seven pairs.

The [build 284 ARM64 run](https://github.com/gokcol/Ashina/actions/runs/49141314648/job/151166676577) still took 59 ms for eight documents compared with 51 ms in 3.6.3. All seven pairs were slower, including five over 10%. Build 285 limits indexing to batches of two pages until a document receives a render request, then allows up to 24 pages per batch. Tabs start a search thread only after a nonempty query survives the input delay. Clearing the query releases the worker. The tests check that unseen tabs finish indexing and that searching one tab leaves the others idle.

### Release results for build 285

The [final comparison](https://github.com/gokcol/Ashina/actions/runs/49144863863) tested [build 285](https://github.com/gokcol/Ashina/commit/a69f5a4a5c63ab8ecc5ff3363693814fe5d57717) against 3.6.3 on each native runner. The table shows medians over seven pairs. The platform links include all samples.

| Measurement | [Windows x64](performance/3.6.4-windows-x64-285.json) | [Windows ARM64](performance/3.6.4-windows-arm64-285.json) | [Mac ARM64](performance/3.6.4-macos-arm64-285.json) |
| --- | ---: | ---: | ---: |
| Eight tabs ready | 56 → 55 ms | 50 → 47 ms | 95 → 78 ms |
| Index and render | 1,284 → 106 ms | 1,279 → 103 ms | 7,599 → 413 ms |
| Commit text | 16 → 17 ms | 12 → 12 ms | 24 → 29 ms |

The eight-tab slowdown seen in earlier builds did not recur. All 12 measurements passed on both Windows runners. On Mac, committing text in memory took more than 10% longer in four of seven pairs. This remains a review item, below the six-pair threshold for a repeatable regression. The other 11 Mac measurements passed.

### Reproduce locally

Use two separate checkouts. Give the previous release the same versions of `src/desktop/edit_benchmark.rs`, `tests/support/load_pdf.rs` and `tests/automation_load.rs` as the current checkout. The workflow does this in a disposable checkout. The runner refuses mismatched harnesses or an existing output path.

```sh
python3 -B scripts/test-performance.py
python3 -B scripts/performance.py /path/to/previous /path/to/current results.json
```

Run on an idle machine with a consistent power setting. Keep test PDFs and local profiles outside version control. See [individual commands](pdf-reliability.md#desktop-performance-and-failure-recovery) for troubleshooting.

## Correctness checks

- The macOS test run for build 285 passed 1,020 tests with 31 opt-in tests skipped in the default run. Both mobile Rust bridges passed four host tests each. The iPad app and test interface compiled against the simulator SDK. Formatter, Clippy with warnings denied, release-note checks and seven performance-runner tests passed. The [release checks](https://github.com/gokcol/Ashina/actions/runs/49144863679) passed on macOS, Windows x64, Windows ARM64 and Android.
- The save tests inject storage-full, zero-write and interrupted errors after partial temporary writes. They also exercise concurrent writers, changes during staging, rejected replacements, protected and signed saves and a killed recovery process. Reading and removing a listed recovery entry recheck its header. Restoration also verifies the payload checksum. The final replacement check serializes writers within one process. A different program can still write between that check and the filesystem rename.
- All seven [public interactive forms](reliability-3.6.3.md#reproduction) passed. Independent pypdf and Poppler checks covered 20 widgets on ten pages, with no changed pixels outside the allowed field areas.
- The multilingual suite passed with 64 property cases configured. All 14 whole-line replacements and three partial edits changed the expected page and matched the earlier 3.6.3 Poppler reference renderings at a 1,100-pixel maximum dimension. Narrow-box tests cover oversized words and combining marks. A 4,000-span test verifies style boundaries after multibyte edits. CJK coverage depends on installed fonts.
- The lifetime check closed 25 groups of eight documents after editing, undo and redo. All tracked PDF source buffers were released. The separate 18-cycle image stress test stayed within the history budget and released the source after closing. These checks cover specific allocations and lifetimes. Other process allocations can still grow.
