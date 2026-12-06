#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="localhost/ledge-builder:f45"
CARGO_VOL="ledge-cargo-home"
TARGET_VOL="ledge-target"

ensure_image() {
    if ! podman image exists "$IMAGE"; then
        podman build -t "$IMAGE" "$ROOT_DIR"
    fi
}

ensure_volumes() {
    podman volume exists "$CARGO_VOL" || podman volume create "$CARGO_VOL" >/dev/null
    podman volume exists "$TARGET_VOL" || podman volume create "$TARGET_VOL" >/dev/null
}

run_in_builder() {
    ensure_image
    ensure_volumes
    podman run --rm \
        -v "$ROOT_DIR:/src:Z" \
        -v "$CARGO_VOL:/cargo-home" \
        -v "$TARGET_VOL:/cargo-target" \
        -e CARGO_HOME=/cargo-home \
        -e CARGO_TARGET_DIR=/cargo-target \
        -w /src \
        "$IMAGE" \
        "$@"
}

case "${1:-build}" in
    test)
        run_in_builder cargo test
        ;;
    build)
        run_in_builder cargo build --release
        ;;
    extract)
        OUT="${2:-$HOME/.local/bin/ledge}"
        mkdir -p "$(dirname "$OUT")"
        run_in_builder sh -c 'cargo build --release && cp /cargo-target/release/ledge /src/.ledge-release-bin'
        mv -f "$ROOT_DIR/.ledge-release-bin" "$OUT"
        chmod +x "$OUT"
        echo "Installed binary to $OUT"
        ;;
    *)
        echo "Usage: $0 [test|build|extract [dest]]" >&2
        exit 1
        ;;
esac
