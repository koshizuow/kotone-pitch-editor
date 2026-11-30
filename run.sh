#!/bin/bash
# The editor on a take (default: none, pass a WAV). Builds first when needed. NCNN_DIR: ncnn's install prefix.
set -e
cd "$(dirname "$0")"
export PATH=$HOME/.cargo/bin:$PATH NCNN_DIR=${NCNN_DIR:-/path/to/work/dev/external/ncnn-install}
cargo build --release -p pitch-editor
exec ./target/release/pitch-editor "$@"
