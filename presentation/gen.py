#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Generate 1920x1080 slide HTML + narration text for the two pitch videos.
Run:  python3 gen.py   ->  build/<deck>/slideNN.html + slideNN.txt
Then build.sh renders PNG (headless chrome), synth voice (piper), assembles MP4.
"""
import os, json, html

OUT = os.path.join(os.path.dirname(__file__), "build")

# ---------------------------------------------------------------- design ----
CSS = r"""
* { margin:0; padding:0; box-sizing:border-box; }
html,body { width:1920px; height:1080px; overflow:hidden;
  font-family:'DejaVu Sans','Noto Sans',sans-serif; color:#eaf1ff; }
body {
  background:
    radial-gradient(1200px 800px at 82% 12%, rgba(47,107,255,.28), transparent 60%),
    radial-gradient(1000px 700px at 10% 95%, rgba(79,209,224,.14), transparent 55%),
    linear-gradient(140deg,#061436 0%, #0a2160 55%, #0b2f7a 100%);
  position:relative;
}
.frame { position:absolute; inset:0; padding:92px 104px 0 104px; display:flex; flex-direction:column; }
.kicker { display:flex; align-items:center; gap:18px; font-size:25px; letter-spacing:.32em;
  text-transform:uppercase; color:#9fc0ff; font-weight:700; }
.logo { display:inline-grid; grid-template-columns:repeat(3,14px); grid-auto-rows:14px; gap:5px; }
.logo i { background:#2f6bff; border-radius:3px; }
.logo i:nth-child(2){ background:#4fd1e0; } .logo i:nth-child(3){ background:#7a8cff; }
.logo i:nth-child(4){ background:#4fd1e0; } .logo i:nth-child(7){ background:#7a8cff; }
h1 { font-size:82px; line-height:1.04; font-weight:800; letter-spacing:-.01em; margin-top:30px; }
h1 .accent { color:#4fd1e0; }
.sub { font-size:38px; color:#c7d6f5; margin-top:26px; font-weight:400; line-height:1.28; max-width:1500px; }
.h2 { font-size:64px; font-weight:800; letter-spacing:-.01em; line-height:1.06; }
.body { flex:1; display:flex; flex-direction:column; justify-content:center; }
.after-h2 { margin-top:56px; }
ul.bul { list-style:none; display:flex; flex-direction:column; gap:30px; }
ul.bul.two { display:grid; grid-template-columns:1fr 1fr; gap:26px 70px; }
ul.bul li { font-size:41px; line-height:1.24; display:flex; gap:26px; align-items:flex-start; color:#e9f0ff; }
ul.bul li::before { content:''; flex:0 0 auto; width:20px; height:20px; margin-top:14px;
  background:#2f6bff; border-radius:5px; box-shadow:0 0 0 6px rgba(47,107,255,.16); }
ul.bul li b { color:#fff; font-weight:800; }
ul.bul li .c { color:#4fd1e0; font-weight:800; }
/* stat blocks */
.stats { display:flex; gap:56px; }
.stat { flex:1; background:rgba(255,255,255,.045); border:1px solid rgba(120,160,255,.22);
  border-radius:26px; padding:52px 54px; }
.stat .num { font-size:96px; font-weight:800; color:#4fd1e0; line-height:1; letter-spacing:-.02em; }
.stat .lab { font-size:37px; color:#d7e2fb; margin-top:22px; line-height:1.25; }
.stat.warn .num { color:#ffb347; }
/* coverage grid */
.big { font-size:120px; font-weight:800; color:#4fd1e0; letter-spacing:-.02em; }
.big small { font-size:46px; color:#c7d6f5; font-weight:600; }
.chips { display:flex; flex-wrap:wrap; gap:16px 16px; margin-top:44px; max-width:1620px; }
.chip { font-size:30px; padding:14px 26px; border-radius:999px; background:rgba(47,107,255,.16);
  border:1px solid rgba(120,160,255,.30); color:#dfe9ff; }
/* bars */
.bars { display:flex; flex-direction:column; gap:34px; max-width:1640px; }
.bar { display:flex; align-items:center; gap:34px; }
.bar .name { width:560px; font-size:38px; color:#e9f0ff; }
.bar .track { flex:1; height:40px; background:rgba(255,255,255,.07); border-radius:12px; overflow:hidden; }
.bar .fill { height:100%; border-radius:12px; background:linear-gradient(90deg,#2f6bff,#4fd1e0); }
.bar.neg .fill { background:linear-gradient(90deg,#ff7a59,#ffb347); }
.bar .tag { width:210px; font-size:30px; color:#b9c9ee; }
/* timeline */
.tl { display:flex; flex-direction:column; gap:24px; }
.tl .row { display:flex; align-items:center; gap:32px; }
.tl .day { flex:0 0 auto; width:190px; font-size:38px; font-weight:800; color:#4fd1e0; }
.tl .task { font-size:39px; color:#e9f0ff; }
.tl .row::before { content:''; width:16px; height:16px; border-radius:50%; background:#2f6bff;
  box-shadow:0 0 0 6px rgba(47,107,255,.18); flex:0 0 auto; }
/* footer + caption */
.foot { position:absolute; left:104px; bottom:236px; font-size:27px; color:#8fa8d8; }
.pill { position:absolute; right:104px; top:96px; font-size:27px; color:#9fc0ff;
  border:1px solid rgba(120,160,255,.35); border-radius:999px; padding:12px 26px; letter-spacing:.04em; }
.caption { position:absolute; left:0; right:0; bottom:0; min-height:176px;
  background:linear-gradient(180deg, rgba(3,10,28,0) 0%, rgba(3,10,28,.78) 34%);
  display:flex; align-items:center; padding:40px 104px 44px; }
.caption p { font-size:31px; line-height:1.34; color:#eef4ff; max-width:1720px; }
.progress { position:absolute; left:0; bottom:0; height:8px; background:#4fd1e0; }
"""

def esc(s): return html.escape(s, quote=False)

def render(slide, idx, total, deck_tag):
    layout = slide["layout"]
    kicker = slide.get("kicker", deck_tag)
    pill = slide.get("pill", "")
    cap = slide["narration"]
    inner = ""
    if layout == "title":
        inner = f"""
        <div class="body">
          <h1>{slide['title']}</h1>
          <div class="sub">{slide['sub']}</div>
        </div>
        <div class="foot">{slide.get('foot','')}</div>"""
    elif layout == "bullets":
        cls = "two" if slide.get("two") else ""
        lis = "".join(f"<li>{b}</li>" for b in slide["bullets"])
        inner = f"""
        <div class="body">
          <div class="h2">{slide['title']}</div>
          <ul class="bul {cls} after-h2">{lis}</ul>
        </div>"""
    elif layout == "coverage":
        chips = "".join(f'<span class="chip">{c}</span>' for c in slide["chips"])
        inner = f"""
        <div class="body">
          <div class="h2">{slide['title']}</div>
          <div class="after-h2 big">{slide['big']} <small>{slide['bigsub']}</small></div>
          <div class="chips">{chips}</div>
        </div>"""
    elif layout == "stat2":
        cards = ""
        for s in slide["stats"]:
            cards += f'<div class="stat {s.get("cls","")}"><div class="num">{s["num"]}</div><div class="lab">{s["lab"]}</div></div>'
        inner = f"""
        <div class="body">
          <div class="h2">{slide['title']}</div>
          <div class="stats after-h2">{cards}</div>
        </div>"""
    elif layout == "bars":
        rows = ""
        for b in slide["bars"]:
            neg = "neg" if b.get("neg") else ""
            rows += f'<div class="bar {neg}"><div class="name">{b["name"]}</div><div class="track"><div class="fill" style="width:{b["pct"]}%"></div></div><div class="tag">{b.get("tag","")}</div></div>'
        inner = f"""
        <div class="body">
          <div class="h2">{slide['title']}</div>
          <div class="bars after-h2">{rows}</div>
        </div>"""
    elif layout == "timeline":
        rows = ""
        for r in slide["rows"]:
            rows += f'<div class="row"><div class="day">{r["day"]}</div><div class="task">{r["task"]}</div></div>'
        inner = f"""
        <div class="body">
          <div class="h2">{slide['title']}</div>
          <div class="tl after-h2">{rows}</div>
        </div>"""

    pill_html = f'<div class="pill">{pill}</div>' if pill else ""
    prog = int(idx/total*1920)
    return f"""<!doctype html><html><head><meta charset="utf-8"><style>{CSS}</style></head>
<body><div class="frame">
  <div class="kicker"><span class="logo"><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i><i></i></span>{esc(kicker)}</div>
  {pill_html}
  {inner}
</div>
<div class="caption"><p>{esc(cap)}</p></div>
<div class="progress" style="width:{prog}px"></div>
</body></html>"""

# ------------------------------------------------------------------ decks ----
DONE = {
 "tag":"Трек 1 · Имитационная модель СЦ",
 "slides":[
  {"layout":"title","pill":"Видео 1 / 2",
   "title":'ozonboxsort:<br><span class="accent">что уже сделано</span>',
   "sub":"Сортировочный центр на 100 000 товаров/час — собственная дискретно-событийная модель",
   "foot":"GitHub: Doumor/ozonboxsort · движок на Rust + визуализация Bevy",
   "narration":"Проект ozonboxsort. В этом видео — что уже сделано. Мы построили собственную имитационную, дискретно-событийную модель сортировочного центра на сто тысяч товаров в час."},

  {"layout":"bullets","title":"Задача и наш подход","two":False,
   "bullets":[
     'Вход: <b>100 000 товаров/час</b>, <b>400 направлений</b>, <b>24 ворот</b> отгрузки',
     'Товары приходят в КТЯ, на выходе — переупаковка по направлениям',
     'Моделируем <b>всю систему целиком</b>, а не одну операцию сортировки',
     'Подход: <span class="c">собственный движок DES на Rust</span> + визуализация Bevy'],
   "narration":"Задача — не одна операция сортировки, а вся система целиком: приёмка, транспортировка, сортировка, упаковка и отгрузка. Мы выбрали собственную программную реализацию — дискретно-событийный движок на языке Rust и визуализацию на Bevy."},

  {"layout":"coverage","title":"Полнота процессов — почти всё покрыто",
   "big":"24 / 27","bigsub":"обязательных процессов смоделированы как живые механизмы",
   "chips":["приёмка","депаллетизация","снятие плёнки","вскрытие КТЯ","инфид","сингулятор",
     "сканер + весогабарит","рециркуляция noread","автосортировка","nonsort","роллкейджи",
     "оборотная тара 80/20","брак + новые короба","контроль заполнения","заклейка",
     "палетизация","буфер отгрузки","24 ворот"],
   "narration":"По полноте процессов модель почти максимальна. Двадцать четыре из двадцати семи обязательных процессов реализованы как живые механизмы: приёмка, депаллетизация, вскрытие тары, подача на инфид, сингуляция, сканирование, рециркуляция, автосортировка, поток нонсорт, оборотная тара, брак и новые короба, палетизация и ворота отгрузки."},

  {"layout":"bullets","title":"Не блок-схема, а реальные траектории","two":False,
   "bullets":[
     'Пространственный <b>грид</b>: конвейеры, маршрутизация BFS, тайлы участков',
     'Петля <b>рециркуляции</b> для непрочитанных штрихкодов',
     'Заторы конвейера — через <b>MTBF / MTTR</b> (доступность ≈ 98%)',
     'Потоки <span class="c">связаны</span>: дефицит тары останавливает сортер, переполнение ската → второй круг'],
   "narration":"Ключевое отличие — это не блок-схема, а пространственная модель с реальными траекториями. Товары едут по конвейерам, непрочитанные коробки уходят в петлю рециркуляции, заторы описаны средним временем между отказами. Участки связаны: дефицит тары останавливает сортер, а переполнение ската отправляет товар на второй круг."},

  {"layout":"stat2","title":"Ядро: автосортировка по 400 направлениям",
   "stats":[
     {"num":"10 × 10k","lab":"сортеров по 10 000 товаров/ч; эффективно ≈ 9 780/ч с учётом отказов"},
     {"num":"misload · fall · noread","lab":"редкие ошибки воспроизводятся; скат переполнен → товар на второй круг"}],
   "narration":"Ядро — автосортировка. Десять сортеров по десять тысяч товаров в час, с учётом доступности — около девяти тысяч восьмисот. Модель воспроизводит редкие ошибки: сброс не в ту ячейку, падение с ленты и нечтение кода."},

  {"layout":"stat2","title":"Два главных результата модели",
   "stats":[
     {"num":"≈ 103%","lab":"загрузка ворот отгрузки — найденное узкое место, очередь машин растёт","cls":"warn"},
     {"num":"~55–60","lab":"человек в смену против ~1050 при полностью ручном режиме"}],
   "narration":"Модель уже даёт два сильных результата. Первый — найдено узкое место: ворота отгрузки загружены примерно на сто три процента, и очередь машин растёт. Второй — уровень автоматизации: наша схема закрывает поток силами примерно пятидесяти-шестидесяти человек против тысячи с лишним при ручном режиме."},

  {"layout":"bullets","title":"Модель работает и проверяема","two":False,
   "bullets":[
     'Безоконный режим <b>bench</b> — полный поток <b>100 000/ч</b> без окна',
     'Детерминизм по <b>seed</b> — прогоны воспроизводимы',
     '<span class="c">67 автотестов</span> проходят',
     'Метрики: spawned / sorted / delivered / nonsort / scrap / noread …'],
   "narration":"Модель не только рисуется, но и считается. Безоконный режим bench прогоняет полный поток сто тысяч товаров в час, результат детерминирован по зерну генератора и воспроизводим. Шестьдесят семь автотестов проходят, и по всей системе собираются метрики."},

  {"layout":"title",
   "title":'Итог: <span class="accent">сильное ядро</span> модели',
   "sub":"Осталось упаковать результаты под критерии оценки — об этом во втором видео",
   "foot":"Далее: план на оставшиеся 5 дней",
   "narration":"Итог: у нас сильное, связное ядро имитационной модели. Что осталось сделать за пять дней — во втором видео."},
 ]}

PLAN = {
 "tag":"Трек 1 · План работ",
 "slides":[
  {"layout":"title","pill":"Видео 2 / 2",
   "title":'План на оставшиеся<br><span class="accent">5 дней</span>',
   "sub":"Как поднять оценку с ~65 до ~95+ баллов, не переписывая ядро модели",
   "foot":"Модель готова — баллы теряем в упаковке, а не в моделировании",
   "narration":"Второе видео — план на оставшиеся пять дней. Модель готова, и баллы мы теряем не в моделировании, а в упаковке. Цель — поднять оценку примерно с шестидесяти пяти до девяноста пяти и выше."},

  {"layout":"bars","title":"Где мы теряем баллы",
   "bars":[
     {"name":"Полнота процессов и модель","pct":92,"tag":"защищаем"},
     {"name":"Площадь центра (м²)","pct":35,"neg":True,"tag":"не считается"},
     {"name":"Аналитика и метрики","pct":36,"neg":True,"tag":"главный резерв"},
     {"name":"Воспроизводимость","pct":30,"neg":True,"tag":"риск"}],
   "narration":"Разбор по критериям показывает: полнота процессов и глубина модели почти на максимуме — их надо защищать. А теряем мы на трёх дешёвых вещах: не посчитана площадь центра, слабо показаны метрики и аналитика, и есть риск с воспроизводимостью."},

  {"layout":"bullets","title":"Риск №1 — Rust нет в списке ПО","two":False,
   "bullets":[
     'Проверка идёт на <b>сервере организаторов</b> с фиксированным софтом',
     'Решение: <span class="c">Docker</span> с зафиксированным тулчейном и офлайн-сборкой',
     'Точка проверки — <b>headless CLI</b>, результаты в <b>CSV/JSON</b>',
     'Готовый бинарник (musl) как запасной вариант · Docker в списке разрешён'],
   "narration":"Самый серьёзный риск: Rust и Bevy не входят в список разрешённого софта, а проверка идёт на сервере организаторов. Решение — Docker с зафиксированным тулчейном и офлайн-сборкой, безоконный CLI как официальная точка проверки, вывод в CSV и готовый бинарник как запасной вариант. Docker в списке разрешён."},

  {"layout":"bullets","title":"Обязательное видео на 7 минут","two":False,
   "bullets":[
     'Видеодемонстрация — <b>обязательный</b> элемент сдачи',
     'Структура по регламенту: команда → задача → модель → метрики → стек → ограничения',
     'Показать <b>оба режима честно</b>: GUI в масштабе 1/64 и headless на 100 000/ч'],
   "narration":"Отдельный обязательный пункт — видеодемонстрация работы модели, не более семи минут. Собираем её по рекомендованной структуре и честно показываем оба режима: интерактивный в масштабе один к шестидесяти четырём и полный безоконный на сто тысяч в час."},

  {"layout":"bullets","title":"Посчитать и заявить площадь","two":False,
   "bullets":[
     'Ориентир задачи: <b>20 000–24 000 м²</b>; меньше — больше баллов',
     'У нас ≈ <span class="c">17 800 м²</span> — это выигрыш, но его надо показать',
     'Посчитать по зонам (приёмка / сортировка / отгрузка / буферы) и вывести в отчёт',
     'Придать планировке реалистичную форму здания'],
   "narration":"Дальше — площадь. Ориентир задачи — от двадцати до двадцати четырёх тысяч квадратных метров, а меньшая площадь даёт больше баллов. У нас выходит около семнадцати тысяч восьмисот — это выигрыш, но его надо посчитать по зонам, вывести в отчёт и придать планировке реалистичную форму."},

  {"layout":"bullets","title":"Аналитика — крупнейший резерв баллов","two":False,
   "bullets":[
     'Метрики <b>по каждой операции</b>, а не только по системе',
     'Интервалы: <b>1 мин · 1 час · 12 часов · 24 часа</b>',
     'Экспорт <b>CSV</b> и графики на pandas / matplotlib',
     '<span class="c">Данные уже собираются внутри</span> — осталось вывести наружу'],
   "narration":"Крупнейший резерв — аналитика. Нужны метрики по каждой операции, а не только по системе в целом, на интервалах в одну минуту, час, двенадцать и двадцать четыре часа, с экспортом в CSV и графиками. Важно: данные уже собираются внутри, их осталось только вывести наружу."},

  {"layout":"bullets","title":"Панели управления + отчёт","two":False,
   "bullets":[
     'Панель <b>слайдеров</b>: поток, доля nonsort, число сортеров, доступность',
     'Панель <b>узких мест</b>: топ перегруженных участков в реальном времени',
     'Отчёт в <b>PDF</b> на базе спецификации (уже готова ~80%)'],
   "narration":"Ещё две вещи. Панель слайдеров, чтобы прямо в модели менять поток, долю нонсорт и число сортеров — именно так ждут судьи. И панель узких мест с топом перегруженных участков. Плюс отчёт в PDF: спецификация уже покрывает процентов восемьдесят."},

  {"layout":"timeline","title":"План по дням",
   "rows":[
     {"day":"День 1","task":"Docker + офлайн-сборка · расчёт площади по зонам"},
     {"day":"День 2","task":"Метрики по операциям · интервалы 1м/1ч/12ч/24ч · CSV + графики"},
     {"day":"День 3","task":"Панель слайдеров · панель узких мест"},
     {"day":"День 4","task":"Отчёт PDF · запись 7-минутного видео"},
     {"day":"День 5","task":"Резерв · чистовой прогон проверки как у судей"}],
   "narration":"План по дням. День первый — Docker и площадь. День второй — метрики, интервалы и графики. День третий — панели параметров и узких мест. День четвёртый — отчёт и запись видео. День пятый — резерв и чистовой прогон проверки, как у судей. Погнали."},
 ]}

def build(deck, name):
    d = os.path.join(OUT, name); os.makedirs(d, exist_ok=True)
    slides = deck["slides"]; total = len(slides)
    manifest = []
    for i, s in enumerate(slides, 1):
        s.setdefault("kicker", deck["tag"])
        h = render(s, i, total, deck["tag"])
        hp = os.path.join(d, f"slide{i:02d}.html")
        tp = os.path.join(d, f"slide{i:02d}.txt")
        with open(hp, "w") as f: f.write(h)
        with open(tp, "w") as f: f.write(s["narration"])
        manifest.append({"i":i,"html":hp,"txt":tp,"narration":s["narration"]})
    with open(os.path.join(d,"manifest.json"),"w") as f: json.dump(manifest,f,ensure_ascii=False,indent=2)
    print(f"{name}: {total} slides -> {d}")

if __name__ == "__main__":
    build(DONE, "done")
    build(PLAN, "plan")
