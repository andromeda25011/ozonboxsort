# Аналитическая модель сортировочного центра (теоретико-массовая база)

Аналитический компаньон к имитационной модели: защищаемая математика под ключевые числа
(Раздел 3 «инженерная реалистичность») и подкрепление выводов теорией массового обслуживания
и признанной методологией верификации/валидации (Раздел 5). Все внешние утверждения — со ссылками.

---

## 1. Теория массового обслуживания по узлам

**Базовые соотношения.** Для станции с пуассоновским входом λ, c серверами и интенсивностью μ:
- Загрузка ρ = λ/(c·μ); стабильность только при ρ < 1 (λ < c·μ). Предложенная нагрузка a = λ/μ (Эрланги), ρ = a/c. ([M/M/c, Erlang-C](https://metricgate.com/docs/queueing-theory/); [конспект](https://emunix.emich.edu/~aross15/math419/chapter8queueing.pdf))
- Закон Литтла L = λ·W — не зависит от распределений, применим к любому буферу. ([Little's Law](http://www.columbia.edu/~ww2040/4615S15/Lec_3_Little's_Law.pdf); [обзор](https://people.cs.umass.edu/~emery/classes/cmpsci691st/readings/OS/Littles-Law-50-Years-Later.pdf))
- Поллачек–Хинчина (M/G/1): Lq = ρ²(1+C_v²)/(2(1−ρ)). Автомат (C_v=0): Lq = ρ²/(2(1−ρ)); экспоненц. (C_v=1): Lq = ρ²/(1−ρ). Автомат даёт вдвое меньшую очередь — оправдание выбора «время цикла автомата = константа».

### 1.1 Ворота — узкое место ≈103% (подтверждение аналитикой)
Требуемый поток машин = 100 000·(1−p_nonsort)/μ_fill/20/16. При p_nonsort=5%, μ_fill=24:
95 000/24 = 3 958 КТЯ/ч → /20 = 197,9 палет/ч → /16 = **λ = 12,37 маш/ч**.
Пропуск ворот: c=24, время 2ч → μ=0,5 маш/ч → **c·μ = 12,0 маш/ч**.
- **ρ_gate = 12,37/12,0 = 1,031 ≈ 103%.** a = 24,74 Эрланга > c=24 ⇒ у M/M/c нет стационарного режима, очередь машин растёт.
- Скорость роста (флюид): λ−c·μ = 0,37 маш/ч → **~4–5 машин за 12-часовую смену**.

**Поправка точки безубыточности (важно для доверия).** Из ρ=1: μ_fill = 95 000/(320·12) = **24,74**, а не 26. То есть μ_fill=26 даёт ρ ≈ **95%**, а не «ровно 100%». Формулировка применена во всех материалах (§6.1 спецификации, README, REPORT §7, сценарий видео): «уплотнение до μ_fill ≈ 24,7 выводит ворота ровно на 100%; μ_fill=26 даёт запас ~5%».

### 1.2 Сортер — высокая, но стабильная загрузка (второе узкое место)
Дерат по доступности 97,8% → 9 780 шт/ч на установку × 10. Поток ≈ 95 000 сортируемых/ч.
- **ρ_sort = 95 000/(10·9 780) = 0,971 ≈ 97%.** Запас всего ~3%.
- M/D/1 на линию (ρ=0,971): Lq = ρ²/(2(1−ρ)) ≈ **16 шт** ожидания (против ~33 при экспоненц.).
- **Оговорка:** рециркуляция (misload 0,3%, падения 0,1%, повторы noread) добавляет ~2–4% повторных проходов → эффективная загрузка ~99–100%. Сортер критически чувствителен к доступности — нужен сценарий чувствительности по MTBF/MTTR. ([AnyLogic: рециркуляция как самоусиливающееся узкое место](https://www.anylogic.com/resources/case-studies/maximizing-throughput-of-a-parcel-sorting-system-by-using-simulation/))

### 1.3 Сканер — чувствителен к рециркуляции
λ_scan = 100 000·(1 + доля повторов) ≈ 103–104 тыс. сканов/ч (p_noread≈2,3%, N_retry=2). Если ёмкость сайзена на 100 000 → **ρ_scan ≈ 1,03–1,04** локально нестабильно. Спецификация прямо отмечает конкуренцию рециркуляции за ёмкость сканера (§2.6) — заложить ~5–7% запаса. Современные тоннельные сканеры: read-rate 99,5%+, поэтому p_noread 0,5–3% слегка консервативен. ([cross-belt KPIs](https://www.smartloadinghub.com/insights/conveyor-sort/cross-belt-sorter-performance-metrics-that-matter/))

### 1.4 Скаты — Парето-дисбаланс, а не средняя загрузка
400 скатов, ёмкость 40.

**Оценка при условии задачи (топ-20% = 80% объёма), если бы горячая двадцатка была
равномерна внутри себя:**
- Горячий скат: 0,80·95 000/80 ≈ **950 шт/ч** (≈39,6 КТЯ/ч) — на грани ёмкости.
- Холодный: 0,20·95 000/320 ≈ **59 шт/ч** (≈2,5 КТЯ/ч). Разброс ×16.

**Важная поправка: равномерности внутри топ-20% нет.** Зипф с показателем, дающим
ровно 80/20 (`dir_pareto` ≈ 1,16), кладёт на **самое горячее** направление 22,5%
всего потока — 22 508 шт/ч, то есть в 24 раза выше оценки «950 шт/ч» и вдвое выше
номинала целой сортировочной установки. Оценка по среднему внутри головы
распределения принципиально занижает пик, и опираться на неё нельзя.

Именно поэтому симуляция работает при `dir_pareto` = 0,65 (топ-20% → 52% объёма,
пик 4,8% = 4 770 шт/ч): при 80/20 модель встала бы на одном скате независимо от
числа сортеров. Обоснование и следствия — `specification.md` §0.1. Практический
вывод для реального центра остаётся: **горячим направлениям нужен не один скат, а
группа скатов либо отдельная линия.**
Горячий скат = M/M/1/K, K=40: при съёме < ~40 КТЯ/ч переполняется → блокировка → второй круг (§3а.1). **Определяющей является производительность съёма на горячих скатах, а не средняя ёмкость.** Оптимизация маппинга скатов даёт −80% рециркуляции. ([arXiv 2503.09755](https://arxiv.org/pdf/2503.09755))

### 1.5 Буферы через закон Литтла
- Буфер приёмки: cap=100 палет, λ=185/ч → полная ёмкость 32 мин; при 50 палетах W=50/185≈**16 мин**.
- Парк AMR: 30·20·8 = 4 800 КТЯ/ч против ≈4 200 → ρ = **0,875** ≈ заявленные 88%.

**Иерархия узких мест:** ворота (ρ≈103%, нестабильно) → сортер (≈97%, с рециркуляцией →~100%) → сканер (≈103% при недосайзинге) → горячие скаты. Модель верно делает узким местом ворота; сортер/сканер имеют опасно малый запас — содержательный аналитический вывод.

---

## 2. Методология валидации DES (для доверия)

1. **Верификация vs валидация (Sargent):** «правильно ли построена программа» vs «правильна ли концептуальная модель для целей». ([Sargent 2012 PDF](https://simulation.tudelft.nl/SEN9110/termpapers/vva/Sargent_2012_JOS_1-13_Verification%20and%20validation%20of%20simulation%20models.pdf); [WSC 2010](https://www.informs-sim.org/wsc10papers/016.pdf))
2. **Удаление warm-up (метод Уэлча):** оценки стационарного режима смещены начальным состоянием; данные — после warm-up. ([Rossetti гл. 5.2](https://rossetti.github.io/RossettiArenaBook/statistical-analysis-techniques-for-warmup-detection.html); [обзор Warwick](https://warwick.ac.uk/fac/soc/wbs/projects/autosimoa/current_work/website_warmup_methods_total_doc.pdf))
3. **Репликации + доверительные интервалы / batch means:** ≥3–5 реплик минимум, число подбирать по ширине CI. ([Law 1977](https://onlinelibrary.wiley.com/doi/10.1002/nav.3800240414); [автоподбор реплик](https://link.springer.com/article/10.1057/jors.2009.121))
4. **Output-анализ установившегося режима:** детекция steady-state, автокорреляция, CI. ([Onggo](https://people.cs.nott.ac.uk/pszps/biss2013/resources/BISS_Lec30.pdf))

Учебники-эталоны (названы в задании): A. Law «Simulation Modeling and Analysis»; Banks et al. «Discrete-Event System Simulation».

**Практически:** headless-прогон должен (а) отбрасывать warm-up, (б) давать среднее по ≥5 репликам (разные seed) с 95% CI, (в) разделять верификацию (балансы потоков/тары/палет) и валидацию (сверка ρ_gate≈103% с аналитикой). Что из этого есть в инструментарии:

| Требование | Статус | Чем закрыто |
|---|---|---|
| (а) удаление warm-up | ✅ | Флаги `bench --warmup-days/-hours/-minutes/-seconds` (по умолчанию 6 мин); темпы в отчёте считаются только по окну после прогрева, `measure_hours` печатается явно |
| (б) ≥5 реплик + 95% CI | ✅ | `analytics/replicate.py -n 5 …` — прогоняет N реплик с seed = 1..N, разбирает JSON-сводки и печатает mean / sd / полуширину 95% CI (t-распределение, df = n−1) по каждой метрике; `--csv` сохраняет таблицу |
| (в) верификация ↔ валидация | ⚠ частично | **Верификация:** 31 тест (балансы потоков, связность карты, детерминизм, типоразмеры лент под груз, 3D-превью) + позонный кросс-чек площади «аналитическая схема ↔ компоновка» в каждом отчёте `bench`. **Валидация:** сверка ρ_gate ≈ 103% с имитацией пока невозможна — demo-карта не выходит на полный поток (`ROAD_TO_100K.md` §2), поэтому вывод по воротам остаётся аналитическим (§1.1) |

Замечание о длине прогона: на коротких окнах (десятки минут) доверительный интервал по темпам получается шире самой оценки — прибытие машин пуассоновское со средним интервалом ~41 мин на док, и в части реплик машина просто не успевает приехать. Для содержательного CI брать прогоны от нескольких часов и warm-up не меньше получаса.

---

## 3. Сопоставимые опубликованные модели

| Источник | Что моделируют | Вывод про узкие места |
|---|---|---|
| [AnyLogic — Parcel Sorting Throughput](https://www.anylogic.com/resources/case-studies/maximizing-throughput-of-a-parcel-sorting-system-by-using-simulation/) | Агентно-событийная модель сортировки посылок | Рециркуляция блокирует вход; +ёмкость поглощения → **+10% throughput**. Прямой аналог петли §2.6 |
| [Georgia Tech PI hub sim (arXiv 2111.07520)](https://arxiv.org/pdf/2111.07520) | Межхабовая AnyLogic-модель | Сайзинг буферов/индукции; узкие места на интерфейсах хабов |
| [Model-based control of flats sorting (Control Eng. Practice)](https://www.sciencedirect.com/science/article/abs/pii/S0967066108002013) | Событийная модель + MPC-управление | Умное управление индукцией → **+20% throughput** |
| [Simulation of automating parcel sorting](https://www.researchgate.net/publication/236222398_A_simulation_study_of_automating_parcel_sorting_in_postal_industry) | Ручная vs авто сортировка | Тот же нарратив «~1050 → ~60 чел» |
| [Dynamic Chute Mapping MARL (arXiv 2503.09755)](https://arxiv.org/pdf/2503.09755) | Динамическое назначение скатов | −80% рециркуляции, +5,6% throughput |

Полноценная сквозная DES одного СЦ (разгрузка→отгрузка) с балансом оборотной тары встречается редко — аргумент в пользу оригинальности модели.

---

## 4. Кросс-проверки (throughput / площадь / персонал)

- **Сортеры:** кросс-белт 15 000–80 000 шт/ч, тилт-трей 8 000–43 000. 10 000/установку — реалистично. Sustained всегда ниже rated из-за индукции/зазоров/джемов → дерат 10 000→9 780 правильный, возможно ещё оптимистичный. ([PeakLogix](https://peaklogix.com/sortation-systems-101-matching-the-right-technology-to-your-throughput/); [RKSort](https://www.rksort.com/cross-belt-sorter-buying-guide/); [SmartLoadingHub](https://www.smartloadinghub.com/insights/conveyor-sort/cross-belt-sorter-performance-metrics-that-matter/))
- **Ручная индукция:** 1 000–4 500 pph при 10–25+ операторах; полуавто ~4 оператора; авто 3–4. Подтверждает «1000 шт/ч на оператора» и «4–6 операторов на инфид». ([Intralox](https://www.intralox.com/media/news/navigating-the-building-blocks-of-automation-in-parcel-sortation))
- **Порог автоматизации:** ~4 000 отпр/ч, выше которого ручная структурно дороже. 100 000 в 25× выше — автоматизация обязательна, подкрепляет «~1050→~60 чел». ([SmartLoadingHub cost](https://www.smartloadinghub.com/insights/conveyor-sort/breaking-down-sortation-system-cost-parcel/))
- **Площадь:** footprint = Σ станций + под-скатовые конвейеры + проходы (не только контур петли). Считать по зонам; переформовать «коридор» 49×482 в ~155×152 м. 23,6 тыс. м² против ориентира 20–24 тыс. — внутри полосы. Замкнутая позонная схема расчёта и её верификация против компоновки в [`AREA_MODEL.md`](AREA_MODEL.md) (совпадение точное, 23 618 м²). ([Parcel+Post Expo](https://parcelandpostexpo.com/exhibitor-news/cross-belt-sorters-how-to-spec-throughput-footprint-and-parcel-size))
- **Качество:** read-rate 99,5%+, divert accuracy <0,05% у Tier-1. Наши p_misload 0,3% в 6× консервативнее эталона — защищаемо «с запасом», дать сценарий чувствительности.

---

## 5. Готовые к вставке в отчёт формулировки

1. «ρ_gate = 12,37/(24·0,5) = 1,031 > 1; a = 24,74 Эрланга > c = 24 ⇒ у M/M/c нет стационарного режима, очередь растёт со скоростью (λ−c·μ) ≈ 0,37 маш/ч (~4–5 машин за смену).»
2. «Ровно 100% ворот при μ_fill ≈ 24,7; μ_fill=26 → ≈95% (запас).»
3. «Постоянное время цикла автомата не косметика: по П.-Х. детерминированное обслуживание даёт вдвое меньшую очередь (~16 против ~33 на линию при ρ_sort≈0,97).»
4. «ρ_sort = 95 000/(10·9 780) = 0,971; рециркуляция выталкивает к ~100% — сортер критически чувствителен к доступности 97,8%.»
5. «Горячий скат ~950 шт/ч против ~59 у холодного (×16); определяющей является производительность съёма на горячих скатах.»
6. «По Литтлу W = L/λ ≈ 16 мин при 50 палетах и λ=185/ч; ёмкость 100 палет = 32 мин потока.»
7. «Метрики — после warm-up (Уэлч), среднее по ≥5 репликам с 95% CI (`analytics/replicate.py`); верификация (балансы, кросс-чек площади) отделена от валидации по Sargent.»
8. «Порог автоматизации ~4 000 отпр/ч; при 100 000 (×25) автоматизация обязательна — подкрепляет ~1050→~60 чел.»

---

## Источники

Валидация: [Sargent](https://simulation.tudelft.nl/SEN9110/termpapers/vva/Sargent_2012_JOS_1-13_Verification%20and%20validation%20of%20simulation%20models.pdf) · [WSC2010](https://www.informs-sim.org/wsc10papers/016.pdf) · [Welch/warm-up](https://rossetti.github.io/RossettiArenaBook/statistical-analysis-techniques-for-warmup-detection.html) · [Warwick warm-up](https://warwick.ac.uk/fac/soc/wbs/projects/autosimoa/current_work/website_warmup_methods_total_doc.pdf) · [Law 1977](https://onlinelibrary.wiley.com/doi/10.1002/nav.3800240414) · [автоподбор реплик](https://link.springer.com/article/10.1057/jors.2009.121) · [Onggo output analysis](https://people.cs.nott.ac.uk/pszps/biss2013/resources/BISS_Lec30.pdf)
Очереди: [Little's Law](http://www.columbia.edu/~ww2040/4615S15/Lec_3_Little's_Law.pdf) · [Little 50y](https://people.cs.umass.edu/~emery/classes/cmpsci691st/readings/OS/Littles-Law-50-Years-Later.pdf) · [M/M/c](https://metricgate.com/docs/queueing-theory/) · [Erlang-C конспект](https://emunix.emich.edu/~aross15/math419/chapter8queueing.pdf)
Модели: [AnyLogic](https://www.anylogic.com/resources/case-studies/maximizing-throughput-of-a-parcel-sorting-system-by-using-simulation/) · [arXiv 2111.07520](https://arxiv.org/pdf/2111.07520) · [Control Eng.](https://www.sciencedirect.com/science/article/abs/pii/S0967066108002013) · [postal sorting sim](https://www.researchgate.net/publication/236222398_A_simulation_study_of_automating_parcel_sorting_in_postal_industry) · [arXiv 2503.09755](https://arxiv.org/pdf/2503.09755)
Отрасль: [Intralox](https://www.intralox.com/media/news/navigating-the-building-blocks-of-automation-in-parcel-sortation) · [PeakLogix](https://peaklogix.com/sortation-systems-101-matching-the-right-technology-to-your-throughput/) · [RKSort](https://www.rksort.com/cross-belt-sorter-buying-guide/) · [SmartLoadingHub metrics](https://www.smartloadinghub.com/insights/conveyor-sort/cross-belt-sorter-performance-metrics-that-matter/) · [SmartLoadingHub cost](https://www.smartloadinghub.com/insights/conveyor-sort/breaking-down-sortation-system-cost-parcel/) · [Parcel+Post Expo](https://parcelandpostexpo.com/exhibitor-news/cross-belt-sorters-how-to-spec-throughput-footprint-and-parcel-size)
