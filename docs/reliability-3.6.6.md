# Ashina 3.6.6 reliability checks

These measurements use synthetic PDFs and disposable profiles. No telemetry or benchmark code is added to the installed app.

## Desktop responsiveness

The [windowed probe](../benches/desktop_frames.rs) opens eight generated 120-page files in an eframe window. It exercises the desktop viewer and its wgpu renderer. The test build disables OS integrations such as the updater and the native recent-files menu. Changes specific to those integrations need separate testing.

```sh
cargo bench --locked --bench desktop_frames -- --scripted
cargo bench --locked --bench desktop_frames -- --manual
```

- The scripted run injects scroll, Ctrl+Tab, text and pointer events at the egui input boundary. It checks movement, the active tab, text after alternating insert and backspace, and a pending change after the drag. An incomplete run fails.
- The optional manual run accepts real events for 45 seconds. Use the sample documents to scroll, switch tabs with Ctrl+Tab, type in Edit and drag text. The probe prints only aggregate counts and timings. It skips intervals between human actions. Keep personal documents out of this temporary session.
- UI time ends when the desktop update returns. GPU time ends when the renderer's submitted work callback fires. It includes CPU and queue time and up to a polling interval under normal scheduling. The device is polled every millisecond. Neither timing includes OS input delivery or physical screen presentation.
- Intervals measure time between consecutive scripted input frames of the same type. The 16.67 ms reference is a 60 Hz budget. An overrun does not establish that a displayed frame was dropped.

For a paired run, build the same probe against both revisions with `cargo bench --locked --bench desktop_frames --no-run`. Keep the executable from each build under a distinct versioned name. Compare the two executables on an otherwise idle machine with `python3 scripts/performance.py --windowed path/to/base path/to/candidate results.json`. This alternates launch order and rejects incomplete samples. The normal CI job compiles the probe and keeps timing headless CPU workloads.

### Mac measurements

The [first comparison](performance/3.6.6-macos-arm64-287-frames-initial.json) preceded the text layout cache. The [repeat comparison](performance/3.6.6-macos-arm64-287-frames.json) below used the updated code. Each compares the working build with 3.6.5 on the same Apple silicon Mac. Each has seven pairs in alternating order, with 264 measured inputs per run. The table gives medians of the individual runs' 95th percentiles in milliseconds, with 3.6.5 first.

| Action | Inputs per run | UI | GPU completion | Frame interval |
| --- | ---: | ---: | ---: | ---: |
| Scroll | 64 | 0.316 → 0.279 | 11.569 → 11.452 | 9.734 → 9.765 |
| Tab switch | 72 | 0.265 → 0.259 | 13.801 → 14.974 | 9.919 → 9.733 |
| Type and erase | 64 | 0.901 → 0.828 | 11.612 → 11.592 | 9.890 → 9.749 |
| Drag | 64 | 0.728 → 0.729 | 11.666 → 12.026 | 9.901 → 9.850 |

Four of 1,820 candidate frame intervals exceeded 16.67 ms. Two were scroll intervals, one was typing and one was a tab switch. Tab switching had the largest increase in GPU completion time at 8.5%. It exceeded 10% in two of seven pairs. Drag completion was 3.1% higher in this set and 5.7% higher in the first. Neither set established a repeatable slowdown under the [existing rule](../scripts/performance.py) of a median increase above 10% and increases above 10% in at least 80% of pairs. Keep both workloads under observation.

The separate [21-pair CPU comparison](performance/3.6.6-macos-arm64-287.json) uses the previous release's existing test executables and the candidate with the same timed workloads. It excludes a warmup pair. All 12 metrics were below the regression threshold. Editor typing changed from 41 to 42 µs and dragging from 12 to 11 µs. Peak resident memory for each workload moved by less than 0.5%. Those differences are small.

### Windows measurements

The [initial Windows sample](performance/windows/3.6.6-parallels-287.json) showed typing at 91.5 ms on ARM64 and 92.2 ms on x64 at the graphics completion callback. The UI phase took 3.9 ms and 2.7 ms respectively. Windows showed energy saving during this initial check. Only compare times within each paired test below.

Both architectures ran on the same Windows 11 ARM virtual machine in Parallels. The ARM64 executable ran natively in the guest. Windows emulated the x64 executable. Both reported DX12 with a CPU adapter. The binaries were cross-compiled with Rust's Windows gnullvm targets. Results on a physical Windows GPU may differ.

Each experiment used five pairs per architecture, alternating the launch order AB, BA, AB, BA, AB with the same binary for both settings. Each run used a fresh test profile and a 1200 by 820 point window. A is the original 3.6.6 rendering path with wgpu's default presentation queue of two. B requests one queued frame, preserving vsync. The combined test also avoids drawing the background under opaque page textures on software adapters and clears the window to the canvas color directly. Placeholders retain white paper. The narrow strip under each page edge retains the paper and shadow.

To repeat on a Windows desktop with Python, build the windowed probe and use the executable path printed by Cargo. Run each command once per architecture with distinct output files.

```powershell
cargo bench --locked --bench desktop_frames --no-run
python scripts/performance.py --pairs 5 --windows-graphics queue .\desktop_frames.exe queue.json
python scripts/performance.py --pairs 5 --windows-graphics combined .\desktop_frames.exe combined.json
```

The control runs with `--scripted --default-queue --full-backdrop`. The queue-only case uses `--scripted --full-backdrop` and the combined case uses `--scripted`. The first paired run predates the backdrop change, so it used full backdrop rendering in both cases automatically. The comparison script checks the probe's architecture, graphics backend, device type and requested settings.

#### One queued frame

Both tables show the median of five run-level P95 values, in milliseconds. Each cell gives the control followed by the candidate. Negative changes mean less time.

| Windows binary | Action | Graphics completion | Change | Frame interval | Change |
| --- | --- | ---: | ---: | ---: | ---: |
| [ARM64](performance/3.6.6-windows-arm64-287-frames.json) | Type and erase | 149.6 → 107.3 | -28.3% | 58.0 → 57.9 | -0.1% |
| [ARM64](performance/3.6.6-windows-arm64-287-frames.json) | Drag text | 149.1 → 107.6 | -27.8% | 57.8 → 58.1 | +0.5% |
| [ARM64](performance/3.6.6-windows-arm64-287-frames.json) | Scroll | 233.0 → 174.5 | -25.1% | 83.9 → 91.7 | +9.3% |
| [ARM64](performance/3.6.6-windows-arm64-287-frames.json) | Switch tabs | 225.0 → 163.0 | -27.6% | 84.4 → 90.5 | +7.2% |
| [x64](performance/3.6.6-windows-x64-287-frames.json) | Type and erase | 149.6 → 107.8 | -27.9% | 58.1 → 58.3 | +0.4% |
| [x64](performance/3.6.6-windows-x64-287-frames.json) | Drag text | 157.2 → 107.6 | -31.6% | 58.2 → 58.2 | +0.1% |
| [x64](performance/3.6.6-windows-x64-287-frames.json) | Scroll | 257.3 → 180.3 | -29.9% | 91.8 → 92.4 | +0.7% |
| [x64](performance/3.6.6-windows-x64-287-frames.json) | Switch tabs | 249.8 → 173.0 | -30.8% | 99.1 → 92.3 | -6.9% |

The shorter queue reduced graphics completion time in both architectures. It did little for frame pacing during typing and dragging. The ARM64 scroll and tab intervals rose by 9.3% and 7.2%. The ARM64 UI phase for scroll and typing rose by 0.17 and 0.21 ms. Both UI metrics triggered review, below the repeatability threshold for a regression.

#### One queued frame and less background painting

| Windows binary | Action | Graphics completion | Change | Frame interval | Change |
| --- | --- | ---: | ---: | ---: | ---: |
| [ARM64](performance/3.6.6-windows-arm64-287-graphics.json) | Type and erase | 174.1 → 74.5 | -57.2% | 58.9 → 40.9 | -30.6% |
| [ARM64](performance/3.6.6-windows-arm64-287-graphics.json) | Drag text | 167.1 → 66.6 | -60.2% | 59.0 → 34.2 | -42.1% |
| [ARM64](performance/3.6.6-windows-arm64-287-graphics.json) | Scroll | 283.4 → 82.5 | -70.9% | 100.6 → 41.9 | -58.3% |
| [ARM64](performance/3.6.6-windows-arm64-287-graphics.json) | Switch tabs | 276.0 → 148.6 | -46.2% | 100.5 → 76.8 | -23.6% |
| [x64](performance/3.6.6-windows-x64-287-graphics.json) | Type and erase | 182.9 → 77.6 | -57.6% | 66.0 → 42.2 | -36.1% |
| [x64](performance/3.6.6-windows-x64-287-graphics.json) | Drag text | 174.4 → 66.5 | -61.9% | 59.2 → 33.9 | -42.6% |
| [x64](performance/3.6.6-windows-x64-287-graphics.json) | Scroll | 299.3 → 82.9 | -72.3% | 108.1 → 42.2 | -61.0% |
| [x64](performance/3.6.6-windows-x64-287-graphics.json) | Switch tabs | 304.2 → 160.6 | -47.2% | 110.1 → 83.2 | -24.4% |

Graphics completion and frame intervals improved for all four actions in every pair on both architectures. The combined test covered 5,280 inputs, with another 5,280 in the queue-only test. All candidate P95 intervals still exceeded the 16.67 ms budget. The results support the change for responsiveness in this VM. They do not demonstrate sustained 60 Hz rendering.

**Remaining regression.** On ARM64 the UI stage of tab switching rose from 1.187 to 2.060 ms. All five pairs exceeded the 10% threshold. The comparison tool reports a regression for this metric and returns a nonzero status even though the corresponding completion time fell from 276 to 149 ms. The typing UI stage rose from 2.634 to 3.451 ms, with two of five pairs over 10% (review). Neither flag appeared on x64. Keep the original thresholds and profile the ARM64 UI stage separately from graphics completion in the next pass.

The backdrop test checks visible paper and shadow at page edges, clipping at viewport edges, a missing texture, fading and very small pages. The focused desktop run passed 37 tests. Production binaries were type-checked for both Windows targets. The scripted runs used the windowed probe. No Store package or physical Windows PC was tested.

## Save and recovery

[File save tests](../src/file_save.rs) simulate a successful short write, a disk error, concurrent saves and process exit midway through staging. The interruption test reopens a committed recovery snapshot in the parent and checks the original bytes before retrying. The final length check cannot detect same-length corruption. A third-party writer can still race the last filesystem check and replacement.

The file worker computes a fingerprint while reading. The [password prompt test](../tests/viewer.rs) changes the file before unlocking and checks the stale fingerprint cannot replace it. An ordinary Save with a missing fingerprint now fails safely. [Desktop save tests](../src/desktop/save.rs) also perform three consecutive edits to a signed document. After each save they verify the original signed prefix, the signature and digest, and all expected annotations.

## PDF fidelity

[The recovery fixture](../tests/fidelity.rs) alternates ten text replacements with real writes and reopens. It compares original objects, encoded streams and form behavior on every cycle, checks object count for each repeated text state, and compares the first and final reviewed copies in Poppler. The source file must stay byte-identical.

The default macOS suite passed 1,036 tests and skipped 33 opt-in cases, counting the recovery subprocess once. The initial restricted environment blocked Vision and access to system certificates. The entire suite passed with access to those local services. Additional runs included 27 reliability tests with external checks enabled, four host tests for each of the Android and iPad bridges, and 16 desktop reliability and multilingual tests with an increased property test case limit. No mobile devices were used.

## Scans and long sessions

[Scan workloads](../tests/scan_workload.rs) use 1,000 distinct monochrome pages and 16 full-page color JPEGs. Each page encodes its own index. The test samples the rendered pixels at multiple scales and checks all page indexes and source release. A separate [tab test](../src/desktop/edit_benchmark.rs) handles 125 sets of eight files. Each gets a page texture, a thumbnail, an edit and an undo/redo cycle. All 1,000 sources were released. All 2,000 textures left the egui manager and appeared in its release queue. This checks allocation ownership rather than physical GPU memory consumption.

```sh
ASHINA_CHECK_POPPLER=1 cargo test --locked --test fidelity --test reliability
cargo test --locked --release --test scan_workload -- --include-ignored --test-threads=1 --nocapture
ASHINA_TAB_CYCLES=125 cargo test --locked --release --bin ashina repeated_tab_lifetime -- --ignored --nocapture
cargo run --locked --release --example history_memory_stress -- --cycles 18 --hold-seconds 0
python3 -B scripts/test-performance.py
```
