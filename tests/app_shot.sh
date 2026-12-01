#!/bin/bash
# The app on a virtual screen: opens TAKE with the demo edit, writes OUT.png, fails if the window did not come up.
#   tests/app_shot.sh TAKE.wav OUT.png
set -e
cd "$(dirname "$0")/.."
[ -f local.env ] && . ./local.env && export PE_MODELS
raw=$(mktemp)
PE_SHOT=$raw PE_DEMO=${PE_DEMO:-163.7} timeout 120 xvfb-run -a -s "-screen 0 1400x800x24" ./target/release/pitch-editor "$1" 2>/dev/null
python3 - "$raw" "$2" <<'PY'
import sys
from PIL import Image
b = open(sys.argv[1], 'rb').read(); h, _, rest = b.partition(b'\n'); _, w, hh = h.split()
im = Image.frombytes('RGBA', (int(w), int(hh)), rest); im.save(sys.argv[2])
px = im.convert('RGB').getdata(); n = len(px)
sel = sum(1 for p in px if p[0] > 240 and p[1] > 225 and 90 < p[2] < 140)       # the selection's yellow
blue = sum(1 for p in px if p[0] < 110 and p[1] > 180 and p[2] > 220)           # the edited pitch line
print(f'{w.decode()}x{hh.decode()}, selection pixels {sel}, edited-line pixels {blue}')
sys.exit(0 if sel > 200 and blue > 100 else 1)
PY
rm -f "$raw"
