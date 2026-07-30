#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Replication runner: mean +/- 95% CI over N seeds.

Реализует пункт (б) методологии валидации из `doc/ANALYTICAL_MODEL.md` §2:
одиночный прогон DES — это одна реализация случайного процесса, поэтому
заявляемые характеристики усредняются по >= 5 репликам (разные seed) и
сопровождаются доверительным интервалом.

Прогоняет `ozonboxsort bench ... --json` нужное число раз с seed = 1..N,
разбирает JSON-сводки и печатает по каждой метрике: mean, sd, полуширину
95% CI (t-распределение Стьюдента, df = n-1) и сам интервал.

Только стандартная библиотека — pandas/matplotlib не нужны.

Примеры:
    python3 analytics/replicate.py --replicas 5 --hours 1 --scale analytics
    python3 analytics/replicate.py -n 10 --minutes 30 --csv replicas.csv
    python3 analytics/replicate.py -n 5 --hours 1 --params params.ron --all
"""

import argparse
import json
import math
import os
import subprocess
import sys

# Two-sided 95% Student's t critical values by degrees of freedom (n-1).
# Beyond df=30 the normal approximation (1.960) is close enough for our use.
T95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365,
    8: 2.306, 9: 2.262, 10: 2.228, 11: 2.201, 12: 2.179, 13: 2.160,
    14: 2.145, 15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093,
    20: 2.086, 21: 2.080, 22: 2.074, 23: 2.069, 24: 2.064, 25: 2.060,
    26: 2.056, 27: 2.052, 28: 2.048, 29: 2.045, 30: 2.042,
}

# Metrics reported by default: the characteristics the report actually claims.
DEFAULT_FIELDS = [
    "rate_spawned_per_hour",
    "rate_sorted_per_hour",
    "rate_delivered_per_hour",
    "util_sorted_pct",
    "sorted",
    "delivered",
    "nonsort",
    "scrap",
    "noread",
    "misload",
    "truck_queue_end",
    "live_end",
]

DEFAULT_BIN = os.path.join("target", "release", "ozonboxsort")

# Numeric fields that carry no meaning when averaged across replications:
# the seed itself and the calendar components of the end timestamp.
EXCLUDE_FROM_ALL = {"seed", "day", "hour", "minute", "second"}


def t_critical(df):
    """Two-sided 95% t value for the given degrees of freedom."""
    if df <= 0:
        return float("nan")
    return T95.get(df, 1.960)


def summarize(values):
    """(mean, sample sd, 95% CI half-width) for a list of numbers."""
    n = len(values)
    mean = sum(values) / n
    if n < 2:
        return mean, 0.0, float("nan")
    var = sum((v - mean) ** 2 for v in values) / (n - 1)
    sd = math.sqrt(var)
    half = t_critical(n - 1) * sd / math.sqrt(n)
    return mean, sd, half


def run_one(binary, seed, passthrough):
    """Run one replication, returning its parsed JSON summary."""
    cmd = [binary, "bench", "--json", "--quiet", "--seed", str(seed)] + passthrough
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        sys.stderr.write(
            f"ERROR: seed {seed} failed (exit {proc.returncode}):\n{proc.stderr}\n"
        )
        return None
    # `--json --quiet` prints exactly one JSON object; be tolerant of stray lines.
    for line in proc.stdout.splitlines():
        line = line.strip()
        if line.startswith("{") and line.endswith("}"):
            try:
                return json.loads(line)
            except json.JSONDecodeError:
                continue
    sys.stderr.write(f"ERROR: seed {seed}: no JSON object in output\n")
    return None


def main():
    ap = argparse.ArgumentParser(
        description="Run N bench replications and report mean +/- 95% CI.",
        epilog="Unrecognized arguments are passed through to `bench` "
               "(e.g. --hours 1 --scale analytics --params p.ron).",
    )
    ap.add_argument("-n", "--replicas", type=int, default=5,
                    help="number of replications, seeds 1..N (default: 5)")
    ap.add_argument("--bin", default=DEFAULT_BIN,
                    help=f"path to the ozonboxsort binary (default: {DEFAULT_BIN})")
    ap.add_argument("--csv", metavar="PATH",
                    help="also write the per-metric summary table as CSV")
    ap.add_argument("--raw-csv", metavar="PATH",
                    help="write the per-replication raw values as CSV")
    ap.add_argument("--all", action="store_true",
                    help="summarize every numeric field, not just the default set")
    args, passthrough = ap.parse_known_args()

    if args.replicas < 2:
        sys.stderr.write("ERROR: --replicas must be >= 2 to form a CI "
                         "(methodology asks for >= 5).\n")
        return 2
    if not os.path.exists(args.bin):
        sys.stderr.write(
            f"ERROR: binary not found at {args.bin!r}; "
            "build it with `cargo build --release -p ozonboxsort` or pass --bin.\n")
        return 2

    runs = []
    for seed in range(1, args.replicas + 1):
        print(f"  replication {seed}/{args.replicas} (seed={seed}) ...",
              file=sys.stderr, flush=True)
        summary = run_one(args.bin, seed, passthrough)
        if summary is not None:
            runs.append(summary)

    if len(runs) < 2:
        sys.stderr.write("ERROR: fewer than 2 successful replications; nothing to summarize.\n")
        return 1
    if len(runs) < args.replicas:
        sys.stderr.write(f"WARNING: only {len(runs)}/{args.replicas} replications succeeded.\n")
    if len(runs) < 5:
        sys.stderr.write("WARNING: methodology (ANALYTICAL_MODEL.md §2) asks for >= 5 "
                         "replications; the CI below is wide and weakly supported.\n")

    if args.all:
        fields = [k for k, v in runs[0].items()
                  if isinstance(v, (int, float)) and k not in EXCLUDE_FROM_ALL]
    else:
        fields = [f for f in DEFAULT_FIELDS if isinstance(runs[0].get(f), (int, float))]

    scale = runs[0].get("scale", "?")
    hours = runs[0].get("measure_hours", 0.0)
    print()
    print(f"replications   n={len(runs)}  seeds=1..{args.replicas}  scale={scale}  "
          f"measured {hours:.2f} h per run")
    print(f"{'metric':<28}{'mean':>14}{'sd':>12}{'95% CI ±':>12}   {'95% CI':>26}")
    print("-" * 96)

    rows = []
    for f in fields:
        vals = [float(r[f]) for r in runs if isinstance(r.get(f), (int, float))]
        if len(vals) < 2:
            continue
        mean, sd, half = summarize(vals)
        lo, hi = mean - half, mean + half
        print(f"{f:<28}{mean:>14.2f}{sd:>12.2f}{half:>12.2f}   [{lo:>11.2f}, {hi:>11.2f}]")
        rows.append((f, len(vals), mean, sd, half, lo, hi))

    if args.csv:
        with open(args.csv, "w", encoding="utf-8") as fh:
            fh.write("metric,n,mean,sd,ci95_halfwidth,ci95_low,ci95_high\n")
            for name, n, mean, sd, half, lo, hi in rows:
                fh.write(f"{name},{n},{mean:.6f},{sd:.6f},{half:.6f},{lo:.6f},{hi:.6f}\n")
        print(f"\nsummary CSV    -> {args.csv}")

    if args.raw_csv:
        with open(args.raw_csv, "w", encoding="utf-8") as fh:
            fh.write("seed," + ",".join(fields) + "\n")
            for r in runs:
                fh.write(str(r.get("seed", "")) + "," +
                         ",".join(str(r.get(f, "")) for f in fields) + "\n")
        print(f"raw CSV        -> {args.raw_csv}")

    return 0


if __name__ == "__main__":
    sys.exit(main())
