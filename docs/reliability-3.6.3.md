# Ashina 3.6.3 reliability checks

## Interactive forms

The [opt-in form tests](../tests/form_compatibility.rs) exercise seven public AcroForms with synthetic input. The 3.6.2 baseline rejected the date of birth on New York IT-201, the leading-zero ZIP in bug1889122 and a decimal-comma calculation in bug1918115. The candidate passed all seven cases. IT-201 has 214 fields. The number with supported scripted actions rose from 61 to 114 and the editable count rose from 137 to 190. Unsupported fields stay unavailable.

| Sample | What to check after saving |
| --- | --- |
| Australian invoice | Supplier and customer names retain German and Turkish letters. Quantity, rate and the manually entered total stay visible. |
| New York IT-2104 and IT-201 | Dates and amounts survive. Repeated number rules share parsed programs without sharing field values. |
| PDF.js issue17540 and issue18536 | Input 3 displays calculated values 0.900 and 0.333. Input 123 updates one result and keeps two zero products. |
| PDF.js bug1889122 and bug1918115 | ZIP 01234 keeps the first zero. A 7 percent rate produces raw values close to 21.196 and 323.996 and displays 21,20 and 324,00. |
| IRS W-9 and W-4 in English and Spanish, Form 1040 | Reject editing all five XFA forms explicitly. No filled output is written for those files. |

The four PDF.js documents exercise cases from the [PDF.js scripting tests](https://github.com/mozilla/pdf.js/blob/master/test/integration/scripting_spec.mjs). The [Acrobat JavaScript reference](https://opensource.adobe.com/dc-acrobat-sdk-docs/library/jsapiref/JS_API_AcroJS.html) and the [PDF.js field helpers](https://github.com/mozilla/pdf.js/blob/master/src/scripting_api/aform.js) provide compatibility references. Acrobat was unavailable for a direct comparison. For that check, use the same synthetic values in fresh copies, then compare field displays, exported raw values and the reopened files. Do not submit any form.

## Reproduction

Download the blank files below into one local directory. Check each digest because the publishers can replace PDFs at the same URLs. Keep the samples and generated PDFs outside version control. Run from the repository root with an empty output directory. The second command requires Python 3.10+, pypdf, Pillow and Poppler's pdftoppm and pdftotext.

```sh
export ASHINA_FORM_CORPUS=/path/to/blank-files
export ASHINA_FORM_OUTPUT="$(mktemp -d)"
cargo test --locked --release --test form_compatibility -- --ignored --test-threads=1 --nocapture
python3 scripts/check-form-corpus.py "$ASHINA_FORM_CORPUS" "$ASHINA_FORM_OUTPUT"
```

The [independent checker](../scripts/check-form-corpus.py) reads all seven outputs, verifies field names, untouched values, normal appearance streams and display text, then compares 144 dpi renderings with the originals. It allows one pixel around each expected field for antialiasing. It checks 10 pages and 20 widgets. The regular test suite also compares a calculated invoice to a literal reference at two zoom levels and checks saved multilingual edits after a metadata rewrite.

| File | SHA-256 |
| --- | --- |
| [regular-invoice.pdf](https://abninvoice.com.au/downloads/invoice-templates/regular-invoice.pdf) | `da027318aa64db2e5dedfde14517a4305879d7d5d07b86b2096382a788408f23` |
| [it2104_fill_in.pdf](https://www.tax.ny.gov/pdf/current_forms/it/it2104_fill_in.pdf) | `04eb718666ba50f87183daf1581489354a23ac55b7f66997a8b10913a70dbea7` |
| [it201_2025_fill_in.pdf](https://www.tax.ny.gov/pdf/2025/inc/it201_2025_fill_in.pdf) | `cfe63039ffa4374f5fff67b7d2b37c5bdb802211fac55c69386e8f15c20d3e08` |
| [issue17540.pdf](https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/issue17540.pdf) | `7c980aab81ae8f1001242a4cc914d92fae2c292d42118f92f5e97c9f6dcad3f9` |
| [issue18536.pdf](https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/issue18536.pdf) | `e54d8f847646e7dd995c6da2bd64396abe48135f9709a25499f13ae4dab117a5` |
| [bug1889122.pdf](https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/bug1889122.pdf) | `972c115d1797415e9f4adb94143c9e4119c0fe8139bf9677e6909d7dfad32faf` |
| [bug1918115.pdf](https://raw.githubusercontent.com/mozilla/pdf.js/master/test/pdfs/bug1918115.pdf) | `e1c5915c0b5eafb37c0139920c579ba6f7179c743d6a33725feb5a7da054d9ff` |
| [fw9.pdf](https://www.irs.gov/pub/irs-pdf/fw9.pdf) | `2d420cbb4123dcf1fb82595b2359cfbb5d81f00b9df9d359fcc7af361d093f53` |
| [fw9sp.pdf](https://www.irs.gov/pub/irs-pdf/fw9sp.pdf) | `ee086e2aa83fb662723b5e2641d9487162a7a9fdc153a84df7c88aa5e1ab9d6c` |
| [fw4.pdf](https://www.irs.gov/pub/irs-pdf/fw4.pdf) | `92444d8856ce55d9e25dca8b6d1420634fc68b11e1ab1f760916ea29ddd312b2` |
| [fw4sp.pdf](https://www.irs.gov/pub/irs-pdf/fw4sp.pdf) | `ecf4480b92488a14a5cee7b8083916ae0a786e0c8cef89c624cb6ff113914c6e` |
| [f1040.pdf](https://www.irs.gov/pub/irs-pdf/f1040.pdf) | `b9c7d6f6027374fdd5dc4688bd9c8b1098084fabe719910aa2607c8e897ee2ef` |

## Results on December 13, 2026

Both the 3.6.2 baseline (b5bc7ae) and the local 3.6.3 candidate used optimized Rust builds. These measurements describe the [test workloads](pdf-reliability.md#desktop-performance-and-failure-recovery). Editor timings measure CPU work and exclude native event delivery, GPU presentation and the VM display.

### Apple Silicon Mac

Five pairs of test processes alternated the order of the two builds. The table gives medians. The import benchmark uses the same 24 fields on the 214-field IT-201 and verifies the saved values. The resident memory figure is the maximum for the entire test process as reported by `/usr/bin/time -l`, including its three imports and reopen checks.

| Metric | 3.6.2 | 3.6.3 |
| --- | ---: | ---: |
| Import, 15 samples | 151.05 ms | 25.64 ms |
| Import process peak resident memory | 851.39 MiB | 28.11 MiB |
| 300-page automation, 25 samples | 30 ms | 30 ms |
| Automation process peak resident memory | 128.84 MiB | 129.91 MiB |
| Eight 120-page tabs ready | 23 ms | 24 ms |
| Editor process peak resident memory | 166.66 MiB | 166.50 MiB |
| Typing and backspace, median of five p95s | 40 µs | 40 µs |
| Dragging, median of five p95s | 13 µs | 13 µs |
| Commit | 6 ms | 6 ms |

The seven filled samples occupied 16,871,345 bytes before the shared-font change and 6,818,119 bytes afterward, both measured on 3.6.3. Poppler rendered all 10 pages identically before and after font sharing. The separate blank-versus-filled comparison found no changes outside the expected widgets. Substituting an unfilled ZIP form as a negative control triggered the expected failure.

### Windows 11 ARM in Parallels

The final run passed all 20 process invocations. Each architecture ran the 12 JavaScript integration tests, both opt-in corpus tests, and the automation and editor benchmarks for both builds. The x64 executable ran under emulation. Three imports on the candidate had median times of 187 ms on ARM64 and 156 ms on x64. Windows process memory was not measured.

| Median | ARM64 3.6.2 | ARM64 3.6.3 | x64 3.6.2 | x64 3.6.3 |
| --- | ---: | ---: | ---: | ---: |
| 300-page automation, five passes | 219 ms | 171 ms | 211 ms | 192 ms |
| Eight tabs ready, three passes | 124 ms | 111 ms | 180 ms | 204 ms |
| Typing and backspace, median of three p95s | 708 µs | 524 µs | 530 µs | 999 µs |
| Dragging, median of three p95s | 116 µs | 92 µs | 81 µs | 144 µs |
| Commit, three passes | 22 ms | 34 ms | 38 ms | 37 ms |

The host regression suite ran concurrently. Timing varied substantially, including x64 typing p95s of 330–1,202 µs for the baseline and 333–1,190 µs for the candidate. Treat the higher x64 medians and ARM64 commit time as items to recheck on an idle machine. The VM results establish functional coverage. They cannot establish native x64 performance.

### Regression and saved text checks

- The main suite passed 1,009 tests with 29 opt-in tests skipped by default. The Android and iPad Rust bridges each passed four tests. Formatting, Clippy with warnings denied and release note consistency checks passed.
- A separate 64-case property test run passed the multilingual suite. The [external text corpus](pdf-reliability.md#existing-pdf-text) passed 14 replacements and three partial edits, including Chinese, Japanese, Korean, Arabic, Hebrew and mixed-direction lines. Poppler showed visible changes on all 17 pages. Substituted fonts can still affect line widths.
- The save and reopen checks covered vertical Japanese, Arabic with combining marks, Hebrew and mixed Arabic, digits and Latin. Each changed page remained pixel-identical through a subsequent metadata rewrite. The 18-cycle image history stress test passed its memory budget, undo, redo and source release checks.
