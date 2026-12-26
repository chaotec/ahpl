#!/usr/bin/env python3
"""Benchmark AHPL against C, C++, Rust, Go and Python on bench/*.ahpl.

Builds the AHPL binaries with target/release/ahpl, runs every program several
times and reports the minimum wall time in milliseconds as JSON.
"""
import json
import os
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")
AHPLC = os.path.join(ROOT, "target", "release", "ahpl")

PROGRAMS = ["fib", "loop", "sieve", "array"]
LANGS = [
    ("C", "c"),
    ("C++", "cpp"),
    ("Rust", "rs"),
    ("Go", "go"),
    ("Python", "py"),
    ("AHPL", "ahpl"),
]
RUNS = int(os.environ.get("BENCH_RUNS", "7"))


def build_ahpl(name):
    src = os.path.join(BENCH, name + ".ahpl")
    out = os.path.join(BENCH, name + "_ahpl")
    subprocess.run([AHPLC, "build", src, "-o", out], check=True,
                   stdout=subprocess.DEVNULL)
    return out


def run_once(path):
    start = time.perf_counter()
    res = subprocess.run([path], check=True, capture_output=True, text=True)
    elapsed = (time.perf_counter() - start) * 1000.0
    return elapsed, res.stdout.strip()


def main():
    results = {}
    for name in PROGRAMS:
        results[name] = {}
        for lang, ext in LANGS:
            if lang == "AHPL":
                path = build_ahpl(name)
            elif lang == "Python":
                path = os.path.join(BENCH, name + "." + ext)
                cmd = [sys.executable, path]
                best = None
                out = ""
                for _ in range(RUNS):
                    start = time.perf_counter()
                    res = subprocess.run(cmd, check=True, capture_output=True, text=True)
                    elapsed = (time.perf_counter() - start) * 1000.0
                    out = res.stdout.strip()
                    best = elapsed if best is None else min(best, elapsed)
                results[name][lang] = {"time_ms": round(best, 2), "out": out}
                continue
            else:
                path = os.path.join(BENCH, name + "_" + (ext if lang != "C" else "c"))
                if not os.path.exists(path):
                    path = os.path.join(BENCH, name + "_" + lang.lower())
            if not os.path.exists(path):
                continue
            best = None
            out = ""
            for _ in range(RUNS):
                elapsed, o = run_once(path)
                out = o
                best = elapsed if best is None else min(best, elapsed)
            results[name][lang] = {"time_ms": round(best, 2), "out": out}
    json.dump(results, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
