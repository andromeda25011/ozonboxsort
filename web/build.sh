#!/usr/bin/env bash
# Builds the browser (WASM) bundle into web/dist.
#
# Output: web/dist/{index.html, ozonboxsort.js, ozonboxsort_bg.wasm, assets/}
# Serve it over HTTP — opening index.html via file:// fails the module fetch.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/.." && pwd)"
dist="$here/dist"

# wasm-bindgen-cli must match the wasm-bindgen crate version in Cargo.lock,
# otherwise the generated glue and the wasm disagree about the ABI.
want="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/[",]/,""); print $3; exit}' "$root/Cargo.lock")"
if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "wasm-bindgen not found. Install the matching version:" >&2
  echo "  cargo install wasm-bindgen-cli --version $want" >&2
  exit 1
fi
have="$(wasm-bindgen --version | awk '{print $2}')"
if [ "$have" != "$want" ]; then
  echo "wasm-bindgen $have installed, but Cargo.lock pins $want." >&2
  echo "  cargo install wasm-bindgen-cli --version $want" >&2
  exit 1
fi

# The wasm target is a separate rustup component; without it cargo fails with a
# message about a missing core, which does not point at the cause.
#
# Ask the rustc that cargo will actually use, by looking for the target's std in
# its own sysroot. "rustup target list --installed" answers for the *active*
# toolchain, which is not necessarily the one building: with several toolchains
# installed, "rustup target add" and the check can both report success while
# cargo compiles with a different rustc that has no wasm std.
sysroot="$(rustc --print sysroot)"
if [ ! -d "$sysroot/lib/rustlib/wasm32-unknown-unknown" ]; then
  echo "This rustc has no wasm32-unknown-unknown std:" >&2
  echo "  $(rustc -vV | sed -n 's/^host: /host /p'), sysroot $sysroot" >&2
  echo "Install the target for this toolchain specifically:" >&2
  echo "  rustup target add wasm32-unknown-unknown --toolchain \"\$(rustup show active-toolchain | cut -d' ' -f1)\"" >&2
  exit 1
fi

profile="${1:-web}"
case "$profile" in
  # Size-optimised, symbols stripped — see [profile.web] in the root Cargo.toml.
  web)     cargo_flags=(--profile web); target_dir="web"     ;;
  release) cargo_flags=(--release);     target_dir="release" ;;
  debug)   cargo_flags=();              target_dir="debug"   ;;
  *) echo "usage: $0 [web|release|debug]" >&2; exit 2 ;;
esac

echo "==> cargo build --target wasm32-unknown-unknown ($profile)"
cargo build -p ozonboxsort --target wasm32-unknown-unknown "${cargo_flags[@]}"

echo "==> wasm-bindgen"
rm -rf "$dist"
mkdir -p "$dist"
wasm-bindgen \
  --target web \
  --no-typescript \
  --out-dir "$dist" \
  --out-name ozonboxsort \
  "$root/target/wasm32-unknown-unknown/$target_dir/ozonboxsort.wasm"

echo "==> assets + page"
# wasm-opt halves the binary: 52M -> 25M on this project, and the browser has
# to fetch every byte of it. Optional so the build still works without it, but
# say what it costs rather than shipping twice the download in silence.
if command -v wasm-opt >/dev/null 2>&1; then
  echo "==> wasm-opt -Os"
  wasm-opt -Os --strip-debug --strip-producers \
    "$dist/ozonboxsort_bg.wasm" -o "$dist/ozonboxsort_bg.opt.wasm"
  mv "$dist/ozonboxsort_bg.opt.wasm" "$dist/ozonboxsort_bg.wasm"
else
  echo "==> wasm-opt not found — bundle will be about twice the size" >&2
  echo "    cargo install wasm-opt --version 0.116.1" >&2
fi

cp "$here/index.html" "$dist/index.html"
# Bevy fetches assets relative to the page (see assets::assets_path under wasm32).
cp -r "$root/src/assets" "$dist/assets"

size="$(du -h "$dist/ozonboxsort_bg.wasm" | cut -f1)"
gz="$(gzip -9 -c "$dist/ozonboxsort_bg.wasm" | wc -c | awk '{printf "%.0fM", $1/1048576}')"
echo
echo "Bundle ready: $dist"
echo "  wasm $size on disk, ~$gz over the wire (serve it with gzip/brotli on)."
echo "Serve it, e.g.:  python3 -m http.server -d $dist 8080"
echo
echo "Note: python's http.server does NOT gzip. For a realistic first-load time"
echo "use a server with compression enabled (nginx, caddy, most static hosts)."
