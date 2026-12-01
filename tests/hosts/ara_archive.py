#!/usr/bin/env python3
"""ara_archive.py IN.rpp STATE OUT.rpp: REAPER's project with Kotone's ARA archive replaced by one holding the edit of
STATE (a capture-mode state from examples/make_state.rs: its f0 and project) for the project's one audio modification. For testing an edit in ARA mode without the window: reaper_ara_edited.lua renders OUT.rpp."""
import base64
import re
import struct
import sys

rpp, state, out = sys.argv[1:4]
b = open(state, "rb").read()
assert b[:4] == b"PEP1", "not a Kotone state"
o = 16
(n,) = struct.unpack_from("<Q", b, o)
o += 8 + 4 * n
(m,) = struct.unpack_from("<Q", b, o)
f0 = b[o + 8 : o + 8 + 8 * m]
o += 8 + 8 * m
(k,) = struct.unpack_from("<Q", b, o)
project = b[o + 8 : o + 8 + k]

text = open(rpp, encoding="utf-8").read()
found = re.search(r"<ARA kotone\.pitch-editor\.archive \d+\n\s*<BIN\n(.*?)\n\s*>", text, re.S)
assert found, "no Kotone ARA archive in the project"
old = base64.b64decode("".join(found.group(1).split()))
# the archive lists every audio modification by the ID the DAW gave it (REAPER: the file's name, not ARAMOD's GUID)
assert old[:4] == b"KAR2", "not an archive of Kotone's edits"
(count,) = struct.unpack_from("<I", old, 4)
assert count == 1, f"one audio modification expected, found {count}"
(n,) = struct.unpack_from("<I", old, 8)
mod_id = old[12 : 12 + n]
archive = b"KAR2" + struct.pack("<I", 1)
archive += struct.pack("<I", len(mod_id)) + mod_id + struct.pack("<Q", len(project)) + project + struct.pack("<Q", m) + f0
blob = base64.b64encode(archive).decode()
lines = "\n".join("      " + blob[i : i + 128] for i in range(0, len(blob), 128))
new, count = re.subn(r"(<ARA kotone\.pitch-editor\.archive \d+\n\s*<BIN\n).*?(\n\s*>)", lambda mt: mt.group(1) + lines + mt.group(2), text, flags=re.S)
assert count == 1, "no Kotone ARA archive in the project"
open(out, "w", encoding="utf-8").write(new)
print(f"{mod_id.decode()}: {len(project)} bytes of project, {m} f0 frames")
