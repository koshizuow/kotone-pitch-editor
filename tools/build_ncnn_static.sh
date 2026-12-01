#!/bin/bash
# A static ncnn for a release build: CPU only (no Vulkan, so no glslang), ncnn's own OpenMP runtime (no libgomp).
#   tools/build_ncnn_static.sh NCNN_SOURCE PREFIX
# then NCNN_DIR=PREFIX cargo build --release: track/build.rs links libncnn.a into the program (no libncnn.so).
# Checked: the f0 of a 212 s take is the same frame for frame as with the shared ncnn, at the same speed.
set -e
src=$(realpath "$1"); prefix=$(realpath -m "$2")
mkdir -p "$src/build-static" && cd "$src/build-static"
cmake .. -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" -DNCNN_SHARED_LIB=OFF -DNCNN_VULKAN=OFF \
  -DNCNN_OPENMP=ON -DNCNN_SIMPLEOMP=ON -DNCNN_BUILD_TOOLS=OFF -DNCNN_BUILD_EXAMPLES=OFF -DNCNN_BUILD_BENCHMARK=OFF \
  -DNCNN_BUILD_TESTS=OFF -DNCNN_PYTHON=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON
cmake --build . --config Release -j"$(nproc 2>/dev/null || echo 4)"
cmake --install . --config Release
