# ozonboxsort analytics / аналитика

Post-processing tools for the sorting-center simulation. Инструменты
пост-обработки результатов симуляции сортировочного центра.

| Скрипт | Назначение | Зависимости |
|--------|------------|-------------|
| `plot_metrics.py` | Графики по CSV-выгрузке метрик (см. ниже) | pandas + matplotlib |
| `replicate.py` | Прогон N реплик с разными seed → mean / sd / 95% CI по метрикам (методология `doc/ANALYTICAL_MODEL.md` §2) | только стандартная библиотека |
| `check_docs.py` | Сверка документации с кодом: ссылки, номера строк, флаги CLI | только стандартная библиотека |

Stack: Python 3 + pandas + matplotlib (Agg backend, no display required).

## 0. Проверка документации / Doc consistency check

```bash
python3 analytics/check_docs.py            # из корня репозитория
python3 analytics/check_docs.py --quiet    # только проблемы (для CI/хуков)
python3 analytics/check_docs.py --tests    # + сверить заявленное число тестов
```

Документы ссылаются на код по номерам строк (`world.rs:3508`), и любая правка
кода их молча ломает: файл выглядит целым, а ведёт читателя не туда. Скрипт
ловит это. **ERROR** (код возврата 1): битая ссылка на файл, якорь `#LNN` за
пределами файла, расхождение подписи ссылки и якоря. **WARN**: идентификатор
рядом со ссылкой найден в файле, но не в указанных строках (признак сдвига
кода — так были найдены три уехавшие ссылки после правки `cli.rs`/`world.rs`);
флаг `bench`, которого нет в `cli.rs`; документ, на который никто не ссылается.

Прогонять после каждой заметной правки кода и перед сдачей.

## 1. Replications / Репликации

```bash
python3 replicate.py -n 5 --hours 2 --warmup-minutes 30 --scale analytics
python3 replicate.py -n 10 --hours 2 --csv summary.csv --raw-csv runs.csv
```

Runs `bench --json` with seeds 1..N, then reports mean, sd and the 95% CI
half-width (Student's t, df = n−1) per metric. Unrecognized flags are passed
through to `bench`. Прогоняет N реплик и печатает среднее с доверительным
интервалом; нераспознанные флаги уходят в `bench` как есть.

Runs shorter than a few hours are dominated by arrival randomness (mean truck
interval ≈ 41 min per dock), so the CI comes out wider than the estimate —
use multi-hour runs. Короткие прогоны дают интервал шире самой оценки.

Sample output / пример вывода (5 реплик × 2 ч, прогрев 30 мин, demo-карта):

```
replications   n=5  seeds=1..5  scale=analytics  measured 1.50 h per run
metric                                mean          sd    95% CI ±                       95% CI
------------------------------------------------------------------------------------------------
rate_spawned_per_hour              1303.06      187.72      233.05   [    1070.01,     1536.11]
rate_sorted_per_hour               1233.06      201.01      249.55   [     983.51,     1482.61]
nonsort                              70.80       16.72       20.76   [      50.04,       91.56]
noread                               44.40       14.48       17.98   [      26.42,       62.38]
```

Здесь полуширина интервала по темпу сортировки — около 20% от оценки; на
20-минутных прогонах она превышала саму оценку. О том, какой поток показывает
demo-карта и почему, см. `doc/ROAD_TO_100K.md` §2.

## 2. Generate the CSV / Сгенерировать CSV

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

## 3. Plot / Построить графики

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

## 4. Figures / Графики

- **fig_throughput.png** — system throughput over time (global 1min grain):
  `sorted_per_h` and `delivered_per_h` vs time in hours, dashed target line at
  100 000/h, shaded warm-up region until the target is first reached.
  Общесистемная производительность во времени с целевой линией и зоной разгона.
- **fig_bottlenecks.png** — horizontal bar chart of top operations by
  `blocked_pct` at the coarsest available interval (24h → 12h → 1h). Operations
  of the outbound circuit (DockIn, DockOut, Seal, ShipBuffer, Buffer) are drawn
  in red so the shipping side is readable at a glance. Узкие места по проценту
  блокировки; отгрузочный контур выделен красным.

  **Как читать результат.** На demo-карте верхние строки занимают узлы подачи
  и сортировки (**Scanner**, **Sorter**), а столбцы отгрузочного контура —
  нулевые: индакшн-контур карты выполнен в масштабе ~1/64 и упирается раньше
  зала, поэтому до ворот поток просто не доходит в объёме, способном их
  нагрузить (`doc/ROAD_TO_100K.md` §2). Ворота становятся главным узким
  местом на полном потоке 100 000 тов/ч — это показано аналитически
  (ρ ≈ 103%, `doc/ANALYTICAL_MODEL.md` §1.1) и проявится на этом графике
  после доведения индакшна до полного масштаба
  (`doc/ROAD_TO_100K.md`).
- **fig_utilization.png** — per-operation `throughput_per_h` at 1h grain, one
  line per operation (~13 lines). Производительность каждой операции по часам.
- **fig_quality.png** — quality/loss counts per hour from the global CSV
  (`nonsort, scrap, noread, misload, fall`) as stacked bars. Потери по типам
  по часам.

All PNGs are rendered at dpi=150. Все PNG — dpi=150.
