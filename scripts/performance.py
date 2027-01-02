"""Run paired release benchmarks on one machine. Never opens user documents."""
import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# Match whole samples, including the test harness success line. Never report
# timings from a failing assertion, a filtered-out test or a partial run.
CASES = {
    "editor_responsiveness": {
        "ready_ms": r"documents=8 pages_per_doc=120 ready_ms=(\d+)",
        "editor_indexed_ms": r"editor_indexed_ms=(\d+)",
        "typing_p95_us": r"type/backspace samples=1000 p50_us=\d+ p95_us=(\d+)",
        "drag_p95_us": r"drag samples=1000 p50_us=\d+ p95_us=(\d+)",
        "commit_ms": r"commit_ms=(\d+)",
    },
    "desktop_navigation": {
        "indexed_ms": r"indexed_ms=(\d+)",
        "viewport_10k_us": r"viewport_10k_us=(\d+) batches=31\b",
        "scroll_p95_us": r"warm_scroll samples=1000 p50_us=\d+ p95_us=(\d+)",
        "switch_p95_us": r"switch_tab samples=1000 p50_us=\d+ p95_us=(\d+)",
    },
    "large_automation_report": {"automation_ms": r"pages=300 .*?elapsed_ms=(\d+)"},
}


def check_result(case, output):
    if output.count("test result: ok. 1 passed; 0 failed;") != 1:
        raise ValueError(f"{case} did not pass exactly once\n{output[-900:]}")


def parse(case, output):
    check_result(case, output)
    metrics = {}
    for name, regex in CASES[case].items():
        values = [int(v) for v in re.findall(regex, output)]
        if len(values) != (5 if name == "automation_ms" else 1):
            raise ValueError(f"Missing or unexpected samples for {name}")
        metrics[name] = statistics.median(values)
    if case == "editor_responsiveness" and metrics["editor_indexed_ms"] < metrics["ready_ms"]:
        raise ValueError("Editor indexing completed before the sessions were ready")
    return metrics


def build(root, dest):
    # Both trees use the same workload. Refuse to edit the developer's checkout.
    dest.mkdir()
    output = subprocess.check_output([
        "cargo", "test", "--locked", "--release", "--no-run", "--bin", "ashina",
        "--test", "automation_load", "--message-format=json-render-diagnostics"
    ], cwd=root, text=True, encoding="utf-8")
    for obj in map(json.loads, output.splitlines()):
        if obj.get("executable") and obj["profile"]["test"]:
            name = obj["target"]["name"]
            if name in ("ashina", "automation_load"):
                shutil.copy2(obj["executable"], dest / (name + Path(obj["executable"]).suffix))


def windows_measure(child, timeout):
    # Query while the process is alive. The working set can be gone after wait.
    import ctypes as c
    from ctypes import wintypes

    class MemoryCounters(c.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("page_faults", wintypes.DWORD),
                    ("peak_working_set", c.c_size_t), ("other", c.c_size_t * 7)]

    query = c.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
    query.argtypes = (wintypes.HANDLE, c.POINTER(MemoryCounters), wintypes.DWORD)
    query.restype = wintypes.BOOL
    handle = wintypes.HANDLE(int(child._handle))
    counters = MemoryCounters()
    counters.cb = c.sizeof(counters)
    deadline = time.monotonic() + timeout
    peak = 0
    while True:
        if query(handle, c.byref(counters), counters.cb):
            peak = max(peak, counters.peak_working_set)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(child.args, timeout)
        try:
            output, _ = child.communicate(timeout=min(0.01, remaining))
            if not peak:
                raise RuntimeError("No Windows memory sample was available")
            return output, peak
        except subprocess.TimeoutExpired:
            continue


def measure(folder, case):
    exe = "automation_load" if case == "large_automation_report" else "ashina"
    program = folder / (exe + (".exe" if os.name == "nt" else ""))
    with tempfile.TemporaryDirectory() as profile:
        cmd = [str(program), case, "--ignored", "--test-threads=1", "--nocapture"]
        if sys.platform == "darwin":
            cmd = ["/usr/bin/time", "-l", *cmd]
        with subprocess.Popen(cmd, cwd=profile, env=dict(os.environ, MYPDF_DATA_DIR=profile),
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, encoding="utf-8", errors="replace") as child:
            try:
                if os.name == "nt":
                    output, peak = windows_measure(child, 180)
                else:
                    output, _ = child.communicate(timeout=180)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
                raise
            if child.returncode:
                raise RuntimeError(output[-1500:])
            if case == "repeated_tab_lifetime":
                check_result(case, output)
                return {}
            values = parse(case, output)
            if sys.platform == "darwin":
                values[case + "_rss_bytes"] = int(re.search(r"(\d+)\s+maximum resident set size", output)[1])
            elif os.name == "nt":
                values[case + "_rss_bytes"] = peak
            return values


def run_pairs(folders, count):
    pairs = []
    for i in range(count + 1):
        pair = {"base": {}, "candidate": {}}
        order = ("base", "candidate") if i % 2 else ("candidate", "base")
        for case in CASES:
            for key in order:
                pair[key].update(measure(folders[key], case))
        if i:  # dedicated unreported warmup pair
            pairs.append(pair)
    return pairs


FRAME_COUNTS = {
    f"{action}_{stage}_us": count - int(stage == "interval")
    for action, count in (("scroll", 64), ("tabs", 72), ("typing", 64), ("drag", 64))
    for stage in ("ui", "gpu_done", "interval")
}
MENU_COUNTS = dict(FRAME_COUNTS, menu_ui_us=48, menu_gpu_done_us=48)


def frame_p95(output, *, menus=False, stalls=None):
    """Accept only complete scripted window runs, never a partial or manual trace."""
    counts = MENU_COUNTS if menus else FRAME_COUNTS
    result = {}
    slow = {}
    for line in output.splitlines():
        if not re.match(r"^\w+_us n=", line):
            continue
        name, *raw = line.split()
        if name in result or name not in counts:
            raise ValueError(f"Unexpected frame series {name}")
        row = {k: int(v) for k, v in (item.split("=") for item in raw)}
        if (len(row) != len(raw) or row.get("n") != counts[name] or
                not {"p50", "p95", "p99", "max"} <= row.keys() or
                not 0 < row["p50"] <= row["p95"] <= row["p99"] <= row["max"] or
                not 0 <= row.get("over_60hz_budget", 0) <= row["n"]):
            raise ValueError(f"Inconsistent samples for {name}")
        if menus:
            total = row.get("over_50ms", -1)
            if (not 0 <= total <= row.get("over_60hz_budget", -1) or
                    (row["max"] > 50_000) != (total > 0)):
                raise ValueError(f"Inconsistent stall count for {name}")
            slow[name] = total
        result[name] = row["p95"]
    if result.keys() != counts.keys():
        raise ValueError("Incomplete window benchmark")
    if stalls is not None:
        stalls.update(slow)
    return result


DRAWING_WORKLOAD = "dense_fill_interaction_cost"
DRAWING_FIELDS = {"selection_us", "paint_paths_us"}
SCAN_WORKLOAD = "thousand_distinct_scans"
FRAME_WORKLOAD = "desktop_frames_p95"
MENU_WORKLOAD = "desktop_frames_with_menus_p95"
MEMORY_WORKLOAD = "desktop_memory_15_documents"
MEMORY_FIELDS = {"home_bytes", "three_bytes", "loaded_bytes", "idle_bytes",
                 "closed_bytes", "sampled_high_bytes", "raster_bytes", "resume_us"}
SCAN_FIELDS = {"loaded_ms", "first_raster_ms", "closed_ms"}


def scan_pairs(programs, count):
    pairs = []
    for i in range(count + 1):
        pair = {}
        for key in (("base", "candidate") if i % 2 else ("candidate", "base")):
            output = subprocess.check_output(
                [str(programs[key]), SCAN_WORKLOAD, "--ignored", "--nocapture"],
                text=True, timeout=180)
            check_result(SCAN_WORKLOAD, output)
            values = re.findall(
                r"pages=1000 input_bytes=\d+ loaded_ms=(\d+)\s+first_raster_ms=(\d+)"
                r"\s+indexed=1000 rendered=40 closed_ms=(\d+)", output)
            if len(values) != 1:
                raise ValueError("Incomplete or duplicate scan benchmark")
            loaded, first, closed = map(int, values[0])
            if not 0 < loaded <= first <= closed:
                raise ValueError("Invalid scan timings")
            pair[key] = dict(loaded_ms=loaded, first_raster_ms=first, closed_ms=closed)
        if i:  # Discard the warmup pair.
            pairs.append(pair)
    return pairs


def compare(pairs, *, workload="cpu"):
    if len(pairs) < 5 or any(set(pair) != {"base", "candidate"} for pair in pairs):
        raise ValueError("Need at least five complete pairs")
    fields = pairs[0]["base"].keys()
    if workload == FRAME_WORKLOAD:
        expected = FRAME_COUNTS.keys()
    elif workload == MENU_WORKLOAD:
        expected = MENU_COUNTS.keys()
    elif workload == MEMORY_WORKLOAD:
        expected = MEMORY_FIELDS
    elif workload == DRAWING_WORKLOAD:
        expected = DRAWING_FIELDS
    elif workload == SCAN_WORKLOAD:
        expected = SCAN_FIELDS
    elif workload == "cpu":
        expected = {key for group in CASES.values() for key in group}
        # Historical JSON predates the separate editor indexing timer.
        # parse() requires it on every new run. Compare all fields present.
        expected.discard("editor_indexed_ms")
    else:
        raise ValueError(f"Unknown workload {workload}")
    if not expected <= fields or any(d.keys() != fields for pair in pairs for d in pair.values()):
        raise ValueError("Unmatched metrics")
    summary = {}
    for key in sorted(fields):
        old = [p["base"][key] for p in pairs]
        new = [p["candidate"][key] for p in pairs]
        a, b = statistics.median(old), statistics.median(new)
        if min(old + new) <= 0:
            raise ValueError(f"Insufficient timer resolution for {key}")
        # Flag all >10% shifts. Separate repeatable shifts from noisy medians.
        count = sum(y * 10 > x * 11 for x, y in zip(old, new))
        status = "ok"
        if b * 10 > a * 11:
            status = "regression" if count * 5 >= len(pairs) * 4 else "review"
        summary[key] = dict(base=a, candidate=b, change_pct=round((b/a-1)*100, 2),
                            slower_pairs=count, status=status)
    return summary


def report(output, host, revisions, pairs, *, workload="cpu"):
    summary = compare(pairs, workload=workload)
    if workload == "cpu" and "editor_indexed_ms" not in summary:
        raise ValueError("New CPU reports require editor indexing times")
    with output.open("x", encoding="utf-8") as f:
        json.dump(dict(schema=1, workload=workload,
                       host=host, revisions=revisions, samples=pairs,
                       summary=summary), f, indent=2)
        f.write("\n")
    for metric, row in summary.items():
        print(f"{metric:42} {row['base']:>10} -> {row['candidate']:>10} "
              f"{row['change_pct']:+7.2f}%  {row['status']}")
        if os.getenv("GITHUB_ACTIONS") and row["status"] != "ok":
            level = "error" if row["status"] == "regression" else "warning"
            print(f"::{level}::{metric} changed by {row['change_pct']:+.2f}% "
                  f"({row['slower_pairs']}/{len(pairs)} pairs over 10%)")
    return int(any(row["status"] == "regression" for row in summary.values()))


def memory_pairs(programs, count, host):
    """Compare native footprints on one machine, display scale and backend."""
    pairs = []
    adapter = None
    for i in range(count):
        pair = {}
        for key in (("candidate", "base") if i % 2 else ("base", "candidate")):
            output = subprocess.check_output([str(programs[key]), "--memory"],
                                             text=True, encoding="utf-8", timeout=120)
            device = re.findall(r"^backend=(\w+) arch=(\w+)$", output, re.M)
            scale = re.findall(r"\bscale=([\d.]+)", output)
            if len(device) != 1 or len(scale) != 1 or not float(scale[0]) > 0:
                raise ValueError("Missing display configuration")
            current = dict(backend=device[0][0], arch=device[0][1], scale=float(scale[0]))
            if adapter and adapter != current:
                raise ValueError("Display configuration changed")
            adapter = current
            fields = re.findall(r"\b(\w+_bytes|resume_us)=(\d+)\b", output)
            values = {k: int(v) for k, v in fields}
            if (values.keys() != MEMORY_FIELDS or len(fields) != len(values)
                    or min(values.values()) <= 0
                    or max(v for k, v in values.items() if k.endswith("_bytes")) > values["sampled_high_bytes"]
                    or values["raster_bytes"] > 128 * 1024 * 1024):
                raise ValueError("Invalid native memory sample")
            pair[key] = values
        pairs.append(pair)
    host.update(adapter)
    return pairs


def window_pairs(programs, count, *, graphics=None, host=None, menus=False):
    pairs = []
    adapter = None
    # Keep rare stalls separate from the p95 regression threshold. Zero is a
    # good result here, and a single spike cannot reliably establish a trend.
    stalls = {"base": [], "candidate": []}
    for i in range(count):
        pair = {}
        for key in (("candidate", "base") if i % 2 else ("base", "candidate")):
            command = [str(programs[key]), "--scripted"]
            if menus:
                command.append("--menus")
            if graphics:
                if key == "base":
                    command += ["--default-queue", "--full-backdrop"]
                elif graphics == "queue":
                    command += ["--full-backdrop"]
            output = subprocess.check_output(command, text=True, encoding="utf-8", timeout=90)
            if graphics or menus:
                # An older binary can ignore flags and produce a false comparison.
                config = re.findall(r"^arch=(\w+) requested_queue=(\S+)$", output, re.M)
                device = re.findall(r"^backend=(\w+) device_type=(\w+)$", output, re.M)
                requested = "None" if key == "base" else "Some(1)"
                if len(config) != 1 or len(device) != 1 or (graphics and config[0][1] != requested):
                    raise ValueError("Missing or incorrect graphics configuration")
                current = dict(arch=config[0][0], backend=device[0][0], device_type=device[0][1])
                if menus:
                    backdrop = re.findall(r"^software_backdrop=(true|false)$", output, re.M)
                    if len(backdrop) != 1:
                        raise ValueError("Missing or incorrect rendering path")
                    current.update(requested_queue=config[0][1], software_backdrop=backdrop[0] == "true")
                if adapter and adapter != current:
                    raise ValueError("Graphics settings, adapter or executable architecture changed")
                adapter = current
            if graphics:
                clipped = key == "candidate" and graphics == "combined" and adapter["device_type"] == "Cpu"
                if re.findall(r"^software_backdrop=(\w+)$", output, re.M) != [str(clipped).lower()]:
                    raise ValueError("Unexpected software rendering path")
            slow = {}
            pair[key] = frame_p95(output, menus=menus, stalls=slow)
            if menus:
                stalls[key].append(slow)
        pairs.append(pair)
    if host is not None and adapter:
        host.update(adapter)
        if menus:
            host["over_50ms"] = stalls
    return pairs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", nargs="?", type=Path, help="Previous checkout or window benchmark executable")
    parser.add_argument("candidate", type=Path)
    parser.add_argument("output", type=Path, help="New JSON results file")
    parser.add_argument("--pairs", type=int, default=7)
    parser.add_argument("--menus", action="store_true",
                        help="Include 48 Read mode menu openings and count stalls with --windowed")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--windowed", action="store_true",
                      help="Compare two prebuilt desktop_frames executables on a visible desktop")
    mode.add_argument("--memory", action="store_true",
                      help="Compare two desktop_frames executables with 15 synthetic PDFs")
    mode.add_argument("--scans", action="store_true",
                      help="Compare two prebuilt scan_workload test executables")
    mode.add_argument("--windows-graphics", choices=["queue", "combined"],
                      help="Compare Windows graphics settings with one desktop_frames executable")
    args = parser.parse_args()
    if args.menus and not args.windowed:
        parser.error("--menus requires --windowed")
    if args.pairs < 5 or args.output.exists():
        parser.error("Use at least 5 pairs and a new output path")
    if args.windows_graphics:
        if os.name != "nt" or args.base or not args.candidate.is_file():
            parser.error("Supply a single Windows desktop_frames executable and an output path")
        probe = args.candidate.resolve()
        # The Python process and the tested executable can have different architectures.
        host = dict(os=platform.system(), counts=FRAME_COUNTS, probe=probe.name)
        samples = window_pairs(dict(base=probe, candidate=probe), args.pairs,
                               graphics=args.windows_graphics, host=host)
        return report(args.output, host, dict(base="default", candidate=args.windows_graphics),
                      samples, workload=FRAME_WORKLOAD)
    if not args.base:
        parser.error("Supply both the previous and candidate paths")
    roots = dict(base=args.base.resolve(), candidate=args.candidate.resolve())
    if roots["base"] == roots["candidate"]:
        parser.error("Use different checkouts or executables")
    if args.memory:
        if not all(path.is_file() for path in roots.values()):
            parser.error("Supply two desktop_frames executables for --memory")
        host = dict(os=platform.system(), measure="physical footprint" if sys.platform == "darwin"
                    else "working set")
        samples = memory_pairs(roots, args.pairs, host)
        return report(args.output, host, {k: v.name for k, v in roots.items()},
                      samples, workload=MEMORY_WORKLOAD)
    if args.scans:
        if not all(path.is_file() for path in roots.values()):
            parser.error("Supply two scan_workload executables for --scans")
        host = dict(os=platform.system(), arch=platform.machine())
        return report(args.output, host, {k: v.name for k, v in roots.items()},
                      scan_pairs(roots, args.pairs), workload=SCAN_WORKLOAD)
    if args.windowed:
        if not all(path.is_file() for path in roots.values()):
            parser.error("Supply two desktop_frames executables for --windowed")
        host = dict(os=platform.system(), arch=platform.machine(),
                    counts=MENU_COUNTS if args.menus else FRAME_COUNTS)
        return report(args.output, host, {k: v.name for k, v in roots.items()},
                      window_pairs(roots, args.pairs, menus=args.menus, host=host),
                      workload=MENU_WORKLOAD if args.menus else FRAME_WORKLOAD)
    for path in ("src/desktop/edit_benchmark.rs", "tests/support/load_pdf.rs", "tests/automation_load.rs"):
        if (roots["base"]/path).read_bytes() != (roots["candidate"]/path).read_bytes():
            parser.error(f"Different workloads in {path}. Apply the same test harness to both trees.")
    revisions = {k: subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=v,
                                             text=True).strip() for k,v in roots.items()}
    host = dict(os=platform.system(), arch=platform.machine(), cpu=platform.processor(),
                rust=subprocess.check_output(["rustc", "-vV"], text=True).strip())
    with tempfile.TemporaryDirectory() as tmp:
        folders = {k: Path(tmp)/k for k in roots}
        for key in roots:
            build(roots[key], folders[key])
        # This correctness check intentionally catches retained data on the
        # candidate alone. The older release need not satisfy the new invariant.
        measure(folders["candidate"], "repeated_tab_lifetime")
        pairs = run_pairs(folders, args.pairs)
        return report(args.output, host, revisions, pairs)


if __name__ == "__main__":
    sys.exit(main())
