// Headless Chromium against the running editor (CDP, no packages): load, drag a note up, check the snap, the render
// patch, R (reset), Ctrl+Z (undo), and save a screenshot.   node browser.mjs URL OUT.png
import { spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
const [url, shot] = process.argv.slice(2);
const sleep = ms => new Promise(r => setTimeout(r, ms));
const port = 9341;
const br = spawn('chromium', ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${mkdtempSync(tmpdir() + '/pe-')}`, '--window-size=1400,800', '--autoplay-policy=no-user-gesture-required', 'about:blank'], { stdio: 'ignore' });
let target;
for (let i = 0; i < 60 && !target; i++) { await sleep(300); try { target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page'); } catch (e) {} }
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
let id = 0; const wait = new Map(), errors = [];
ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id && wait.has(d.id)) { wait.get(d.id)(d); wait.delete(d.id); } if (d.method === 'Runtime.exceptionThrown') errors.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text); if (d.method === 'Runtime.consoleAPICalled' && d.params.type === 'error') errors.push(d.params.args.map(a => a.value).join(' ')); };
const cdp = (method, params = {}) => new Promise(r => { const i = ++id; wait.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const ev = async expr => (await cdp('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
await cdp('Runtime.enable'); await cdp('Page.enable');
await cdp('Page.navigate', { url });
let ready = false;
for (let i = 0; i < 200 && !ready; i++) { await sleep(250); ready = (await ev(`document.getElementById('status').textContent`)) === '就緒'; }
const out = { ready };
const mouse = (type, x, y, extra = {}) => cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1, ...extra });
const key = (k, code, mods = 0) => Promise.all([cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, modifiers: mods, windowsVirtualKeyCode: k.toUpperCase().charCodeAt(0) }), cdp('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, modifiers: mods })]);
// a long note in view: the 40th note at least 0.4 s long
const pos = await ev(`(() => { const n = P.notes.filter(n => n.b - n.a > 40)[40]; view.t0 = n.a * HOPF - 1; draw();
  const r = cv.getBoundingClientRect(); return { id: n.id, pitch: n.pitch, x: r.left + t2x((n.a + n.b) / 2 * HOPF), y: r.top + m2y(n.pitch), ppn: view.ppn, s: Math.round(n.a * HOPF * P.rate), e: Math.round(n.b * HOPF * P.rate) }; })()`);
out.note = pos;
await mouse('mousePressed', pos.x, pos.y);
for (let k = 1; k <= 10; k++) await mouse('mouseMoved', pos.x, pos.y - k * pos.ppn * 1.1 / 10);
await mouse('mouseReleased', pos.x, pos.y - pos.ppn * 1.1);
for (let i = 0; i < 80; i++) { await sleep(100); if ((await ev(`document.getElementById('status').textContent`)).startsWith('完成')) break; }
out.after_drag = await ev(`(() => { const n = P.notes.find(n => n.id === ${pos.id}); const a = orig.getChannelData(0), b = rend.getChannelData(0); let d = 0; for (let i = ${pos.s}; i < ${pos.e}; i++) d = Math.max(d, Math.abs(a[i] - b[i])); return { shift: n.shift, lands_on: Math.round((n.pitch + n.shift / 100) * 1000) / 1000, patch_max_diff: d, info: document.getElementById('info').textContent, status: document.getElementById('status').textContent }; })()`);
await key('r', 'KeyR'); await sleep(800);
out.after_r = await ev(`P.notes.find(n => n.id === ${pos.id}).shift`);
await key('z', 'KeyZ', 2); await sleep(800);
out.after_undo = await ev(`P.notes.find(n => n.id === ${pos.id}).shift`);
// the vibrato tool: 2, double click flattens (0 %), a drag up of two semitones' distance from there gives 50 %
await key('2', 'Digit2'); await sleep(200);
await mouse('mousePressed', pos.x, pos.y - pos.ppn, { clickCount: 1 }); await mouse('mouseReleased', pos.x, pos.y - pos.ppn, { clickCount: 1 });
await mouse('mousePressed', pos.x, pos.y - pos.ppn, { clickCount: 2 }); await mouse('mouseReleased', pos.x, pos.y - pos.ppn, { clickCount: 2 });
for (let i = 0; i < 80; i++) { await sleep(100); if ((await ev(`document.getElementById('status').textContent`)).startsWith('完成')) break; }
out.mod_after_dblclick = await ev(`P.notes.find(n => n.id === ${pos.id}).mod`);
await mouse('mousePressed', pos.x, pos.y - pos.ppn);
for (let k = 1; k <= 10; k++) await mouse('mouseMoved', pos.x, pos.y - pos.ppn - k * pos.ppn * 2 / 10);
await mouse('mouseReleased', pos.x, pos.y - pos.ppn * 3);
for (let i = 0; i < 80; i++) { await sleep(100); if ((await ev(`document.getElementById('status').textContent`)).startsWith('完成')) break; }
out.mod_after_drag = await ev(`P.notes.find(n => n.id === ${pos.id}).mod`);
// the gain tool: 4, a drag down of three semitones' distance gives -3 dB, and the render's level there drops 3 dB
await key('4', 'Digit4'); await sleep(200);
await mouse('mousePressed', pos.x, pos.y - pos.ppn);
for (let k = 1; k <= 10; k++) await mouse('mouseMoved', pos.x, pos.y - pos.ppn + k * pos.ppn * 3 / 10);
await mouse('mouseReleased', pos.x, pos.y + pos.ppn * 2);
for (let i = 0; i < 80; i++) { await sleep(100); if ((await ev(`document.getElementById('status').textContent`)).startsWith('完成')) break; }
out.gain_after_drag = await ev(`P.notes.find(n => n.id === ${pos.id}).gain`);
out.tool_info = await ev(`document.getElementById('info').textContent`);
await ev(`(() => { const n = P.notes.find(n => n.id === ${pos.id}); view.pps = 300; view.t0 = n.a * HOPF - 0.8; view.ppn = 30; view.top = n.pitch + 6; draw(); })()`);
const png = await cdp('Page.captureScreenshot', { format: 'png' });
writeFileSync(shot, Buffer.from(png.result.data, 'base64'));
out.errors = errors;
const good = out.ready && Math.abs(out.after_drag.lands_on - Math.round(out.after_drag.lands_on)) < 1e-6 && out.after_drag.shift !== 0 && out.after_drag.patch_max_diff > 0.001 && out.after_r === 0 && out.after_undo === out.after_drag.shift && out.mod_after_dblclick === 0 && Math.abs(out.mod_after_drag - 0.5) < 0.03 && out.gain_after_drag === -3 && !errors.length;
console.log(JSON.stringify(out, null, 1)); console.log(good ? 'PASS' : 'FAIL');
br.kill(); process.exit(good ? 0 : 1);
