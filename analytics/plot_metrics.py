#!/usr/bin/env python3
"""Plotting tool for the ozonboxsort sorting-center simulation analytics CSV.

Reads the two CSVs emitted by `ozonboxsort bench --csv metrics.csv`:
  * metrics.csv         -- per-operation, long format
  * metrics.global.csv  -- system level, wide format

and renders a handful of PNG figures.

Stack: Python 3 + pandas + matplotlib (Agg backend). No seaborn/plotly.
"""

import argparse
import os
import sys

import matplotlib

matplotlib.use("Agg")  # headless / no display

import matplotlib.pyplot as plt  # noqa: E402
import pandas as pd  # noqa: E402


TARGET_THROUGHPUT = 100_000  # target items/hour

# Outbound-circuit operations, highlighted so the shipping side of the center
# is readable at a glance (отгрузочный контур: ворота, заклейка, буферы).
GATE_OPERATIONS = {"DockIn", "DockOut", "Seal", "ShipBuffer", "Buffer"}


def _load_csv(path, label):
    """Load a CSV, returning a DataFrame or None (with a warning) on failure."""
    if not path or not os.path.exists(path):
        print(f"WARNING: {label} not found at {path!r}; skipping dependent figures.")
        return None
    try:
        df = pd.read_csv(path)
    except Exception as exc:  # noqa: BLE001
        print(f"WARNING: failed to read {label} at {path!r}: {exc}")
        return None
    if df.empty:
        print(f"WARNING: {label} at {path!r} is empty; skipping dependent figures.")
        return None
    return df


def _require_columns(df, cols, fig_name):
    """Return True if all cols present, else warn and return False."""
    missing = [c for c in cols if c not in df.columns]
    if missing:
        print(f"WARNING: {fig_name}: missing columns {missing}; skipping figure.")
        return False
    return True


def _hours(seconds):
    """Convert a seconds series to hours."""
    return seconds.astype(float) / 3600.0


def fig_throughput(gdf, out_dir):
    """System throughput over time (global 1min grain)."""
    name = "fig_throughput.png"
    if gdf is None:
        print(f"WARNING: {name}: no global CSV; skipping.")
        return None
    need = ["interval", "bucket_start_s", "sorted_per_h", "delivered_per_h"]
    if not _require_columns(gdf, need, name):
        return None

    d = gdf[gdf["interval"] == "1min"].copy()
    if d.empty:
        print(f"WARNING: {name}: no 1min rows in global CSV; skipping.")
        return None
    d = d.sort_values("bucket_start_s")
    t = _hours(d["bucket_start_s"])

    fig, ax = plt.subplots(figsize=(11, 5))
    ax.plot(t, d["sorted_per_h"], label="sorted/h", color="#1f77b4", linewidth=1.4)
    ax.plot(t, d["delivered_per_h"], label="delivered/h", color="#2ca02c", linewidth=1.4)
    ax.axhline(TARGET_THROUGHPUT, linestyle="--", color="#d62728", linewidth=1.2,
               label=f"target ({TARGET_THROUGHPUT:,}/h)")

    # Shaded warm-up region: from t=0 until throughput first reaches the target,
    # if determinable and it happens after start.
    reached = d[d["sorted_per_h"] >= TARGET_THROUGHPUT]
    if not reached.empty:
        warm_end = _hours(pd.Series([reached["bucket_start_s"].iloc[0]])).iloc[0]
        if warm_end > float(t.iloc[0]):
            ax.axvspan(float(t.iloc[0]), warm_end, color="orange", alpha=0.12,
                       label="warm-up")

    ax.set_title("System throughput over time (1min grain)")
    ax.set_xlabel("Time (hours)")
    ax.set_ylabel("Throughput (items / hour)")
    ax.legend(loc="best")
    ax.grid(True, alpha=0.3)
    fig.tight_layout()
    path = os.path.join(out_dir, name)
    fig.savefig(path, dpi=150)
    plt.close(fig)
    return path


def _coarsest_interval(df):
    """Pick coarsest available interval, preferring 24h > 12h > 1h."""
    for iv in ("24h", "12h", "1h"):
        if iv in set(df["interval"].unique()):
            return iv
    return None


def fig_bottlenecks(odf, out_dir):
    """Top operations by blocked_pct at the coarsest interval available."""
    name = "fig_bottlenecks.png"
    if odf is None:
        print(f"WARNING: {name}: no per-operation CSV; skipping.")
        return None
    need = ["interval", "operation", "blocked_pct"]
    if not _require_columns(odf, need, name):
        return None

    iv = _coarsest_interval(odf)
    if iv is None:
        print(f"WARNING: {name}: no 24h/12h/1h interval available; skipping.")
        return None

    d = odf[odf["interval"] == iv].copy()
    if d.empty:
        print(f"WARNING: {name}: no rows for interval {iv}; skipping.")
        return None
    # Aggregate across buckets (mean blocked_pct per operation), then top-N.
    agg = (d.groupby("operation", as_index=False)["blocked_pct"].mean()
             .sort_values("blocked_pct", ascending=False))
    top = agg.head(13)
    if top.empty:
        print(f"WARNING: {name}: nothing to plot; skipping.")
        return None

    # Ascending for horizontal bars so the largest ends up on top.
    top = top.sort_values("blocked_pct", ascending=True)
    colors = ["#d62728" if op in GATE_OPERATIONS else "#1f77b4"
              for op in top["operation"]]

    fig, ax = plt.subplots(figsize=(10, 6))
    ax.barh(top["operation"], top["blocked_pct"], color=colors)
    ax.set_title(f"Bottlenecks by blocked % ({iv})\n"
                 "red = outbound circuit / отгрузочный контур")
    ax.set_xlabel("Blocked (%)")
    ax.set_ylabel("Operation")
    ax.grid(True, axis="x", alpha=0.3)
    # Manual legend for gate vs non-gate.
    from matplotlib.patches import Patch
    ax.legend(handles=[Patch(color="#d62728", label="outbound / отгрузка"),
                       Patch(color="#1f77b4", label="other")],
              loc="lower right")
    fig.tight_layout()
    path = os.path.join(out_dir, name)
    fig.savefig(path, dpi=150)
    plt.close(fig)
    return path


def fig_utilization(odf, out_dir):
    """Per-operation throughput_per_h at 1h grain, one line per operation."""
    name = "fig_utilization.png"
    if odf is None:
        print(f"WARNING: {name}: no per-operation CSV; skipping.")
        return None
    need = ["interval", "operation", "bucket_start_s", "throughput_per_h"]
    if not _require_columns(odf, need, name):
        return None

    d = odf[odf["interval"] == "1h"].copy()
    if d.empty:
        print(f"WARNING: {name}: no 1h rows; skipping.")
        return None
    d = d.sort_values("bucket_start_s")

    operations = sorted(d["operation"].unique())
    cmap = plt.get_cmap("tab20")

    fig, ax = plt.subplots(figsize=(12, 6))
    for i, op in enumerate(operations):
        sub = d[d["operation"] == op].sort_values("bucket_start_s")
        t = _hours(sub["bucket_start_s"])
        ax.plot(t, sub["throughput_per_h"], label=op, color=cmap(i % 20),
                linewidth=1.3, marker="o", markersize=3)

    ax.set_title("Per-operation throughput (1h grain)")
    ax.set_xlabel("Time (hours)")
    ax.set_ylabel("Throughput (items / hour)")
    ax.grid(True, alpha=0.3)
    ax.legend(loc="center left", bbox_to_anchor=(1.01, 0.5), fontsize=8,
              ncol=1, title="Operation")
    fig.tight_layout()
    path = os.path.join(out_dir, name)
    fig.savefig(path, dpi=150)
    plt.close(fig)
    return path


def fig_quality(gdf, out_dir):
    """Quality/loss counts per interval (1h grain) as stacked bars."""
    name = "fig_quality.png"
    if gdf is None:
        print(f"WARNING: {name}: no global CSV; skipping.")
        return None
    if "interval" not in gdf.columns or "bucket_start_s" not in gdf.columns:
        print(f"WARNING: {name}: missing interval/bucket_start_s; skipping.")
        return None

    metrics = ["nonsort", "scrap", "noread", "misload", "fall"]
    present = [m for m in metrics if m in gdf.columns]
    if not present:
        print(f"WARNING: {name}: none of {metrics} present; skipping.")
        return None
    if len(present) < len(metrics):
        print(f"WARNING: {name}: only plotting available metrics {present}.")

    d = gdf[gdf["interval"] == "1h"].copy()
    if d.empty:
        print(f"WARNING: {name}: no 1h rows; skipping.")
        return None
    d = d.sort_values("bucket_start_s")
    t = _hours(d["bucket_start_s"])
    labels = [f"{h:.0f}" for h in t]

    fig, ax = plt.subplots(figsize=(11, 5.5))
    cmap = plt.get_cmap("tab10")
    bottom = [0.0] * len(d)
    x = range(len(d))
    for i, m in enumerate(present):
        vals = d[m].astype(float).tolist()
        ax.bar(x, vals, bottom=bottom, label=m, color=cmap(i % 10))
        bottom = [b + v for b, v in zip(bottom, vals)]

    ax.set_title("Quality / loss counts per hour (1h grain)")
    ax.set_xlabel("Time (hours)")
    ax.set_ylabel("Count")
    ax.set_xticks(list(x))
    ax.set_xticklabels(labels)
    ax.legend(loc="best", title="Loss type")
    ax.grid(True, axis="y", alpha=0.3)
    fig.tight_layout()
    path = os.path.join(out_dir, name)
    fig.savefig(path, dpi=150)
    plt.close(fig)
    return path


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Plot ozonboxsort sorting-center analytics CSVs.")
    parser.add_argument("metrics_csv", help="Path to metrics.csv (per-operation).")
    parser.add_argument("--out", default="./figs", help="Output directory (default: ./figs).")
    parser.add_argument("--target", type=float, default=None,
                        help="Target items/h for the reference line. "
                             "Default: read target_per_hour from a sibling summary.json, "
                             "else 100000.")
    args = parser.parse_args(argv)

    metrics_path = args.metrics_csv
    # Sibling metrics.global.csv: metrics.csv -> metrics.global.csv
    base_dir = os.path.dirname(os.path.abspath(metrics_path))
    base_name = os.path.basename(metrics_path)
    if base_name.endswith(".csv"):
        global_name = base_name[:-4] + ".global.csv"
    else:
        global_name = base_name + ".global.csv"
    global_path = os.path.join(base_dir, global_name)

    out_dir = args.out
    os.makedirs(out_dir, exist_ok=True)

    # Resolve the target line: --target > sibling summary.json > 100000 default.
    global TARGET_THROUGHPUT
    if args.target is not None:
        TARGET_THROUGHPUT = args.target
    else:
        summary_path = os.path.join(base_dir, "summary.json")
        try:
            import json
            with open(summary_path) as f:
                tgt = json.load(f).get("target_per_hour")
            if tgt:
                TARGET_THROUGHPUT = float(tgt)
                print(f"target {TARGET_THROUGHPUT:,.0f}/h (from summary.json)")
        except (OSError, ValueError):
            pass

    odf = _load_csv(metrics_path, "metrics.csv")
    gdf = _load_csv(global_path, "metrics.global.csv")

    written = []
    for fn, dframe in (
        (fig_throughput, gdf),
        (fig_bottlenecks, odf),
        (fig_utilization, odf),
        (fig_quality, gdf),
    ):
        try:
            path = fn(dframe, out_dir)
        except Exception as exc:  # noqa: BLE001
            print(f"WARNING: {fn.__name__} failed: {exc}; skipping figure.")
            path = None
        if path:
            written.append(path)

    if written:
        print(f"Wrote {len(written)} figure(s): " + ", ".join(written))
    else:
        print("No figures written.")
    return 0 if written else 1


if __name__ == "__main__":
    sys.exit(main())
