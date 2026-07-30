# Презентации (видео)

Две озвученные видео-презентации проекта, сгенерированные автоматически.

> **Важно:** это питчи о ходе работ, а **не** обязательная по условию задачи
> видеодемонстрация работы модели. Демо-ролик (≤7 мин) записывается по сценарию
> [`doc/VIDEO_SCRIPT.md`](../doc/VIDEO_SCRIPT.md).

| Файл | О чём | Длительность |
|------|-------|--------------|
| `done.mp4` | **Что уже сделано** в проекте | ~2:23 |
| `plan.mp4` | **План на оставшиеся 5 дней** | ~2:31 |

Слайды 1920×1080, русская озвучка (нейросетевой TTS **Piper**, голос `ru_RU-dmitri-medium`),
субтитры-подписи в нижней части кадра.

## Как пересобрать

```bash
python3 gen.py        # генерирует build/<deck>/slideNN.html + slideNN.txt (текст озвучки)
./build.sh            # рендер PNG (headless Chrome) → озвучка (Piper) → сборка MP4 (ffmpeg)
```

Требуется: `google-chrome`, `ffmpeg` и Piper с русским голосом. Piper и голос
весят много и в репозиторий не кладутся — скачиваются один раз в каталог
`presentation/tools/` (он в `.gitignore`); `build.sh` ищет их именно там и при
отсутствии печатает подсказку. Разовая установка:

```bash
cd presentation && mkdir -p tools/voices && cd tools

# piper бинарь -> tools/piper/piper
curl -sSL -o piper.tar.gz \
  https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_linux_x86_64.tar.gz
tar xzf piper.tar.gz && rm piper.tar.gz

# русский голос -> tools/voices/
base=https://huggingface.co/rhasspy/piper-voices/resolve/main/ru/ru_RU/dmitri/medium
curl -sSL -o voices/ru_RU-dmitri-medium.onnx      $base/ru_RU-dmitri-medium.onnx
curl -sSL -o voices/ru_RU-dmitri-medium.onnx.json $base/ru_RU-dmitri-medium.onnx.json
```

Если инструменты уже лежат в другом месте, путь задаётся переменными окружения
(правка скрипта не нужна):

```bash
TOOLS=/path/to/dir ./build.sh                       # ожидает piper/piper и voices/*.onnx внутри
PIPER=/path/to/piper VOICE=/path/to/voice.onnx ./build.sh
CHROME=chromium ./build.sh                          # другой браузер для рендера слайдов
```

## Как редактировать

Весь текст (заголовки, буллеты, **текст озвучки**) — в `gen.py`, словари `DONE` и `PLAN`.
Меняете текст → `python3 gen.py && ./build.sh`. Тайминг слайдов подстраивается под длину озвучки автоматически.

## Структура

- `gen.py` — контент + вёрстка слайдов (один файл, весь CSS внутри)
- `build.sh` — конвейер рендера/озвучки/сборки
- `build/<deck>/` — промежуточные файлы (HTML, PNG, WAV, per-slide MP4) — можно удалять
- `done.mp4`, `plan.mp4` — итоговые видео
