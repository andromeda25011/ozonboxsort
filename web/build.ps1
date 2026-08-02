# Builds the browser (WASM) bundle into web\dist. Windows counterpart of
# build.sh: same steps, same output, run as:
#
#   powershell -ExecutionPolicy Bypass -File web\build.ps1
#
# A PowerShell script rather than bash-under-Windows because Git Bash mangles
# the Windows path it is handed ("C:\...\build.sh" arrives as "C:Usersbuild.sh"),
# and because cargo and wasm-bindgen are native Windows executables anyway.
#
# Kept to plain ASCII on purpose: Windows PowerShell 5.1 reads a .ps1 without a
# BOM in the system codepage, so a stray em-dash arrives as mojibake and the
# parser dies on the quote it lands in.
#
# Output: web\dist\{index.html, ozonboxsort.js, ozonboxsort_bg.wasm, assets\}
# Serve it over HTTP. Opening index.html via file:// fails the module fetch.

[CmdletBinding()]
param(
    # web: size-optimised, symbols stripped (see [profile.web] in Cargo.toml)
    # release / debug: the usual cargo profiles
    # Not $Profile: that is an automatic PowerShell variable holding the path to
    # the user's profile script, and shadowing it makes debugging confusing.
    [ValidateSet('web', 'release', 'debug')]
    [string]$BuildProfile = 'web'
)

$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $here
$dist = Join-Path $here 'dist'

function Fail($message, $hint) {
    Write-Host $message -ForegroundColor Red
    if ($hint) { Write-Host "  $hint" -ForegroundColor Yellow }
    exit 1
}

# wasm-bindgen-cli must match the wasm-bindgen crate version in Cargo.lock, or
# the generated glue and the wasm disagree about the ABI, which fails in the
# browser, long after the build looked fine.
$lock = Get-Content (Join-Path $root 'Cargo.lock')
$want = $null
for ($i = 0; $i -lt $lock.Count; $i++) {
    if ($lock[$i] -eq 'name = "wasm-bindgen"') {
        $want = ($lock[$i + 1] -replace '.*"(.+)".*', '$1')
        break
    }
}
if (-not $want) { Fail 'Could not read the wasm-bindgen version from Cargo.lock.' }

if (-not (Get-Command wasm-bindgen -ErrorAction SilentlyContinue)) {
    Fail 'wasm-bindgen not found. Install the matching version:' `
         "cargo install wasm-bindgen-cli --version $want"
}
$have = (wasm-bindgen --version).Split(' ')[1]
if ($have -ne $want) {
    Fail "wasm-bindgen $have installed, but Cargo.lock pins $want." `
         "cargo install wasm-bindgen-cli --version $want"
}

# The wasm target is a separate rustup component; without it cargo fails with a
# message about a missing core, which does not point at the cause.
$targets = rustup target list --installed
if ($targets -notcontains 'wasm32-unknown-unknown') {
    Fail 'The wasm32-unknown-unknown target is not installed.' `
         'rustup target add wasm32-unknown-unknown'
}

switch ($BuildProfile) {
    'web'     { $cargoFlags = @('--profile', 'web'); $targetDir = 'web' }
    'release' { $cargoFlags = @('--release');        $targetDir = 'release' }
    'debug'   { $cargoFlags = @();                   $targetDir = 'debug' }
}

Write-Host "==> cargo build --target wasm32-unknown-unknown ($BuildProfile)"
cargo build -p ozonboxsort --target wasm32-unknown-unknown @cargoFlags
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '==> wasm-bindgen'
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Path $dist | Out-Null
$wasmIn = Join-Path $root "target\wasm32-unknown-unknown\$targetDir\ozonboxsort.wasm"
wasm-bindgen --target web --no-typescript --out-dir $dist --out-name ozonboxsort $wasmIn
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# wasm-opt halves the binary (52 MB to 26 MB on this project) and the browser
# fetches every byte of it. Optional so the build still works without it, but
# say what it costs rather than shipping twice the download in silence.
$wasmOut = Join-Path $dist 'ozonboxsort_bg.wasm'
if (Get-Command wasm-opt -ErrorAction SilentlyContinue) {
    Write-Host '==> wasm-opt -Os'
    $opt = Join-Path $dist 'ozonboxsort_bg.opt.wasm'
    wasm-opt -Os --strip-debug --strip-producers $wasmOut -o $opt
    if ($LASTEXITCODE -eq 0) { Move-Item -Force $opt $wasmOut }
} else {
    Write-Host '==> wasm-opt not found: bundle will be about twice the size' -ForegroundColor Yellow
    Write-Host '    cargo install wasm-opt --version 0.116.1' -ForegroundColor Yellow
}

Write-Host '==> assets + page'
Copy-Item (Join-Path $here 'index.html') (Join-Path $dist 'index.html')
# Bevy fetches assets relative to the page (see assets::assets_path under wasm32).
Copy-Item -Recurse (Join-Path $root 'src\assets') (Join-Path $dist 'assets')

$sizeMb = [math]::Round((Get-Item $wasmOut).Length / 1MB, 1)
Write-Host ''
Write-Host "Bundle ready: $dist"
Write-Host "  wasm $sizeMb MB on disk; serve it with gzip/brotli on, about a third over the wire."
Write-Host "Serve it, e.g.:  python -m http.server -d `"$dist`" 8080"
Write-Host ''
Write-Host "Note: python's http.server does NOT gzip. For a realistic first-load time"
Write-Host 'use a server with compression enabled (IIS, nginx, caddy, most static hosts).'
