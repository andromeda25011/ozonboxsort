# ozonboxsort analytics / аналитика

Plotting tool for the sorting-center simulation metrics. Инструмент построения
графиков по метрикам симуляции сортировочного центра.

Stack: Python 3 + pandas + matplotlib only (Agg backend, no display required).

## 1. Generate the CSV / Сгенерировать CSV

```bash
ozonboxsort bench --days 1 --scale analytics --csv metrics.csv
```

This emits two files side by side / создаёт два файла рядом:

- `metrics.csv` — per-operation, long format (одна строка на операцию/интервал).
  Columns: `interval, bucket_start_s, bucket_end_s, operation, nodes,
  items_processed, throughput_per_h, blocked_s, blocked_pct, cargo_end,
  queue_end`. `interval` ∈ {1min, 1h, 12h, 24h}; `operation` — шаг центра
  (DockIn, Depalletizer, Source, Singulator, Scanner, Sorter, Sink, Buffer,
  Seal, Palletizer, ShipBuffer, DockOut, ManualSort, Conveyor).
- `metrics.global.csv` — system level, wide format (общесистемные счётчики).
  Columns: `interval, bucket_start_s, bucket_end_s, spawned, sorted, delivered,
  nonsort, scrap, noread, misload, fall, seal_fail, tare_empty, live_items,
  jammed_nodes, truck_queue, spawned_per_h, sorted_per_h, delivered_per_h`.

## 2. Plot / Построить графики

```bash
python3 plot_metrics.py metrics.csv           # out -> ./figs
python3 plot_metrics.py metrics.csv --out /tmp/figs
```

The global CSV is discovered automatically as the sibling
`metrics.global.csv` (same directory, same stem). Второй файл ищется
автоматически рядом с первым.

The tool is robust: missing intervals or columns cause a single figure to be
skipped with a printed `WARNING` instead of crashing. Устойчив к отсутствию
интервалов/колонок — пропускает график с предупреждением, а не падает.

## 3. Figures / Графики

- **fig_throughput.png** — system throughput over time (global 1min grain):
  `sorted_per_h` and `delivered_per_h` vs time in hours, dashed target line at
  100 000/h, shaded warm-up region until the target is first reached.
  Общесистемная производительность во времени с целевой линией и зоной разгона.
- **fig_bottlenecks.png** — horizontal bar chart of top operations by
  `blocked_pct` at the coarsest available interval (24h → 12h → 1h). Gates /
  ворота (DockIn, DockOut, Seal, ShipBuffer, Buffer) are highlighted in red and
  are expected to dominate. Узкие места по проценту блокировки; ворота обычно
  доминируют.
- **fig_utilization.png** — per-operation `throughput_per_h` at 1h grain, one
  line per operation (~13 lines). Производительность каждой операции по часам.
- **fig_quality.png** — quality/loss counts per hour from the global CSV
  (`nonsort, scrap, noread, misload, fall`) as stacked bars. Потери по типам
  по часам.

All PNGs are rendered at dpi=150. Все PNG — dpi=150.
