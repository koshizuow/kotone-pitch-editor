#!/bin/bash
# The Linux release build: a static CPU-only ncnn (tools/build_ncnn_static.sh, once), then the programs, then the tests.
#   tools/build_linux.sh NCNN_SOURCE NCNN_PREFIX
# The source paths are remapped, so that the build machine's (the repository, cargo's and rustup's folders) do not end
# up in the programs. The tests open windows: without a display they run under xvfb-run when it is there.
set -euo pipefail
src=$(realpath "$1"); prefix=$(realpath -m "$2")
here=$(cd "$(dirname "$0")/.." && pwd)
[ -f "$prefix/lib/libncnn.a" ] || "$here/tools/build_ncnn_static.sh" "$src" "$prefix"
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
export NCNN_DIR=$prefix CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target-release}
export RUSTFLAGS="--remap-path-prefix=$cargo_home/registry/src=/cargo --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup --remap-path-prefix=$here=/kotone"
export CFLAGS="-ffile-prefix-map=$HOME=/home -ffile-prefix-map=$here=/kotone"
export CXXFLAGS="$CFLAGS"
cd "$here"
cargo build --release -p kotone -p kotone-plugin
run=()
[ -z "${DISPLAY:-}" ] && command -v xvfb-run > /dev/null && run=(xvfb-run -a)
"${run[@]}" cargo test --release --workspace --exclude 'ara2-bridge-*'
echo "$CARGO_TARGET_DIR/release"
