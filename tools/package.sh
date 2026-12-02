#!/bin/bash
# A release package from built programs:
#   tools/package.sh linux|windows VERSION BUILD_DIR MODEL_DIR OUT_DIR
# BUILD_DIR holds kotone + libkotone_plugin.so (linux) or kotone.exe + kotone_plugin.dll + vcomp140.dll (windows: MSVC's
# OpenMP, the one runtime not linked in; tools/build_windows.cmd copies it there), a release build;
# MODEL_DIR holds rmvpe.ncnn.param / .bin and the model's licence, LICENSE-RVC.txt (the release rmvpe-ncnn-v1 of
# github.com/koshizuow/models has the three). Writes OUT_DIR/kotone-VERSION-linux-x86_64.tar.gz or
# OUT_DIR/kotone-VERSION-windows-x64.zip, with the licences and the install notes. NCNN_SOURCE: ncnn's source (its
# licence); cargo on the PATH.
set -e
os=$1 ver=$2 build=$(realpath "$3") models=$(realpath "$4") out=$(realpath "$5")
here=$(dirname "$(realpath "$0")")/..
case $os in
  linux) name=kotone-$ver-linux-x86_64 exe=kotone lib=libkotone_plugin.so arch=x86_64-linux bin=Kotone.so ;;
  windows) name=kotone-$ver-windows-x64 exe=kotone.exe lib=kotone_plugin.dll arch=x86_64-win bin=Kotone.vst3 ;;
  *) echo "linux or windows"; exit 2 ;;
esac
tmp=$(mktemp -d); d=$tmp/$name; mkdir -p "$d/kotone-models" "$d/Kotone.vst3/Contents/$arch" "$d/licenses"
cp "$build/$exe" "$d/"
cp "$build/$lib" "$d/kotone.clap"
cp "$build/$lib" "$d/Kotone.vst3/Contents/$arch/$bin"
cp "$models/rmvpe.ncnn.param" "$models/rmvpe.ncnn.bin" "$d/kotone-models/"
cp "$models/LICENSE-RVC.txt" "$d/licenses/rmvpe-LICENSE-RVC.txt"     # the model's weights: MIT, its notice goes with it
if [ $os = windows ]; then
  # vcomp140.dll beside each program file: the plug-ins load it from there (plugin/src/clap.rs), the standalone finds
  # it there; the CLAP in a folder of its own with it (CLAP\Kotone, copied whole into the CLAP folder)
  mkdir -p "$d/CLAP/Kotone"; mv "$d/kotone.clap" "$d/CLAP/Kotone/kotone.clap"
  for to in "$d" "$d/Kotone.vst3/Contents/$arch" "$d/CLAP/Kotone"; do cp "$build/vcomp140.dll" "$to/"; done
fi
cp "$here/LICENSE" "$here/THIRD-PARTY.md" "$d/"
cp "$here"/app/fonts/LICENSE-*.txt "$d/licenses/"
cp "$here/third_party/ara2-bridge-core/LICENSE" "$d/licenses/ara2-bridge-LICENSE-APACHE.txt"
cp "$here/third_party/ara2-bridge-core/LICENSE-MIT" "$d/licenses/ara2-bridge-LICENSE-MIT.txt"
cp "${NCNN_SOURCE:?the ncnn source, for its licence}/LICENSE.txt" "$d/licenses/ncnn-LICENSE.txt"
cw=$(cd "$here" && cargo metadata --format-version 1 | python3 -c 'import json,sys,os; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"]=="clap-wrapper"))')
cp "$cw/external/vst3sdk/LICENSE.txt" "$d/licenses/vst3sdk-LICENSE.txt"
cp "$cw/external/clap-wrapper/LICENSE" "$d/licenses/clap-wrapper-LICENSE.txt"
cp "$cw/external/clap/LICENSE" "$d/licenses/clap-LICENSE.txt"
(cd "$here" && cargo metadata --format-version 1 | python3 tools/crate_licenses.py) > "$d/licenses/rust-crates.txt"
# the install notes: the README's requirements and install sections
sed -n '/^## Requirements/,/^## Building from source/p' "$here/README.md" | sed '$d' > "$d/INSTALL.md"
sed -n '/^## 系統需求/,/^## 從原始碼建置/p' "$here/README.zh-TW.md" | sed '$d' > "$d/INSTALL.zh-TW.md"
[ -s "$d/INSTALL.md" ] && [ -s "$d/INSTALL.zh-TW.md" ] || { echo "the install notes are empty"; exit 1; }
mkdir -p "$out"
if [ $os = linux ]; then
  strip "$d/$exe" "$d/kotone.clap" "$d/Kotone.vst3/Contents/$arch/$bin"
  tar -C "$tmp" -czf "$out/$name.tar.gz" "$name"; echo "$out/$name.tar.gz"
else
  (cd "$tmp" && zip -qr "$out/$name.zip" "$name"); echo "$out/$name.zip"
fi
rm -rf "$tmp"
