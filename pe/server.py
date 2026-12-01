"""The P0 editor as a LAN web page: one take, its notes, PSOLA renders on each edit.

    python -m pe.server TAKE.wav [--port 8796] [--project DIR]

The project (DIR, default next to the take's name under the tmp folder) keeps project.json (the notes and their
shifts) and f0.npy; the analysis runs once. API:
  GET  /api/project              rate, length, the pitch track (MIDI per 10 ms), the notes, PSOLA coverage
  GET  /api/audio?which=orig|render[&s=&e=]   the take or the render, mono int16 little-endian, samples s..e
  POST /api/notes {"notes": [{"id", "shift", "mod", "drift", "gain"}]}  new values (any of them); renders what changed;
                                 {"changed": [[s, e]], ...}
  POST /api/save                 writes project.json
  GET  /api/export               the render as a 24-bit WAV at the take's rate"""
import argparse, io, json, os, sys, threading
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from urllib.parse import urlparse, parse_qs
import numpy as np, soundfile
from . import analysis, render

WEB = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'web')


class Project:
    def __init__(self, take, folder):
        self.take, self.folder = take, folder
        os.makedirs(folder, exist_ok=True)
        x, self.rate = soundfile.read(take, always_2d=True)
        self.A = x.mean(1).astype(np.float64)
        pj, pf = os.path.join(folder, 'project.json'), os.path.join(folder, 'f0.npy')
        if os.path.exists(pj) and os.path.exists(pf):
            self.f0, self.notes = np.load(pf), json.load(open(pj))['notes']
        else:
            self.f0, self.notes = analysis.analyze(self.A, self.rate)
            np.save(pf, self.f0)
            self.save()
        for n in self.notes:
            n.setdefault('mod', 1.0); n.setdefault('drift', 1.0); n.setdefault('gain', 0.0)
        self.r = render.Renderer(self.A, self.rate, analysis.to_midi(self.f0))
        self.r.render(self.notes)
        self.lock = threading.Lock()

    def save(self):
        json.dump({'take': self.take, 'rate': self.rate, 'notes': self.notes}, open(os.path.join(self.folder, 'project.json'), 'w'), indent=0)

    def info(self):
        midi = analysis.to_midi(self.f0)
        k = int(analysis.HOP * self.rate); n = len(self.f0)
        e = np.pad(self.A, (0, max(0, n * k - len(self.A))))[:n * k].reshape(n, k)
        db = 10 * np.log10((e ** 2).mean(1) + 1e-14)
        db -= np.percentile(db, 99.5)
        return {'rate': self.rate, 'samples': len(self.A), 'hop': analysis.HOP, 'name': os.path.basename(self.take),
                'f0': [None if not np.isfinite(v) else round(float(v), 3) for v in midi],
                'notes': self.notes, 'coverage': self.r.coverage,
                'env': [int(max(-60, round(v))) for v in db],      # level per frame, dB under the take's loud parts
                'drift_win': render.DRIFT_WIN}

    def set_shifts(self, items):
        with self.lock:
            by = {n['id']: n for n in self.notes}
            for it in items:
                if it['id'] in by:
                    for key in ('shift', 'mod', 'drift', 'gain'):
                        if key in it:
                            by[it['id']][key] = round(float(it[key]), 1 if key in ('shift', 'gain') else 3)
            changed = self.r.render(self.notes)
            return {'changed': [[int(a), int(b)] for a, b in changed], 'coverage': self.r.coverage}


class Handler(BaseHTTPRequestHandler):
    P: Project = None

    def log_message(self, *a):
        pass

    def send(self, code, body, ctype='application/json', extra=None):
        if isinstance(body, (dict, list)):
            body = json.dumps(body, ensure_ascii=False).encode()
        self.send_response(code)
        self.send_header('Content-Type', ctype)
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Cache-Control', 'no-store')
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        u = urlparse(self.path); q = parse_qs(u.query); P = self.P
        if u.path in ('/', '/index.html'):
            return self.send(200, open(os.path.join(WEB, 'index.html'), 'rb').read(), 'text/html; charset=utf-8')
        if u.path == '/api/project':
            return self.send(200, P.info())
        if u.path == '/api/audio':
            src = P.r.B if q.get('which', ['render'])[0] == 'render' else P.A
            s = int(q.get('s', [0])[0]); e = int(q.get('e', [len(src)])[0])
            pcm = (np.clip(src[s:e], -1, 1) * 32767).round().astype('<i2').tobytes()
            return self.send(200, pcm, 'application/octet-stream')
        if u.path == '/api/export':
            buf = io.BytesIO(); soundfile.write(buf, P.r.B, P.rate, format='WAV', subtype='PCM_24')
            name = os.path.splitext(os.path.basename(P.take))[0] + '_edited.wav'
            return self.send(200, buf.getvalue(), 'audio/wav', {'Content-Disposition': f'attachment; filename="{name}"'})
        self.send(404, {'error': 'not found'})

    def do_POST(self):
        u = urlparse(self.path); P = self.P
        body = json.loads(self.rfile.read(int(self.headers.get('Content-Length', 0))) or b'{}')
        if u.path == '/api/notes':
            return self.send(200, P.set_shifts(body.get('notes', [])))
        if u.path == '/api/save':
            P.save(); return self.send(200, {'saved': True})
        self.send(404, {'error': 'not found'})


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('take'); ap.add_argument('--port', type=int, default=8796)
    ap.add_argument('--project', default=None)
    a = ap.parse_args()
    folder = a.project or os.path.join(os.environ.get('PE_PROJECTS', 'projects'), os.path.splitext(os.path.basename(a.take))[0].replace(' ', '_'))
    Handler.P = Project(a.take, folder)
    print(f'{a.take}: {len(Handler.P.notes)} notes; http://0.0.0.0:{a.port}/', flush=True)
    ThreadingHTTPServer(('0.0.0.0', a.port), Handler).serve_forever()


if __name__ == '__main__':
    main()
