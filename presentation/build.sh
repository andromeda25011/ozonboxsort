#!/usr/bin/env bash
# Render slides -> PNG (headless chrome), synth RU voice (piper), assemble MP4.
# Usage: ./build.sh          (builds both decks: done.mp4, plan.mp4)
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"

# Piper (TTS) and the Russian voice are large downloads, so they live outside
# the repo. Point TOOLS at the directory holding them, or export PIPER/VOICE
# directly. See README.md for the one-time download commands.
#   TOOLS/
#     piper/piper                        <- binary (+ its .so files)
#     voices/ru_RU-dmitri-medium.onnx    <- voice (+ .onnx.json)
TOOLS="${TOOLS:-$HERE/tools}"
PIPER="${PIPER:-$TOOLS/piper/piper}"
VOICE="${VOICE:-$TOOLS/voices/ru_RU-dmitri-medium.onnx}"
CHROME="${CHROME:-google-chrome}"
export LD_LIBRARY_PATH="$(dirname "$PIPER")${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

for tool in "$PIPER" "$VOICE"; do
    [ -e "$tool" ] || { echo "ERROR: not found: $tool
Set TOOLS=/path/to/dir (expects piper/piper and voices/*.onnx inside),
or set PIPER=/path/to/piper and VOICE=/path/to/voice.onnx explicitly.
Download instructions: presentation/README.md" >&2; exit 1; }
done
command -v "$CHROME" >/dev/null || { echo "ERROR: '$CHROME' not found; set CHROME=/path/to/chrome" >&2; exit 1; }
command -v ffmpeg >/dev/null || { echo "ERROR: ffmpeg not found" >&2; exit 1; }

build_deck() {
  local deck="$1"; local dir="$HERE/build/$deck"
  local list="$dir/concat.txt"; : > "$list"
  echo "=== deck: $deck ==="
  for html in "$dir"/slide*.html; do
    local n; n="$(basename "$html" .html)"
    local png="$dir/$n.png" wav="$dir/$n.wav" mp4="$dir/$n.mp4" txt="$dir/$n.txt"
    # 1. slide -> PNG
    $CHROME --headless=new --no-sandbox --disable-gpu --hide-scrollbars \
      --force-device-scale-factor=1 --window-size=1920,1080 \
      --screenshot="$png" "file://$html" >/dev/null 2>&1
    # 2. narration -> WAV. Prefer a pre-generated Qwen3-TTS clip if present
    #    (slideNN.qwen.wav next to the slide); otherwise fall back to Piper.
    local qwav="$dir/$n.qwen.wav"
    if [ -s "$qwav" ]; then
      cp "$qwav" "$wav"
    else
      "$PIPER" --model "$VOICE" --length_scale 1.05 --output_file "$wav" < "$txt" >/dev/null 2>&1
    fi
    # 3. still image + audio (0.4s lead-in, 0.8s tail) -> per-slide MP4
    ffmpeg -y -loglevel error -loop 1 -i "$png" -i "$wav" \
      -filter_complex "[1:a]adelay=400|400,apad=pad_dur=0.8,aresample=48000[a]" \
      -map 0:v -map "[a]" -c:v libx264 -preset medium -tune stillimage \
      -pix_fmt yuv420p -r 30 -c:a aac -b:a 160k -shortest "$mp4"
    echo "file '$mp4'" >> "$list"
    printf '  %s  ' "$n"; ffprobe -v error -show_entries format=duration -of csv=p=0 "$mp4"
  done
  # 4. concat -> final
  ffmpeg -y -loglevel error -f concat -safe 0 -i "$list" -c copy "$HERE/$deck.mp4"
  local dur; dur="$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$HERE/$deck.mp4")"
  echo ">>> $HERE/$deck.mp4  total=${dur}s"
}

build_deck done
build_deck plan
echo "DONE"
ls -la "$HERE"/*.mp4
