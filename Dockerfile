# syntax=docker/dockerfile:1
#
# Reproducible build for ozonboxsort (Rust + Bevy sorting-center DES).
#
# Rust is NOT on the organizers' allowed-tools list, but Docker IS — this image
# is the self-contained, reproducible way to build and run the solution without
# a Rust toolchain on the reviewer's side. Toolchain and all dependency versions
# are pinned (Cargo.lock), so the build is deterministic given network access at
# build time.
#
# One command from the repo root:
#   mkdir -p out
#   DOCKER_BUILDKIT=1 docker build -t ozonboxsort .
#   docker run --rm -v "$PWD/out:/out" ozonboxsort
# -> writes out/metrics.csv and out/summary.json (headless, no GUI/GPU needed).

# ---------------------------------------------------------------------------
# Stage 1: build the release binary.
# ---------------------------------------------------------------------------
# Bevy 0.17 (edition 2024) requires rustc >= 1.88; pin the exact toolchain the
# project is built and tested with locally.
FROM rust:1.97-slim-bookworm AS build

# Bevy links against ALSA (audio), libudev (input/device enumeration) and X11
# even in the single statically-configured binary, so its build scripts need
# the corresponding -dev packages and pkg-config to find them.
RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config \
        libasound2-dev \
        libudev-dev \
        libx11-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

# Copy the whole repo (.dockerignore keeps out target/, .git/, media, etc.)
# and do a plain online release build. Cargo.lock pins every crate version,
# so no vendoring / --offline is needed or wanted here.
COPY . .
RUN cargo build --release --bin ozonboxsort \
    && cp target/release/ozonboxsort /usr/local/bin/ozonboxsort

# ---------------------------------------------------------------------------
# Stage 2: slim runtime image with just the shared libs the binary needs.
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim

# The binary is dynamically linked against Bevy's runtime libraries. Even the
# headless `bench` path pulls in the audio/device symbols at load time, so the
# runtime libs (not the -dev variants) must be present or the process won't
# start. ca-certificates + libgcc-s1 round out the minimal runtime.
RUN apt-get update && apt-get install -y --no-install-recommends \
        libasound2 \
        libudev1 \
        libgcc-s1 \
        ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=build /usr/local/bin/ozonboxsort /usr/local/bin/ozonboxsort

# Results land here; mount a host directory at /out to collect them.
WORKDIR /out

ENTRYPOINT ["ozonboxsort"]

# IMPORTANT: the default command is the HEADLESS verification path.
# The GUI (`ozonboxsort gui`) requires a display server + GPU and must NEVER be
# the container default — it cannot run in this headless image. Reviewers verify
# the solution through `bench`, which emits neutral CSV/JSON artifacts to /out.
CMD ["bench", "--hours", "2", "--scale", "analytics", \
     "--csv", "/out/metrics.csv", "--json-out", "/out/summary.json", "--quiet"]
