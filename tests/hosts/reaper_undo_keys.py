# drives the keyboard and mouse on the virtual screen (XTest): focus the Kotone window, select a note, move it up,
# then Ctrl+Z; the Lua side saves the project after each
import os, sys, time
from Xlib import X, XK, display
from Xlib.ext import xtest
R = sys.argv[1]
d = display.Display(); root = d.screen().root
def wait(f, t=60):
    t0 = time.time()
    while not os.path.exists(f):
        if time.time() - t0 > t: sys.exit(f"no {f}")
        time.sleep(0.2)
def find(w, name):
    try:
        if (w.get_wm_name() or "") == name: return w
    except Exception: pass
    for c in w.query_tree().children:
        r = find(c, name)
        if r: return r
wait(R + "/out/ready")
win = find(root, "Kotone")
if not win: sys.exit("no Kotone window")
g = win.get_geometry(); pos = win.translate_coords(root, 0, 0)
x0, y0 = -pos.x, -pos.y
print("window", g.width, g.height, "at", x0, y0, flush=True)
def click(x, y):
    xtest.fake_input(d, X.MotionNotify, x=x, y=y); d.sync(); time.sleep(0.1)
    xtest.fake_input(d, X.ButtonPress, 1); d.sync(); time.sleep(0.05)
    xtest.fake_input(d, X.ButtonRelease, 1); d.sync(); time.sleep(0.3)
def key(name, ctrl=False):
    code = d.keysym_to_keycode(XK.string_to_keysym(name)); cc = d.keysym_to_keycode(XK.string_to_keysym("Control_L"))
    if ctrl: xtest.fake_input(d, X.KeyPress, cc); d.sync()
    xtest.fake_input(d, X.KeyPress, code); d.sync(); time.sleep(0.05)
    xtest.fake_input(d, X.KeyRelease, code); d.sync()
    if ctrl: xtest.fake_input(d, X.KeyRelease, cc); d.sync()
    time.sleep(0.5)
# no window manager on the virtual screen: REAPER's main window lies over the FX window; bring the FX window (the
# Kotone window's top-level ancestor) to the top and give it the focus
top = win
while True:
    par = top.query_tree().parent
    if par.id == root.id: break
    top = par
top.configure(stack_mode=X.Above); d.sync(); time.sleep(0.5)
# what is under the pointer there (the window chain), against the Kotone window
xtest.fake_input(d, X.MotionNotify, x=x0 + g.width // 2, y=y0 + 140); d.sync(); time.sleep(0.3)
w = root; chain = []
while True:
    q = w.query_pointer()
    if not q.child: break
    w = q.child
    try: n = w.get_wm_name()
    except Exception: n = None
    chain.append((hex(w.id), n, w.get_geometry().width, w.get_geometry().height))
print("under the pointer:", chain, "kotone", hex(win.id), "mapped", win.get_attributes().map_state, flush=True)
# an empty spot in the roll (high up, middle): focus, nothing selected
click(x0 + g.width // 2, y0 + 140)
key("Right"); key("Up")
time.sleep(1); open(R + "/out/edited", "w").write("1")
wait(R + "/out/saved1")
key("z", ctrl=True)
time.sleep(1); open(R + "/out/undone", "w").write("1")
print("keys sent", flush=True)
