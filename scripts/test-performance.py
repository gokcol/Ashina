"""Unit checks for the paired benchmark runner. No timing or special hardware needed."""
import json
import statistics
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

import performance as perf


OK = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"


def pairs(values):
    base = {field: 100 for case in perf.CASES.values() for field in case}
    return [{"base": base.copy(), "candidate": dict(base, drag_p95_us=value)}
            for value in values]


class BenchmarkTests(unittest.TestCase):
    def test_reader_medians_exclude_each_warmup(self):
        # Cross-reader captures use per-process warmups and a distinct format
        # from the paired desktop performance gates.
        folder = Path(__file__).resolve().parents[1] / "docs" / "performance" / "readers"
        for path in folder.glob("*-images.json"):
            data = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(set(data["workloads"]), {"text", "blank", "scan", "both", "shared120", "unique120"})
            for name, case in data["workloads"].items():
                with self.subTest(report=path.name, case=name):
                    self.assertEqual(case["matching_page_outputs"], 240)
                    self.assertEqual(len(case["runs"]), 4)
                    for reader in ("before", "after", "apple"):
                        runs = [r[reader] for r in case["runs"]]
                        expected = {"peak_rss_bytes": statistics.median(r["peak_rss_bytes"] for r in runs)}
                        for mode in (("pdfkit",) if reader == "apple" else ("display", "export")):
                            samples = [r["samples"][mode] for r in runs]
                            self.assertTrue(all(len(s) == 8 for s in samples))
                            expected[mode] = {
                                key: statistics.median(row[i] for series in samples for row in series[1:])
                                for i, key in enumerate(("first_us", "all_us"))
                            }
                        self.assertEqual(case["medians"][reader], expected)

    def test_stored_baselines_reproduce_their_verdicts(self):
        folder = Path(__file__).resolve().parents[1] / "docs" / "performance"
        paths = sorted(folder.glob("*.json"))
        originals = {folder / f"3.6.4-{platform}.json"
                     for platform in ("macos-arm64", "windows-arm64", "windows-x64")}
        self.assertTrue(originals.issubset(paths), originals.difference(paths))
        for path in paths:
            with self.subTest(baseline=path.name):
                baseline = json.loads(path.read_text(encoding="utf-8"))
                self.assertEqual(baseline["schema"], 1)
                if path in originals:
                    self.assertEqual(len(baseline["samples"]), 7)
                workload = baseline.get("workload", "cpu")
                if workload == perf.FRAME_WORKLOAD:
                    self.assertEqual(baseline["host"]["counts"], perf.FRAME_COUNTS)
                if workload == perf.MENU_WORKLOAD:
                    self.assertEqual(baseline["host"]["counts"], perf.MENU_COUNTS)
                self.assertEqual(baseline["summary"], perf.compare(baseline["samples"], workload=workload))

    def test_drawing_reports_require_both_timings(self):
        def compare(timings):
            samples = [dict(base=timings.copy(), candidate=timings.copy()) for _ in range(5)]
            return perf.compare(samples, workload=perf.DRAWING_WORKLOAD)

        self.assertEqual(set(compare({"selection_us": 300, "paint_paths_us": 150})), perf.DRAWING_FIELDS)
        for field in perf.DRAWING_FIELDS:
            with self.assertRaises(ValueError):
                compare({field: 150})

    def test_scan_pairs_skip_warmup_and_require_a_complete_correct_run(self):
        output = ("pages=1000 input_bytes=27830866 loaded_ms=42\nfirst_raster_ms=65\n"
                  "indexed=1000 rendered=40 closed_ms=800\n" + OK)
        programs = dict(base="old", candidate="new")
        with patch.object(perf.subprocess, "check_output", return_value=output) as run:
            samples = perf.scan_pairs(programs, 5)
            self.assertEqual([c.args[0][0] for c in run.call_args_list], ["new", "old", "old", "new"] * 3)
        self.assertEqual(len(samples), 5)
        self.assertEqual(perf.compare(samples, workload=perf.SCAN_WORKLOAD)["loaded_ms"]["base"], 42)
        for invalid in (output.replace("40 ", "39 "), output.replace("=65", "=25"),
                        output.replace(OK, ""), output + output):
            with patch.object(perf.subprocess, "check_output", return_value=invalid):
                with self.assertRaises(ValueError):
                    perf.scan_pairs(programs, 1)

    def test_native_memory_comparisons_require_complete_matching_runs(self):
        programs = dict(base="old", candidate="new")
        output = "backend=Metal arch=aarch64\nscale=2\n" + " ".join(
            f"{k}=2000" for k in perf.MEMORY_FIELDS)
        with patch.object(perf.subprocess, "check_output", return_value=output):
            host = {}
            data = perf.memory_pairs(programs, 5, host)
            self.assertEqual(host, dict(arch="aarch64", backend="Metal", scale=2))
            self.assertEqual(perf.compare(data, workload=perf.MEMORY_WORKLOAD)["idle_bytes"]["status"], "ok")
        for invalid in [output + " idle_bytes=2", output.replace("resume_us=", ""),
                        output.replace("scale=2", "scale=1"), output.replace("Metal", "Dx12"),
                        output.replace("idle_bytes=2000", "idle_bytes=3000"),
                        output.replace("home_bytes=2000", "home_bytes=0")]:
            with patch.object(perf.subprocess, "check_output", side_effect=[output, invalid]):
                with self.assertRaises(ValueError):
                    perf.memory_pairs(programs, 1, {})

    def test_window_series_rejects_missing_duplicate_and_invalid_frames(self):
        output = "".join(f"{k} n={n} p50=10 p95=22 p99=30 max=40 over_60hz_budget=0\n"
                         for k, n in perf.FRAME_COUNTS.items())
        self.assertEqual(perf.frame_p95(output), dict.fromkeys(perf.FRAME_COUNTS, 22))
        for invalid in (output + output, output.replace("n=63 ", "n=64 "),
                        output.replace("p95=22", "p95=5"), output.split("\n", 1)[1]):
            with self.assertRaises(ValueError):
                perf.frame_p95(invalid)

    def test_window_runs_alternate_the_same_workload(self):
        output = "".join(f"{k} n={n} p50=10 p95=22 p99=30 max=40\n"
                         for k, n in perf.FRAME_COUNTS.items())
        with patch.object(perf.subprocess, "check_output", return_value=output) as run:
            samples = perf.window_pairs(dict(base="old", candidate="new"), 2)
            self.assertEqual([c.args[0] for c in run.call_args_list], [
                [binary, "--scripted"] for binary in ("old", "new", "new", "old")])
            self.assertEqual(samples[0]["base"], samples[1]["candidate"])

    def test_menu_comparison_checks_architecture_counts_and_stalls(self):
        config = "arch=aarch64 requested_queue=Some(1)\nbackend=Dx12 device_type=Cpu\nsoftware_backdrop=true\n"
        output = config + "".join(
            f"{name} n={n} p50=10 p95=22 p99=51000 max=51000 over_60hz_budget=2 over_50ms=1\n"
            for name, n in perf.MENU_COUNTS.items())
        programs = dict(base="old", candidate="new")
        host = {}
        with patch.object(perf.subprocess, "check_output", return_value=output) as run:
            pairs = perf.window_pairs(programs, 5, menus=True, host=host)
            self.assertTrue(all(c.args[0][1:] == ["--scripted", "--menus"] for c in run.call_args_list))
            self.assertEqual(host["arch"], "aarch64")
            self.assertEqual(host["over_50ms"]["base"], [dict.fromkeys(perf.MENU_COUNTS, 1)] * 5)
            self.assertEqual(perf.compare(pairs, workload=perf.MENU_WORKLOAD)["menu_gpu_done_us"]["base"], 22)
        for invalid in (output.replace("n=48 ", "n=47 "), output.replace("aarch64", "x86_64"),
                        output.replace("Some(1)", "None"), output.replace("true", "false"),
                        output.replace("over_50ms=1", "over_50ms=0"),
                        output.replace("over_50ms=1", "over_50ms=3"),
                        output.replace("over_50ms=1", ""), output.replace(config, ""),
                        "\n".join(s for s in output.splitlines() if not s.startswith("menu_"))):
            with patch.object(perf.subprocess, "check_output", side_effect=[output, invalid]):
                with self.assertRaises(ValueError):
                    perf.window_pairs(programs, 1, menus=True)

    def test_windows_graphics_uses_one_probe_and_checks_its_configuration(self):
        samples = "".join(f"{k} n={n} p50=10 p95=22 p99=30 max=40\n"
                          for k, n in perf.FRAME_COUNTS.items())
        programs = dict(base="same.exe", candidate="same.exe")

        def output(cmd, **kwargs):
            queue = "None" if "--default-queue" in cmd else "Some(1)"
            clipped = str("--full-backdrop" not in cmd).lower()
            return (f"arch=aarch64 requested_queue={queue}\nbackend=Dx12 device_type=Cpu\n"
                    f"software_backdrop={clipped}\n{samples}")

        for mode in ("queue", "combined"):
            with patch.object(perf.subprocess, "check_output", side_effect=output) as run:
                host = {}
                perf.window_pairs(programs, 2, graphics=mode, host=host)
                self.assertEqual(host, dict(arch="aarch64", backend="Dx12", device_type="Cpu"))
                base = ["same.exe", "--scripted", "--default-queue", "--full-backdrop"]
                new = ["same.exe", "--scripted"] + (["--full-backdrop"] if mode == "queue" else [])
                self.assertEqual([c.args[0] for c in run.call_args_list], [base, new, new, base])
        before, after = output(base), output(new)
        for invalid in (samples, before, after.replace("Cpu", "DiscreteGpu"),
                        after.replace("aarch64", "x86_64"), after.replace("true", "false")):
            with patch.object(perf.subprocess, "check_output", side_effect=[before, invalid]):
                with self.assertRaises(ValueError):
                    perf.window_pairs(programs, 1, graphics="combined")

    def test_parse_full_sample_only(self):
        output = ("indexed_ms=209\nviewport_10k_us=117 batches=31\n"
                  "warm_scroll samples=1000 p50_us=28 p95_us=86 max_us=119\n"
                  "switch_tab samples=1000 p50_us=30 p95_us=64 max_us=170\n" + OK)
        self.assertEqual(perf.parse("desktop_navigation", output), dict(
            indexed_ms=209, viewport_10k_us=117, scroll_p95_us=86, switch_p95_us=64))
        for bad in (output.replace(OK, ""), output.replace("samples=1000", "samples=200"),
                    output.replace(" batches=31", ""), output.replace("batches=31", "batches=310"),
                    output + output, output + "\nindexed_ms=123"):
            with self.assertRaises(ValueError):
                perf.parse("desktop_navigation", bad)

    def test_cold_open_and_warm_edit_timings_are_distinct(self):
        output = ("documents=8 pages_per_doc=120 ready_ms=20\neditor_indexed_ms=71\n"
                  "type/backspace samples=1000 p50_us=15 p95_us=21 max_us=47\n"
                  "drag samples=1000 p50_us=9 p95_us=13 max_us=76\ncommit_ms=6\n" + OK)
        self.assertEqual(perf.parse("editor_responsiveness", output), dict(
            ready_ms=20, editor_indexed_ms=71, typing_p95_us=21, drag_p95_us=13, commit_ms=6))
        for bad in (output.replace("editor_indexed_ms=71", ""),
                    output.replace("indexed_ms=71", "indexed_ms=14"),
                    output.replace("drag samples=1000", "drag samples=200"),
                    output.replace("type/backspace samples=1000", "type/backspace samples=999")):
            with self.assertRaises(ValueError):
                perf.parse("editor_responsiveness", bad)

    def test_automation_uses_five_complete_runs(self):
        rows = [f"pages=300 input=4321 output=6789 elapsed_ms={v}\n"
                for v in (210, 300, 180, 195, 199)]
        self.assertEqual(perf.parse("large_automation_report", "".join(rows) + OK),
                         {"automation_ms": 199})
        with self.assertRaises(ValueError):
            perf.parse("large_automation_report", "".join(rows[:4]) + OK)

    def test_warmup_excluded_and_order_alternates(self):
        seen = []

        def fake(key, case):
            seen.append((key, case))
            return {case: len(seen)}

        with patch.object(perf, "measure", fake):
            samples = perf.run_pairs({"base": "A", "candidate": "B"}, 5)
        self.assertEqual(len(samples), 5)
        self.assertEqual([key for key, case in seen if case == "desktop_navigation"],
                         ["B", "A", "A", "B"] * 3)
        self.assertEqual(samples[0]["base"]["editor_responsiveness"], 7)

    def test_threshold_and_noisy_runs(self):
        for values, status in (([110] * 5, "ok"), ([999, 999, 100, 100, 100], "ok"),
                               ([111, 111, 111, 100, 100], "review"),
                               ([111, 111, 111, 111, 100], "regression")):
            self.assertEqual(perf.compare(pairs(values))["drag_p95_us"]["status"], status)
        for slow, verdict in ((11, "review"), (12, "regression")):
            data = pairs([111] * slow + [100] * (15 - slow))
            for pair in data:
                pair["candidate"]["editor_indexed_ms"] = pair["candidate"]["drag_p95_us"]
            summary = perf.compare(data)
            for metric in ("drag_p95_us", "editor_indexed_ms"):
                self.assertEqual(summary[metric]["status"], verdict)

    def test_bad_or_unpaired_samples_fail(self):
        incomplete = pairs([100] * 5)
        del incomplete[1]["candidate"]["ready_ms"]
        missing = pairs([100] * 5)
        del missing[-1]["base"]
        for data in [incomplete, missing, pairs([100] * 4), pairs([100] * 4 + [0])]:
            with self.assertRaises(ValueError):
                perf.compare(data)

    def test_regression_is_reported_and_existing_output_is_preserved(self):
        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(StringIO()):
            path = Path(tmp) / "result.json"
            data = pairs([120] * 7)
            legacy = pairs([120] * 7)
            for pair in legacy:
                for metrics in pair.values():
                    del metrics["editor_indexed_ms"]
            self.assertEqual(perf.compare(legacy)["drag_p95_us"]["status"], "regression")
            with self.assertRaises(ValueError):
                perf.report(path, {}, {}, legacy)
            self.assertEqual(perf.report(path, {}, {}, data), 1)
            with self.assertRaises(FileExistsError):
                perf.report(path, {}, {}, pairs([99] * 7))
            self.assertEqual(json.loads(path.read_text())["samples"], data)


if __name__ == "__main__":
    unittest.main()
