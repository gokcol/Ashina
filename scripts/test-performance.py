"""Unit checks for the paired benchmark runner. No timing or special hardware needed."""
import json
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
                self.assertEqual(baseline["summary"], perf.compare(baseline["samples"]))

    def test_parse_full_sample_only(self):
        output = ("indexed_ms=209\nviewport_10k_us=117\n"
                  "warm_scroll samples=200 p50_us=28 p95_us=86 max_us=119\n"
                  "switch_tab samples=200 p50_us=30 p95_us=64 max_us=170\n" + OK)
        self.assertEqual(perf.parse("desktop_navigation", output), dict(
            indexed_ms=209, viewport_10k_us=117, scroll_p95_us=86, switch_p95_us=64))
        for bad in (output.replace(OK, ""), output.replace("samples=200", "samples=20"),
                    output + output, output + "\nindexed_ms=123"):
            with self.assertRaises(ValueError):
                perf.parse("desktop_navigation", bad)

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
            self.assertEqual(perf.report(path, {}, {}, data), 1)
            with self.assertRaises(FileExistsError):
                perf.report(path, {}, {}, pairs([99] * 7))
            self.assertEqual(json.loads(path.read_text())["samples"], data)


if __name__ == "__main__":
    unittest.main()
