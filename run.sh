#!/bin/bash
# The editor on a take (pass a WAV). Builds first when needed. NCNN_DIR: ncnn's install prefix; PE_MODELS: the
# folder with rmvpe.ncnn.param/.bin. Both can be set in local.env (not in the repository) beside this script.
set -e
cd "$(dirname "$0")"
[ -f local.env ] && . ./local.env
export PATH=$HOME/.cargo/bin:$PATH NCNN_DIR PE_MODELS
cargo build --release -p pitch-editor
exec ./target/release/pitch-editor "$@"
