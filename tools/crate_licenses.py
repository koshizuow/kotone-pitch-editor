"""The licence texts of every crate built into the programs, in one file (for the release packages):
    cargo metadata --format-version 1 | python3 tools/crate_licenses.py > OUT.txt
Crates of this workspace are left out; a crate without a licence file gets its manifest's licence line."""
import json, os, sys
m = json.load(sys.stdin)
ws = set(m['workspace_members'])
out = []
for p in sorted(m['packages'], key=lambda p: (p['name'], p['version'])):
    if p['id'] in ws or p['source'] is None:
        continue
    d = os.path.dirname(p['manifest_path'])
    files = sorted(f for f in os.listdir(d) if f.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE')) and os.path.isfile(os.path.join(d, f)))
    out.append('=' * 78 + f"\n{p['name']} {p['version']}  ({p.get('license') or 'see files'})\n" + '=' * 78)
    for f in files:
        out.append(f'--- {f}\n' + open(os.path.join(d, f), encoding='utf-8', errors='replace').read().strip())
    if not files:
        out.append(f"(no licence file in the crate; its manifest says: {p.get('license') or p.get('license_file')})")
sys.stdout.write('\n\n'.join(out) + '\n')
