#!/usr/bin/env bash
# Build and optionally launch Pivxel with the local ONNX Runtime CUDA provider.
set -euo pipefail
cd "$(dirname "$0")"

profile=release
run=1
cargo_args=()
for arg in "$@"; do
    case "$arg" in
        --debug) profile=debug ;;
        --build-only) run=0 ;;
        *) cargo_args+=("$arg") ;;
    esac
done

target_dir="target/$profile"
# ort-sys 2.0.0-rc.10 places its runtime symlinks under target/<profile>/build
# and panics unless these sibling directories already exist.
mkdir -p "$target_dir/build/examples" "$target_dir/build/deps"

if [ "$profile" = debug ]; then
    cargo build "${cargo_args[@]}"
else
    cargo build --release "${cargo_args[@]}"
fi

card=$(find "$HOME/.cache/ort.pyke.io" -name libonnxruntime_providers_cuda.so -print -quit 2>/dev/null || true)
if [ -z "$card" ]; then
    echo "ONNX Runtime's CUDA provider was not found in ~/.cache/ort.pyke.io" >&2
    exit 1
fi
lib_dir=$(dirname "$card")
for lib in "$lib_dir"/libonnxruntime_providers_{shared,cuda}.so; do
    [ -f "$lib" ] || { echo "Missing CUDA provider library: $lib" >&2; exit 1; }
    ln -sf "$lib" "$target_dir/$(basename "$lib")"
done

if [ "$run" = 1 ]; then
    export LD_LIBRARY_PATH="$PWD/$target_dir${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    if [ "$profile" = debug ]; then
        exec "$target_dir/pivxel"
    else
        exec "$target_dir/pivxel"
    fi
fi
