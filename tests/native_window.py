# SPDX-License-Identifier: MPL-2.0
"""Native-window acceptance on an isolated X11 display (e.g. Xvfb + lavapipe).

Build with cargo build -p runyte-desktop first. Requires libX11, libXtst, git and Poppler.
Use --output to retain window-only PNG captures; all editor state is temporary.
"""
import argparse
import ctypes as C
import json
import statistics
import os
import signal
import pathlib
import struct
import subprocess
import tempfile
import time
import zlib

from native_readiness import has_debug_witness, painted_host, wait_until
from native_process import stop_process, wait_pty_exit

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--binary", type=pathlib.Path, default=pathlib.Path("target/debug/runyte-desktop"))
parser.add_argument("--output", type=pathlib.Path)
parser.add_argument("--document-preview", action="store_true", help="exercise the bounded Blitz document preview")
parser.add_argument("--window-controls", action="store_true", help="exercise font settings, system clipboard, and parent editor wait")
parser.add_argument("--animations", action="store_true", help="exercise media playback, selection pause, and hidden-window idle")
parser.add_argument("--startup-failure", choices=("config", "state"), help="verify a retained graphical startup refusal")
parser.add_argument("--graphical-launch", action="store_true", help="use configured mode and first-file workspace from another directory")
parser.add_argument("--mux", action="store_true", help="exercise persistent window attachment and frontend handoff")
parser.add_argument("--configured-mode", action="store_true", help="with --mux, select mux through the mode setting of a bare terminal --window launch")
parser.add_argument("--no-system-fonts", action="store_true", help="verify the embedded fonts with an empty Fontconfig font directory list")
parser.add_argument("--paint-benchmark", action="store_true", help="measure warmed cell painting; requires RUNYTE_NATIVE_PAINT_TIMING=1")
parser.add_argument("--paint-font-size", type=int, default=15, choices=range(8, 49), help="font size for --paint-benchmark")
parser.add_argument("--paint-window", type=int, nargs=2, default=[1080, 800], metavar=("WIDTH", "HEIGHT"), help="pixel size for --paint-benchmark")
parser.add_argument("--latency", action="store_true", help="measure key-to-pixel latency and idle wakeups at 120x40")
parser.add_argument("--latency-keys", type=int, default=60, help="keys measured by --latency")
parser.add_argument("--max-idle-wakeups", type=float, help="with --latency, fail above this many idle context switches per second")
parser.add_argument("--input-burst", action="store_true", help="verify a rapid ordered key burst is saved without loss")
parser.add_argument("--paint-styles", action="store_true", help="capture styled terminal cells, including wide glyphs and decorated emoji")
parser.add_argument("--paint-reference", type=pathlib.Path, help="compare styled-cell pixels against an earlier --paint-styles output directory")
parser.add_argument("--debug-readiness", action="store_true", help="require debug witnesses (automatically enabled when compiled into the binary)")
args = parser.parse_args()
if args.debug_readiness and not (args.document_preview and args.mux):
    parser.error("--debug-readiness requires --document-preview --mux")
if args.configured_mode and (not args.mux or args.graphical_launch or args.startup_failure):
    parser.error('--configured-mode requires --mux and excludes --graphical-launch and --startup-failure')
binary = args.binary.resolve()
debug_readiness = args.debug_readiness or has_debug_witness(binary)
print('Host readiness: ' + ('painted debug witness' if debug_readiness else
      'release compatibility pauses; no production paint witness'), flush=True)
fixture = tempfile.TemporaryDirectory(prefix="runyte-native-window-")
storage = pathlib.Path(fixture.name)
root = storage / "project"
root.mkdir()
(storage / "config").mkdir()
(storage / "runtime").mkdir(mode=0o700)
(storage / "home").mkdir(mode=0o700)
(storage / "state").mkdir(mode=0o700)
(storage / "config/config.yaml").write_text("mode: ide\nlsp:\n  enable: false\n")
(root / "notes.txt").write_text("Runyte native window\nExisting keys, panes, and terminal sessions.\n")
if args.animations:
    def animation_gif(loop):
        # Two 2x2 solid frames. Reset LZW before each pixel so every code is 3 bits.
        data = bytearray(b'GIF89a\x02\0\x02\0\x80\0\0\xff\0\0\0\0\xff')
        if loop:
            data.extend(b'!\xff\x0bNETSCAPE2.0\x03\x01\0\0\0')
        for color in [0, 1]:
            data.extend(b'!\xf9\x04\x04\x14\0\0\0,\0\0\0\0\x02\0\x02\0\0\x02')
            codes = [4, color] * 4 + [5]
            bits = sum(code << (3 * i) for i, code in enumerate(codes))
            payload = bits.to_bytes(4, 'little')
            data.extend(bytes([len(payload)]) + payload + b'\0')
        return bytes(data) + b';'
    (root/'animated.gif').write_bytes(animation_gif(True))
    (root/'once.gif').write_bytes(animation_gif(False))
if args.paint_benchmark:
    with (storage / "config/config.yaml").open("a") as config:
        config.write(f"editor:\n  font_size: {args.paint_font_size}\n")
    (root / "notes.txt").write_text(("Grid paint abcdefghijklmnopqrstuvwxyz 0123456789 == != -> " * 3 + "\n") * 100)
if args.paint_styles:
    sample = "Grid == != -> ffi  abc XYZ  \ue0b0 \uf120  界界  e\u0301  😀🌍"
    styles = [("medium", "0"), ("bold", "1"), ("italic", "3"), ("bold italic", "1;3"),
              ("dim", "2"), ("reverse", "7"), ("hidden", "8"),
              ("underline", "4"), ("crossed out", "9"), ("both", "4;9")]
    (root/'styles.ansi').write_text("\x1b[2J\x1b[H" + "".join(
        "\x1b[0m" + label.ljust(14) + "\x1b[38;2;255;80;90m\x1b[" + style + "m"
        + ("\x1b[48;2;24;24;24m" if index % 2 else "\x1b[48;2;11;33;44m")
        + content + "\x1b[0m\r\n"
        for content in [sample, sample.removesuffix("  😀🌍")]
        for index, (label, style) in enumerate(styles)) + "\x1b[14;44H")
subprocess.run(["git", "init", "-q", str(root)], check=True)

def chunk(kind, data):
    return struct.pack("!I", len(data)) + kind + data + struct.pack("!I", zlib.crc32(kind + data) & 0xffffffff)

width, height = 320, 200
rows = b"".join(b"\0" + b"".join(bytes([x * 255 // width, y * 255 // height, 140, 255]) for x in range(width)) for y in range(height))
(root / "gradient.png").write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack("!2I5B", width, height, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
pdf = pathlib.Path(__file__).resolve().parents[1] / "crates/runyte-native/src/tests/fixtures/two_pages.pdf"
(root / "pages.pdf").write_bytes(pdf.read_bytes())
if args.output:
    args.output.mkdir(parents=True, exist_ok=True)

x=C.CDLL('libX11.so.6'); xt=C.CDLL('libXtst.so.6')
x.XOpenDisplay.argtypes=[C.c_char_p];x.XOpenDisplay.restype=C.c_void_p
x.XDefaultRootWindow.argtypes=[C.c_void_p];x.XDefaultRootWindow.restype=C.c_ulong
x.XQueryTree.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(C.c_ulong),C.POINTER(C.c_ulong),C.POINTER(C.POINTER(C.c_ulong)),C.POINTER(C.c_uint)]
x.XFetchName.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(C.c_char_p)]
x.XFree.argtypes=[C.c_void_p]
x.XSetInputFocus.argtypes=[C.c_void_p,C.c_ulong,C.c_int,C.c_ulong]
x.XFlush.argtypes=[C.c_void_p]
x.XStringToKeysym.argtypes=[C.c_char_p];x.XStringToKeysym.restype=C.c_ulong
x.XKeysymToKeycode.argtypes=[C.c_void_p,C.c_ulong];x.XKeysymToKeycode.restype=C.c_uint
xt.XTestFakeKeyEvent.argtypes=[C.c_void_p,C.c_uint,C.c_int,C.c_ulong]
xt.XTestFakeMotionEvent.argtypes=[C.c_void_p,C.c_int,C.c_int,C.c_int,C.c_ulong]
xt.XTestFakeButtonEvent.argtypes=[C.c_void_p,C.c_uint,C.c_int,C.c_ulong]
x.XCreateSimpleWindow.argtypes=[C.c_void_p,C.c_ulong,C.c_int,C.c_int,C.c_uint,C.c_uint,C.c_uint,C.c_ulong,C.c_ulong]
x.XCreateSimpleWindow.restype=C.c_ulong
x.XGetSelectionOwner.argtypes=[C.c_void_p,C.c_ulong]
x.XGetSelectionOwner.restype=C.c_ulong
x.XSetSelectionOwner.argtypes=[C.c_void_p,C.c_ulong,C.c_ulong,C.c_ulong]
x.XSync.argtypes=[C.c_void_p,C.c_int]
x.XConvertSelection.argtypes=[C.c_void_p,C.c_ulong,C.c_ulong,C.c_ulong,C.c_ulong,C.c_ulong]
x.XPending.argtypes=[C.c_void_p]
x.XNextEvent.argtypes=[C.c_void_p,C.c_void_p]
x.XDestroyWindow.argtypes=[C.c_void_p,C.c_ulong]
x.XGetWindowProperty.argtypes=[C.c_void_p,C.c_ulong,C.c_ulong,C.c_long,C.c_long,C.c_int,C.c_ulong,C.POINTER(C.c_ulong),C.POINTER(C.c_int),C.POINTER(C.c_ulong),C.POINTER(C.c_ulong),C.POINTER(C.POINTER(C.c_ubyte))]
x.XFree.argtypes=[C.c_void_p]
class Attr(C.Structure):
    _fields_=[('x',C.c_int),('y',C.c_int),('width',C.c_int),('height',C.c_int),('border_width',C.c_int),('depth',C.c_int),('visual',C.c_void_p),('root',C.c_ulong),('cls',C.c_int),('bit_gravity',C.c_int),('win_gravity',C.c_int),('backing_store',C.c_int),('backing_planes',C.c_ulong),('backing_pixel',C.c_ulong),('save_under',C.c_int),('colormap',C.c_ulong),('map_installed',C.c_int),('map_state',C.c_int),('all_event_masks',C.c_long),('your_event_mask',C.c_long),('do_not_propagate_mask',C.c_long),('override_redirect',C.c_int),('screen',C.c_void_p)]
x.XGetWindowAttributes.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(Attr)]
x.XGetGeometry.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(C.c_ulong),C.POINTER(C.c_int),C.POINTER(C.c_int),C.POINTER(C.c_uint),C.POINTER(C.c_uint),C.POINTER(C.c_uint),C.POINTER(C.c_uint)]
x.XGetImage.argtypes=[C.c_void_p,C.c_ulong,C.c_int,C.c_int,C.c_uint,C.c_uint,C.c_ulong,C.c_int];x.XGetImage.restype=C.c_void_p
x.XGetPixel.argtypes=[C.c_void_p,C.c_int,C.c_int];x.XGetPixel.restype=C.c_ulong
x.XDestroyImage.argtypes=[C.c_void_p]
class ClientData(C.Union):
    _fields_ = [("b", C.c_char * 20), ("s", C.c_short * 10), ("l", C.c_long * 5)]
class ClientMessage(C.Structure):
    _fields_ = [("type", C.c_int), ("serial", C.c_ulong), ("send_event", C.c_int), ("display", C.c_void_p), ("window", C.c_ulong), ("message_type", C.c_ulong), ("format", C.c_int), ("data", ClientData)]
class SelectionEvent(C.Structure):
    _fields_ = [("type", C.c_int), ("serial", C.c_ulong), ("send_event", C.c_int),
                ("display", C.c_void_p), ("requestor", C.c_ulong), ("selection", C.c_ulong),
                ("target", C.c_ulong), ("property", C.c_ulong), ("time", C.c_ulong)]
class XEvent(C.Union):
    _fields_ = [("client", ClientMessage), ("selection", SelectionEvent), ("padding", C.c_long * 24)]
x.XInternAtom.argtypes = [C.c_void_p, C.c_char_p, C.c_int]
x.XInternAtom.restype = C.c_ulong
x.XSendEvent.argtypes = [C.c_void_p, C.c_ulong, C.c_int, C.c_long, C.POINTER(XEvent)]
x.XResizeWindow.argtypes = [C.c_void_p, C.c_ulong, C.c_uint, C.c_uint]
x.XUnmapWindow.argtypes = [C.c_void_p, C.c_ulong]
x.XMapWindow.argtypes = [C.c_void_p, C.c_ulong]
@C.CFUNCTYPE(C.c_int, C.c_void_p, C.c_void_p)
def x_error(_display, _event):
    # Turn window disappearance into a Python assertion/cleanup, not Xlib exit.
    return 0
x.XSetErrorHandler.argtypes = [C.c_void_p]
x.XSetErrorHandler(C.cast(x_error, C.c_void_p))
d=x.XOpenDisplay(None)
assert d,'cannot connect to X11'
def children(w):
    r=C.c_ulong();p=C.c_ulong();ch=C.POINTER(C.c_ulong)();n=C.c_uint()
    x.XQueryTree(d,w,C.byref(r),C.byref(p),C.byref(ch),C.byref(n))
    values=[ch[i] for i in range(n.value)]
    if ch:x.XFree(ch)
    return values
def name(w):
    n=C.c_char_p();x.XFetchName(d,w,C.byref(n));s=n.value
    if n:x.XFree(n)
    return s
existing=set(children(x.XDefaultRootWindow(d)))
env=os.environ.copy();env.pop('WAYLAND_DISPLAY',None)
# A harness started from a Runyte terminal must not hand its parent context to the fixture.
for inherited in [key for key in env if key.startswith('RUNYTE_') and key != 'RUNYTE_NATIVE_PAINT_TIMING']:env.pop(inherited)
env['RUNYTE_INPUT_TRACE']=str(storage/'input-{pid}.log')
if args.mux and debug_readiness:
    (storage/'native-state').mkdir()
    env['RUNYTE_NATIVE_TEST_STATE']=str(storage/'native-state')
env['HOME']=str(storage/'home')
env['XDG_STATE_HOME']=str(storage/'state')
env['RUNYTE_TEST_STATE_HOME']=str(storage/'state/runyte')
env['RUNYTE_TEST_ACCOUNT_HOME']=env['HOME']
env['RUNYTE_TEST_LOCAL_APP_DATA']=env['HOME']
env['RUNYTE_TEST_SOCKET_HOME']=str(storage)
env['RUNYTE_CONTEXT_HOME']=str(storage/'context')
env['XDG_CONFIG_HOME']=str(storage/'config');env['XDG_RUNTIME_DIR']=str(storage/'runtime');env['SHELL']='/bin/sh';env['XDG_CACHE_HOME']=str(storage/'cache');env['RUNYTE_ALL_HOSTS_DIR']=str(storage/'all-hosts')
if args.paint_styles:
    # Leave the cursor in a blank cell beside an italic icon, without a shell prompt.
    env['PS1'] = ''
if args.no_system_fonts:
    fontconfig = storage / 'fonts.conf'
    fontconfig.write_text('<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd"><fontconfig><reset-dirs/><cachedir>' + str(storage / 'font-cache') + '</cachedir></fontconfig>')
    env['FONTCONFIG_FILE'] = str(fontconfig)
if args.document_preview:
    with (storage / 'config/config.yaml').open('a') as config:
        config.write('editor:\n  fast_pane_keys: true\nkeys:\n  bind:\n    normal:\n      Ctrl-Left: pane-focus-left\n      Ctrl-Right: pane-focus-right\n      Ctrl-Up: pane-focus-up\n      Ctrl-Down: pane-focus-down\n')
    import shutil
    fixtures = pathlib.Path(__file__).resolve().parents[1] / 'crates/runyte-preview/fixtures'
    for source in fixtures.iterdir():
        shutil.copyfile(source, root/source.name)
    (root/'busy.md').write_text('| a | b |\n| - | - |\n' + '| content | content |\n' * 5000)
    (root/'section.md').write_text('# First\n\n# Second\n\n')
    (root/'selection.html').write_text('<html><body style="margin:0;background:white;font:20px monospace"><p style="margin:0">Selectable text</p><a href="https://example.com">Link target</a><div style="height:2000px;width:2000px;background:#09a"></div></body></html>')
log=open(root/'window.log','w')
launch=[str(binary),'--window','--mux' if args.mux else '--ide','--config',str(storage/'config/config.yaml')]
if args.configured_mode:
    # A bare terminal window launch follows the configured mode, as a bare
    # terminal launch does; no mode flag is passed.
    config_path = storage/'config/config.yaml'
    config_path.write_text(config_path.read_text().replace('mode: ide\n', 'mode: ' + ('mux' if args.mux else 'ide') + '\n', 1))
    launch=[str(binary),'--window','--config',str(config_path)]
launch_directory = root
if args.graphical_launch:
    (storage/'config/config.yaml').write_text('mode: ' + ('mux' if args.mux else 'ide') + '\nlsp:\n  enable: false\n')
    launch=[str(binary),'--window','--graphical-launch','--config',str(storage/'config/config.yaml'),'../project/notes.txt']
    launch_directory = storage/'home'
elif args.startup_failure:
    launch=[str(binary),'--window','--graphical-launch','--config',str(storage/'config/config.yaml')]
    if args.startup_failure == 'config':
        (storage/'config/config.yaml').write_text('mode: [invalid\n')
    else:
        # IDE state is lazy, and an unavailable diagnostic log is non-fatal.
        # Select storage that startup admission must reject before any App.
        (storage/'config/config.yaml').write_text(
            'mode: ide\nlsp:\n  enable: false\nworkspace:\n  state: '
            + json.dumps(str(storage/'config/state')) + '\n')
elif not args.mux:
    launch.append(str(root/'notes.txt'))
p=subprocess.Popen(launch,cwd=launch_directory,env=env,stdout=log,stderr=log)
try:
    win=None
    # Software Vulkan initialization on a cold CI runner can outlast ten
    # seconds. Use the same bounded readiness budget as window mapping below.
    window_started = time.monotonic()
    window_deadline = window_started + 30
    while time.monotonic() < window_deadline:
        if p.poll() is not None:raise RuntimeError('editor exited '+str(p.returncode)+' '+(root/'window.log').read_text()[-3000:])
        for w in children(x.XDefaultRootWindow(d)):
            if w not in existing and name(w)==b'Runyte':
                rr=C.c_ulong();xx=C.c_int();yy=C.c_int();ww=C.c_uint();hh=C.c_uint();bb=C.c_uint();dd=C.c_uint()
                x.XGetGeometry(d,w,C.byref(rr),C.byref(xx),C.byref(yy),C.byref(ww),C.byref(hh),C.byref(bb),C.byref(dd))
                if ww.value>100 and hh.value>100:win=w;break
        if win:break
        time.sleep(.1)
    assert win, f'no window found after {time.monotonic() - window_started:.1f}s'
    for attempt in range(300):
        if p.poll() is not None:
            raise RuntimeError((root/'window.log').read_text())
        attrs=Attr();x.XGetWindowAttributes(d,win,C.byref(attrs))
        if attrs.map_state==2:break
        if attempt%50==0:print('Waiting for Runyte window to map',attrs.width,attrs.height,attrs.map_state,flush=True)
        time.sleep(.1)
    assert attrs.map_state == 2, "Runyte window did not map"
    x.XSetInputFocus(d,win,1,0);x.XFlush(d);time.sleep(1)
    def window_property(name):
        actual=C.c_ulong();fmt=C.c_int();count=C.c_ulong();after=C.c_ulong();data=C.POINTER(C.c_ubyte)()
        result=x.XGetWindowProperty(d,win,x.XInternAtom(d,name,0),0,20000,0,0,C.byref(actual),C.byref(fmt),C.byref(count),C.byref(after),C.byref(data))
        assert result == 0 and after.value == 0, name
        try:
            if fmt.value == 32:
                # Xlib expands protocol CARDINALs to native longs, which may
                # sign-extend on 64-bit hosts. The property contains 32-bit ARGB.
                return [C.cast(data,C.POINTER(C.c_ulong))[i] & 0xffffffff for i in range(count.value)]
            return C.string_at(data,count.value) if data else b''
        finally:
            if data:x.XFree(data)
    assert window_property(b'WM_CLASS').rstrip(b'\0') == b'com.runyte.Runyte\0com.runyte.Runyte', 'desktop identity'
    icon = window_property(b'_NET_WM_ICON')
    assert icon[:2] == [128,128] and len(icon) == 2 + 128*128, 'missing Runyte window icon'
    assert 0xff323232 in icon[2:] and 0xfff3f1eb in icon[2:], 'unexpected icon pixels'
    def key(sym,shift=False,ctrl=False,delay=.025):
        modifiers=[]
        if shift:modifiers.append(x.XKeysymToKeycode(d,x.XStringToKeysym(b'Shift_L')))
        if ctrl:modifiers.append(x.XKeysymToKeycode(d,x.XStringToKeysym(b'Control_L')))
        for m in modifiers:xt.XTestFakeKeyEvent(d,m,1,0)
        code=x.XKeysymToKeycode(d,x.XStringToKeysym(sym.encode()))
        assert code,sym
        xt.XTestFakeKeyEvent(d,code,1,0);xt.XTestFakeKeyEvent(d,code,0,0)
        for m in reversed(modifiers):xt.XTestFakeKeyEvent(d,m,0,0)
        x.XFlush(d);time.sleep(delay)
    def text(s,delay=.025):
        specials={'&':('7',True), '\'':('apostrophe',False), ':':('semicolon',True),' ':('space',False),'/':('slash',False),'.':('period',False),'-':('minus',False),'!':('1',True),'>':('period',True),'_':('minus',True),'\\':('backslash',False)}
        for c in s:
            sym,shift=specials.get(c,(c.lower(),c.isupper()))
            key(sym,shift,delay=delay)
    def command(s,burst=False,pause=True):
        text(':'+s,delay=0 if burst else .025);key('Return')
        if pause:time.sleep(.7)
    def close_window():
        event = XEvent()
        event.client.type = 33
        event.client.display = d
        event.client.window = win
        event.client.message_type = x.XInternAtom(d, b"WM_PROTOCOLS", 0)
        event.client.format = 32
        event.client.data.l[0] = x.XInternAtom(d, b"WM_DELETE_WINDOW", 0)
        x.XSendEvent(d, win, 0, 0, C.byref(event))
        x.XFlush(d)
        time.sleep(.5)
    def mouse(xpos, ypos):
        attr=Attr();x.XGetWindowAttributes(d,win,C.byref(attr))
        xt.XTestFakeMotionEvent(d,-1,attr.x+xpos,attr.y+ypos,0);x.XFlush(d);time.sleep(.04)
    def button(number, down):
        xt.XTestFakeButtonEvent(d,number,int(down),0);x.XFlush(d);time.sleep(.04)
    def drag(start, end, number=1, shift=False):
        shift_code=x.XKeysymToKeycode(d,x.XStringToKeysym(b'Shift_L'))
        if shift:xt.XTestFakeKeyEvent(d,shift_code,1,0)
        mouse(*start);button(number,True)
        for step in range(1,11):mouse(round(start[0]+(end[0]-start[0])*step/10),round(start[1]+(end[1]-start[1])*step/10))
        button(number,False)
        if shift:xt.XTestFakeKeyEvent(d,shift_code,0,0)
        x.XFlush(d);time.sleep(.3)
    def wheel(number, ctrl=False):
        code=x.XKeysymToKeycode(d,x.XStringToKeysym(b'Control_L'))
        if ctrl:xt.XTestFakeKeyEvent(d,code,1,0)
        button(number,True);button(number,False)
        if ctrl:xt.XTestFakeKeyEvent(d,code,0,0)
        x.XFlush(d);time.sleep(.3)
    def reset_clipboard():
        # This fixture owns an isolated X server. Remove the previous selection
        # so even a repeated copy must publish anew before it can be read.
        x.XSetSelectionOwner(d,x.XInternAtom(d,b'CLIPBOARD',0),0,0)
        x.XSync(d,0)
    def copy_key(sym='c', shift=True, ctrl=True):
        reset_clipboard()
        key(sym,shift=shift,ctrl=ctrl)
    def clipboard(mime):
        selection=x.XInternAtom(d,b'CLIPBOARD',0)
        wait_until(lambda:x.XGetSelectionOwner(d,selection),
                   'editor did not publish clipboard ownership',
                   timeout=5,alive=lambda:p.poll() is None)

        requestor=x.XCreateSimpleWindow(d,x.XDefaultRootWindow(d),0,0,1,1,0,0,0)
        prop=x.XInternAtom(d,b'RUNYTE_TEST_CLIPBOARD',0)
        target=x.XInternAtom(d,mime,0)
        x.XConvertSelection(d,selection,target,prop,requestor,0);x.XFlush(d)
        result=None
        for _ in range(100):
            while x.XPending(d):
                event=XEvent();x.XNextEvent(d,C.byref(event))
                if (event.client.type==31 and event.selection.requestor==requestor
                        and event.selection.selection==selection and event.selection.target==target):
                    assert event.selection.property==prop, 'clipboard refused requested target'
                    actual=C.c_ulong();fmt=C.c_int();count=C.c_ulong();after=C.c_ulong();data=C.POINTER(C.c_ubyte)()
                    x.XGetWindowProperty(d,requestor,prop,0,4*1024*1024,1,0,C.byref(actual),C.byref(fmt),C.byref(count),C.byref(after),C.byref(data))
                    if data:
                        result=C.string_at(data,count.value*(fmt.value//8));x.XFree(data)
            if result is not None:break
            time.sleep(.02)
        x.XDestroyWindow(d,requestor)
        assert result is not None,'clipboard did not offer '+repr(mime)
        return result
    def screenshot(label):
        r=C.c_ulong();xx=C.c_int();yy=C.c_int();w=C.c_uint();h=C.c_uint();border=C.c_uint();depth=C.c_uint()
        x.XGetGeometry(d,win,C.byref(r),C.byref(xx),C.byref(yy),C.byref(w),C.byref(h),C.byref(border),C.byref(depth))
        im=x.XGetImage(d,win,0,0,w.value,h.value,0xffffffffffffffff,2)
        assert im
        data=bytearray()
        for j in range(h.value):
            for i in range(w.value):
                pixel=x.XGetPixel(im,i,j);data.extend(((pixel>>16)&255,(pixel>>8)&255,pixel&255))
        x.XDestroyImage(im)
        if args.output:
            rows = b"".join(b"\0" + data[y * w.value * 3:(y + 1) * w.value * 3] for y in range(h.value))
            (args.output / (label + '.png')).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack("!2I5B", w.value, h.value, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
        offset = ((h.value // 2) * w.value + w.value // 2) * 3
        return data, tuple(data[offset:offset + 3])
    # First paint is required before sending input, including on software GPUs.
    for _ in range(20):
        initial, _ = screenshot('01-editor')
        if len(set(initial)) > 8:
            break
        time.sleep(.25)
    assert len(set(initial)) > 8, "first editor frame remained blank"
    if args.startup_failure:
        before, _ = screenshot('startup-failure')
        key('i'); text('must not edit'); key('Escape'); time.sleep(.5)
        after, _ = screenshot('startup-failure-after-input')
        assert before == after, 'refusal accepted editor input'
        assert p.poll() is None, 'refusal disappeared before close'
        assert (root/'notes.txt').read_text().startswith('Runyte native window')
        assert not list(storage.rglob('context.lock')), 'refusal started context services'
        assert not list(storage.glob('input-*.log')), 'refusal constructed editor input handling'
        assert not (root/'.runyte').exists(), 'refusal started workspace storage'
        assert not (storage/'config/state').exists(), 'refusal created rejected state storage'
        close_window(); p.wait(timeout=15)
        assert p.returncode != 0, 'refused startup succeeded'
        diagnostic = (root/'window.log').read_text()
        assert 'panicked at' not in diagnostic, ('refusal close panicked', diagnostic)
        expected = 'invalid YAML' if args.startup_failure == 'config' else 'overlaps per-user Runyte storage'
        assert expected in diagnostic, ('refusal lost its diagnostic', diagnostic)
        print('PASS: visible graphical ' + args.startup_failure + ' refusal persists until close without editor input')
        raise SystemExit(0)
    def pixel(xpos, ypos):
        im=x.XGetImage(d,win,xpos,ypos,1,1,0xffffffffffffffff,2)
        if not im:
            attrs=Attr(); exists=x.XGetWindowAttributes(d,win,C.byref(attrs))
            raise AssertionError(('cannot read window pixel', xpos, ypos,
                                  'editor exit', p.poll(), 'window exists', exists,
                                  'map state', attrs.map_state, 'size', attrs.width, attrs.height))
        value=x.XGetPixel(im,0,0)&0xffffff
        x.XDestroyImage(im)
        return value
    def wait_pixel(xpos, ypos, expected, message):
        deadline = time.monotonic() + 5
        while pixel(xpos, ypos) != expected and time.monotonic() < deadline:
            time.sleep(.05)
        actual = pixel(xpos, ypos)
        assert actual == expected, (message, hex(actual), hex(expected))
    def wait_text(path, expected, contains=False):
        deadline = time.monotonic() + 5
        def matches():
            text = path.read_text()
            return expected in text if contains else text == expected
        while not matches() and time.monotonic() < deadline:
            time.sleep(.05)
        assert matches(), ('saved text did not reach expected state', path.name, path.read_text())
    if not (args.paint_styles or args.paint_benchmark or args.latency or args.mux):
        # Margins left by a window that is not a whole number of cells use the
        # theme background, the same colour as empty editor cells. Standalone
        # only: below notes.txt's two lines, (600, 400) is an empty cell.
        geometry=Attr();x.XGetWindowAttributes(d,win,C.byref(geometry))
        x.XResizeWindow(d,win,1085,805);x.XFlush(d);time.sleep(1)
        empty=pixel(600,400)
        assert pixel(1083,400)==empty and pixel(600,803)==empty, ('margin differs from theme background', hex(empty), hex(pixel(1083,400)), hex(pixel(600,803)))
        x.XResizeWindow(d,win,geometry.width,geometry.height);x.XFlush(d);time.sleep(1)
    def native_states():
        states = []
        for path in sorted((storage/'native-state').glob('host-*.json')):
            try:states.append(json.loads(path.read_text()))
            except (OSError, ValueError):pass
        return states
    def wait_host(project, predicate, message, previous_attachment=None):
        if not debug_readiness:
            # Release builds have no paint witness. Preserve existing acceptance
            # timing until production exposes attachment/input readiness (#184).
            time.sleep(1)
            return None
        state = wait_until(lambda:painted_host(native_states(),project,predicate,previous_attachment),
                           message,alive=lambda:p.poll() is None)
        if args.output:
            with (args.output/'readiness.jsonl').open('a') as output:
                output.write(json.dumps({'check':message,'state':state})+'\n')
        return state
    def attachment(project):
        return next((state['attachment'] for state in native_states()
                     if state['workspace']==str(project)), None)
    def switch_workspace(project, command_text=None):
        previous = attachment(project)
        if command_text is None:
            key('w',ctrl=True);key('a')
        else:
            command(command_text,pause=False)
        wait_host(project,lambda state:state['mode']=='Normal',
                  'workspace attachment was not painted in Normal mode',previous)
    def active_state(state):
        return next((pane for pane in state['panes'] if pane['id'] == state['active_pane']), {})
    def open_preview(project, filename):
        if not debug_readiness:
            command('open '+filename);command('preview');time.sleep(1)
            return
        command('open '+filename,pause=False)
        wait_host(project, lambda state: state['mode']=='Normal' and
                  active_state(state).get('path')==str(project/filename),
                  'open did not reach the expected file in Normal mode')
        command('preview',pause=False)
        wait_host(project, lambda state: state['mode']=='Normal' and
                  active_state(state).get('path')==str(project/filename) and
                  active_state(state).get('preview') is not None,
                  'preview did not publish a capture for the active file')
    if args.mux:
        wait_host(root, lambda state: state['mode']=='Normal', 'initial host frame was not ready')
    if args.document_preview and args.mux:
        source_background = pixel(600,400)
        destination = storage/'other'
        destination.mkdir()
        subprocess.run(['git','init','-q',str(destination)],check=True,env=env)
        (destination/'other.html').write_text('<body style="margin:0"><div style="height:2000px;background:#ee00ee">Other workspace</div></body>')
        open_preview(root,'selection.html')
        wait_pixel(600,400,0x0099aa,'source workspace did not preview')
        # Burst input must wait for host routing state, without consuming h/s
        # as preview navigation or dismissing the retained capture.
        command('hsplit plain.txt',burst=True);key('Up',ctrl=True);time.sleep(.6)
        wait_pixel(350,200,0x0099aa,'persistent command burst dismissed preview')
        key('Down',ctrl=True);command('quit')
        # q belongs to the restored preview, not the command prompt or plain
        # pane that may still be painted while the host finishes closing it.
        wait_pixel(600,400,0x0099aa,'closing the plain pane did not restore the preview')
        key('q')
        wait_pixel(600,400,source_background,'source preview did not dismiss before workspace attach')
        switch_workspace(destination,'session-attach '+str(destination))
        open_preview(destination,'other.html')
        wait_pixel(600,400,0xee00ee,'destination workspace did not preview')
        switch_workspace(root)
        wait_pixel(600,400,source_background,'dismissed preview revived after workspace return')
        switch_workspace(destination)
        wait_pixel(600,400,0xee00ee,'dismissal affected another workspace capture')
        key('q');switch_workspace(root)
        command('preview',pause=False)
        wait_host(root, lambda state: active_state(state).get('preview') is not None,
                  'explicit preview did not publish a capture')
        wait_pixel(600,400,0x0099aa,'explicit preview could not reopen after dismissal')
        key('Escape');switch_workspace(destination)
        wait_pixel(600,400,source_background,'destination dismissal was not retained')
        switch_workspace(root)
        wait_pixel(600,400,source_background,'Escape dismissal revived after workspace return')
        print('Persistent preview dismissal survives workspace visits; other captures and explicit reopen remain intact', flush=True)
        raise SystemExit(0)
    if args.document_preview:
        preview_background = pixel(600,400)
        assert preview_background != 0xffffff, 'preview theme check requires a non-white editor ground'
        command('open document.html')
        command('preview'); time.sleep(2)
        screenshot('preview-html')
        assert pixel(600,400) == 0xffffff, 'HTML preview did not paint'
        key('space'); time.sleep(.5)
        screenshot('preview-hints')
        key('Escape'); time.sleep(.4)
        screenshot('preview-after-hints')
        key('Escape'); time.sleep(.4)
        screenshot('preview-source')
        assert pixel(600,400) != 0xffffff, 'Escape failed to return to source'
        command('open selection.html'); command('preview'); time.sleep(1)
        x.XResizeWindow(d,win,3000,1700);x.XFlush(d);time.sleep(1.5)
        screenshot('preview-selection-ready')
        drag((10,32),(250,32)); time.sleep(1.2)
        copy_key()
        copied = clipboard(b'UTF8_STRING')
        assert b'Selectable text' in copied, ('preview selection did not reach system clipboard',copied)
        screenshot('preview-selected')
        x.XResizeWindow(d,win,1080,800);x.XFlush(d);time.sleep(1.2)
        key('space');time.sleep(.5)
        drag((30,32),(90,32));key('Escape');time.sleep(.4)
        copy_key()
        assert clipboard(b'UTF8_STRING') == copied, 'overlay allowed hidden preview selection to change'
        mouse(40,61);button(1,True);button(1,False);time.sleep(1)
        screenshot('preview-link-hit')
        mouse(600,400)
        for _ in range(4):wheel(5)
        time.sleep(1)
        assert pixel(500,35) == 0x0099aa, 'preview did not scroll'
        screenshot('preview-scrolled')
        key('g');key('g');time.sleep(.8)
        assert pixel(500,35) == 0xffffff, 'gg failed to reach document top'
        key('j');time.sleep(.8)
        assert pixel(500,35) == 0x0099aa, 'j failed to scroll document'
        key('k');time.sleep(.8)
        assert pixel(500,35) == 0xffffff, 'k failed to scroll back'
        key('d',ctrl=True);time.sleep(.8)
        assert pixel(500,35) == 0x0099aa, 'half-page movement failed'
        key('u',ctrl=True);time.sleep(.8)
        assert pixel(500,35) == 0xffffff, 'half-page return failed'
        key('f',ctrl=True);time.sleep(.8)
        assert pixel(500,35) == 0x0099aa, 'page movement failed'
        key('g');key('g');time.sleep(.8)
        # Pause only this window's helper. Cached scrolling must still paint the
        # bottom edge, proving that it is independent of a completed redraw.
        helper_children = set()
        for task in (pathlib.Path('/proc')/str(p.pid)/'task').iterdir():
            try:
                candidates = (task/'children').read_text().split()
            except OSError:
                continue
            for child in candidates:
                try:
                    if b'\x00--helper\x00preview\x00' in (pathlib.Path('/proc')/child/'cmdline').read_bytes():
                        helper_children.add(int(child))
                except OSError:
                    pass
        assert helper_children, 'preview helper was not available for cache independence check'
        try:
            for child in helper_children: os.kill(child, signal.SIGSTOP)
            key('d',ctrl=True);time.sleep(.15)
            assert pixel(500,720) == 0x0099aa, 'cached scroll exposed an unpainted bottom edge with helper paused'
            key('u',ctrl=True);time.sleep(.15)
            assert pixel(500,35) == 0xffffff, 'cached reverse scroll failed with helper paused'
        finally:
            for child in helper_children: os.kill(child, signal.SIGCONT)
        print('Adjacent viewport cache scrolls in both directions with renderer paused', flush=True)
        before_zoom, _ = screenshot('preview-keyboard-top')
        key('equal');time.sleep(.8)
        after_zoom, _ = screenshot('preview-zoom')
        assert before_zoom != after_zoom, 'document zoom did not change raster'
        key('z');key('1');time.sleep(.8)
        reset_zoom, _ = screenshot('preview-zoom-reset')
        deadline = time.monotonic() + 5
        while before_zoom != reset_zoom and time.monotonic() < deadline:
            time.sleep(.05)
            reset_zoom, _ = screenshot('preview-zoom-reset')
        assert before_zoom == reset_zoom, 'z1 failed to restore document zoom'
        command('vsplit plain.txt');time.sleep(.5)
        key('Left',ctrl=True);time.sleep(.6)
        assert pixel(350,400) == 0x0099aa, 'focus into preview lost its rendered view'
        key('Right',ctrl=True);time.sleep(.4)
        assert pixel(350,400) == 0x0099aa, 'Ctrl-Right dismissed the preview being left'
        key('Left',ctrl=True);time.sleep(.4)
        assert pixel(350,400) == 0x0099aa, 'returning focus failed to preserve preview'
        key('j');time.sleep(.3)
        assert pixel(350,35) == 0x0099aa, 'returning focus did not restore preview navigation'
        key('k');time.sleep(.3)
        for destination, returning in [('l', 'h'), ('Right', 'Left')]:
            key('g')  # Pane focus must clear an unfinished preview navigation prefix.
            key(destination,ctrl=True);time.sleep(.3)
            assert pixel(350,400) == 0x0099aa, f'{destination} dismissed preview'
            original = (root/'plain.txt').read_text()
            key('i');text('pane focus');key('Escape');command('write')
            wait_text(root/'plain.txt', 'pane focus', contains=True)
            key('u');command('write')
            wait_text(root/'plain.txt', original)
            key(returning,ctrl=True);time.sleep(.3)
            key('j');time.sleep(.3)
            wait_pixel(350,35,0x0099aa,f'{returning} failed to restore preview navigation')
            key('k');time.sleep(.3)
        key('Right',ctrl=True);command('quit');time.sleep(.6)
        command('hsplit plain.txt',burst=True);time.sleep(.5)
        key('Up',ctrl=True);time.sleep(.6)
        assert pixel(350,200) == 0x0099aa, 'Ctrl-Up failed to focus the preview'
        key('Down',ctrl=True);time.sleep(.4)
        assert pixel(350,200) == 0x0099aa, 'Ctrl-Down dismissed the preview being left'
        key('k',ctrl=True);time.sleep(.3)
        key('j');time.sleep(.3)
        assert pixel(350,35) == 0x0099aa, 'Ctrl-k failed to restore preview navigation'
        key('j',ctrl=True);time.sleep(.3)
        assert pixel(350,200) == 0x0099aa, 'fast vertical pane motion dismissed preview'
        key('i');text('vertical focus');key('Escape');command('write')
        wait_text(root/'plain.txt', 'vertical focus', contains=True)
        command('quit');time.sleep(.6)
        key('q')
        command('open markdown.md');command('preview');time.sleep(1)
        screenshot('preview-markdown')
        x.XResizeWindow(d,win,650,700);x.XFlush(d);time.sleep(1.2)
        screenshot('preview-narrow')
        key('equal',ctrl=True);time.sleep(1)
        screenshot('preview-scaled')
        wait_pixel(600,400,preview_background,'resized Markdown preview did not use the editor theme')
        # The editor and themed preview share a ground, so that pixel alone
        # cannot prove the preview survived. Repaint the retained capture in
        # both palettes without invoking :preview again. Keep the light page
        # for the dismissal checks below, where white distinguishes it from
        # the source editor.
        config_path = storage/'config/config.yaml'
        for enabled, background in [(False, 0xffffff), (True, preview_background), (False, 0xffffff)]:
            config_text = ''.join(line for line in config_path.read_text().splitlines(keepends=True)
                                  if not line.startswith('  preview_theme_colors:'))
            config_path.write_text(config_text.replace('editor:\n',
                f'editor:\n  preview_theme_colors: {str(enabled).lower()}\n'))
            command('config-reload')
            wait_pixel(600,400,background,'font resize lost preview or live palette repaint failed')
        key('Escape');command('open drawing.svg');command('preview');time.sleep(1)
        screenshot('preview-svg')
        assert pixel(100,100) != 0xffffff, 'SVG was not graphical'
        key('Escape');command('open section.md');key('g');key('g');key('j');key('j');key('x')
        command('preview');time.sleep(1)
        screenshot('preview-section')
        drag((35,90),(190,90));time.sleep(1)
        copy_key()
        assert b'Second' in clipboard(b'UTF8_STRING'), 'selected preview lost its final character'
        key('Escape')
        command('write')
        assert (root/'section.md').read_text() == '# First\n\n# Second\n\n', 'preview modified source'
        command('render');command('render');time.sleep(.3)
        assert pixel(500,400) != 0xffffff, 'render/source toggle revived a dismissed native preview'
        command('open busy.md')
        text(':preview');key('Return');time.sleep(.05)
        key('Escape');key('i');text('Responsive ');key('Escape');command('write')
        assert (root/'busy.md').read_text().startswith('Responsive '), 'helper blocked return to source and editing'
        print('Document preview composition, overlay, Escape, clipboard, scroll, resize, scaling, SVG and selected-section checks passed', flush=True)
        raise SystemExit(0)
    if args.paint_styles:
        assert args.output and not args.mux, "style capture requires --output and standalone mode"
        command('terminal'); time.sleep(.5); text('cat styles.ansi'); key('Return'); time.sleep(.5)
        attr=Attr();x.XGetWindowAttributes(d,win,C.byref(attr))
        deadline = time.monotonic() + 15
        while True:
            pixels, _ = screenshot('styled-cells')
            last_row = b''.join(pixels[(y*attr.width+135)*3:(y*attr.width+550)*3] for y in range(400, 420))
            if sum(last_row[i:i+3] == b'\xff\x50\x5a' for i in range(0, len(last_row), 3)) > 100:
                break
            assert time.monotonic() < deadline, 'styled terminal output was not painted'
            time.sleep(.1)
        # Only fixed terminal rows: exclude dynamic titles, prompt and status text.
        crop = b''.join(pixels[(y*attr.width+9)*3:(y*attr.width+1000)*3] for y in range(20, 420))
        (args.output/'styled-cells.rgb').write_bytes(crop)
        if args.paint_reference:
            assert crop == (args.paint_reference/'styled-cells.rgb').read_bytes(), 'styled-cell pixels changed'
        text('exit'); key('Return'); time.sleep(.5); key('backslash',ctrl=True)
        close_window(); p.wait(timeout=15); assert p.returncode == 0
        print('PASS: styled-cell capture' + (' matches reference' if args.paint_reference else ''))
        raise SystemExit(0)
    if args.input_burst:
        if args.mux:
            command('open notes.txt')
        key('i')
        expected = ''.join(chr(ord('a') + n % 26) for n in range(512))
        for letter in expected:
            code = x.XKeysymToKeycode(d, x.XStringToKeysym(letter.encode()))
            xt.XTestFakeKeyEvent(d, code, 1, 0)
            xt.XTestFakeKeyEvent(d, code, 0, 0)
        x.XFlush(d); time.sleep(1)
        key('Escape'); command('write')
        for _ in range(150):
            saved = (root/'notes.txt').read_text()
            if saved.startswith(expected):
                break
            time.sleep(.1)
        if not saved.startswith(expected):
            screenshot('input-burst-failed')
            raise AssertionError(f'rapid native input was lost or reordered: saved {len(saved)} characters; prefix {saved[:80]!r}; log: ' + (root/'window.log').read_text()[-3000:])
        close_window(); p.wait(timeout=15); assert p.returncode == 0
        print('PASS: 512-character native input burst saved in order')
        raise SystemExit(0)
    if args.paint_benchmark:
        assert not args.mux, "benchmark uses a standalone window"
        x.XResizeWindow(d, win, *args.paint_window); x.XFlush(d); time.sleep(.5)
        key('i'); text('warmup'); time.sleep(.5)
        offset = (root/'window.log').stat().st_size
        text('abcdefghijklmnopqrstuvwxyz' * 4); time.sleep(.5)
        samples = []
        for line in (root/'window.log').read_bytes()[offset:].decode().splitlines():
            if line.startswith('native-paint '):
                columns, rows = map(int, line.split()[1].split('x'))
                samples.append(int(line.split()[-1].removesuffix('us')))
        assert samples, "enable RUNYTE_NATIVE_PAINT_TIMING=1"
        result = {"columns": columns, "rows": rows, "samples_us": samples,
                  "median_us": statistics.median(samples), "min_us": min(samples), "max_us": max(samples)}
        print(json.dumps(result), flush=True)
        if args.output:
            (args.output/'paint-timings.json').write_text(json.dumps(result, indent=2) + '\n')
        screenshot('benchmark-grid')
        key('Escape'); command('write')
        assert (root/'notes.txt').read_text().startswith('warmup' + 'abcdefghijklmnopqrstuvwxyz' * 4), "benchmark dropped typing"
        close_window(); p.wait(timeout=15); assert p.returncode == 0
        raise SystemExit(0)
    if args.latency:
        # Key press to the first changed pixel of the edited row, read back
        # from the X server. Keys are spaced so each one starts from an idle
        # window; this measures the latency of an isolated keystroke.
        assert not args.mux, "latency uses a standalone window"
        class XImage(C.Structure):
            _fields_ = [('width', C.c_int), ('height', C.c_int), ('xoffset', C.c_int), ('format', C.c_int),
                        ('data', C.c_void_p), ('byte_order', C.c_int), ('bitmap_unit', C.c_int),
                        ('bitmap_bit_order', C.c_int), ('bitmap_pad', C.c_int), ('depth', C.c_int),
                        ('bytes_per_line', C.c_int), ('bits_per_pixel', C.c_int)]
        def region(rx, ry, rw, rh):
            im = x.XGetImage(d, win, rx, ry, rw, rh, 0xffffffffffffffff, 2)
            assert im
            image = XImage.from_address(im)
            data = C.string_at(image.data, image.bytes_per_line * image.height)
            x.XDestroyImage(im)
            return data
        def context_switches():
            # Live threads only; the editor's threads persist while it is idle.
            total = 0
            for task in pathlib.Path(f'/proc/{p.pid}/task').iterdir():
                try:
                    for line in (task / 'status').read_text().splitlines():
                        if line.startswith(('voluntary_ctxt_switches', 'nonvoluntary_ctxt_switches')):
                            total += int(line.split()[1])
                except OSError:
                    pass
            return total
        x.XResizeWindow(d, win, 1080, 800); x.XFlush(d); time.sleep(.5)
        key('g'); key('g'); key('i'); time.sleep(.5)
        # Watch the cell row whose pixels changed most: the edited text line,
        # not a title or status marker that changes with it.
        before = region(0, 0, 1080, 800); key('x'); time.sleep(.5); after = region(0, 0, 1080, 800)
        changed = [sum(a != b for a, b in zip(before[y * 4320:(y + 1) * 4320], after[y * 4320:(y + 1) * 4320]))
                   for y in range(800)]
        cell_rows = [sum(changed[row * 20:(row + 1) * 20]) for row in range(40)]
        assert max(cell_rows), "typing did not change the window"
        band = (0, cell_rows.index(max(cell_rows)) * 20, 320, 20)
        key('BackSpace'); time.sleep(.5)
        samples = []
        for index in range(args.latency_keys):
            reference = region(*band)
            sym = 'x' if index % 2 == 0 else 'BackSpace'
            code = x.XKeysymToKeycode(d, x.XStringToKeysym(sym.encode()))
            started = time.perf_counter()
            xt.XTestFakeKeyEvent(d, code, 1, 0); xt.XTestFakeKeyEvent(d, code, 0, 0); x.XFlush(d)
            while region(*band) == reference:
                assert time.perf_counter() - started < 1, "key did not reach the screen"
            samples.append((time.perf_counter() - started) * 1000)
            time.sleep(.12 + (index % 5) * .01)
        time.sleep(1)
        switches = context_switches(); time.sleep(5)
        idle = (context_switches() - switches) / 5
        ordered = sorted(samples)
        result = {"columns": 120, "rows": 40, "keys": len(samples),
                  "median_ms": round(statistics.median(samples), 2),
                  "p90_ms": round(ordered[len(ordered) * 9 // 10], 2),
                  "max_ms": round(max(samples), 2),
                  "idle_context_switches_per_second": idle}
        print(json.dumps(result), flush=True)
        if args.output:
            (args.output/'latency.json').write_text(json.dumps(result, indent=2) + '\n')
        if args.max_idle_wakeups is not None:
            assert idle <= args.max_idle_wakeups, f"idle window woke {idle}/s"
        key('Escape'); command('write')
        assert (root/'notes.txt').read_text() == "Runyte native window\nExisting keys, panes, and terminal sessions.\n", "latency keys were not applied in order"
        close_window(); p.wait(timeout=15); assert p.returncode == 0
        raise SystemExit(0)
    if args.animations:
        def pixel():
            im=x.XGetImage(d,win,500,350,1,1,0xffffffffffffffff,2)
            assert im
            value=x.XGetPixel(im,0,0);x.XDestroyImage(im)
            return value & 0xffffff
        def sample(seconds=1):
            result=set();end=time.monotonic()+seconds
            while time.monotonic()<end:
                result.add(pixel());time.sleep(.04)
            return result
        def main_switches():
            return sum(int(line.split()[1]) for line in pathlib.Path(f'/proc/{p.pid}/status').read_text().splitlines()
                       if line.startswith(('voluntary_ctxt_switches','nonvoluntary_ctxt_switches')))
        def idle(label):
            time.sleep(.5);before=main_switches();time.sleep(2)
            rate=(main_switches()-before)/2
            assert rate <= 3, f'{label}: native main thread woke {rate}/s'
            return rate
        command('open animated.gif');time.sleep(.3)
        assert sample()=={0xff0000,0x0000ff},'animated GIF did not display both frames'
        key('percent',shift=True);time.sleep(.2)
        frozen=sample()
        assert len(frozen)==1,'selection did not pause playback'
        copy_key('y',shift=False,ctrl=False);time.sleep(.2);copied=clipboard(b'image/png')
        assert copied.startswith(b'\x89PNG')
        # PNG's first scanline/first pixel has zero left/upper predictors for
        # every filter. Check the copied color, not only stability across copies.
        assert copied[24] == 8 and copied[25] in (2,6), 'expected RGB/RGBA PNG'
        compressed=bytearray();offset=8
        while offset<len(copied):
            length=struct.unpack('!I',copied[offset:offset+4])[0]
            if copied[offset+4:offset+8]==b'IDAT':compressed.extend(copied[offset+8:offset+8+length])
            offset+=length+12
        first=zlib.decompress(compressed)[1:4]
        selected_color=next(iter(frozen))
        # Selection adds a translucent blue tint; red/blue dominance still
        # identifies the underlying solid frame without copying that tint.
        expected=b'\xff\0\0' if (selected_color >> 16) > (selected_color & 255) else b'\0\0\xff'
        assert first==expected,'copy used a different animation frame'
        time.sleep(.4);copy_key('y',shift=False,ctrl=False);time.sleep(.2)
        assert clipboard(b'image/png')==copied,'copy did not retain the selected frame'
        paused=idle('selected animation')
        key('q');time.sleep(.2)
        assert sample()=={0xff0000,0x0000ff},'clearing selection did not resume'
        x.XUnmapWindow(d,win);x.XFlush(d)
        hidden=idle('hidden animation')
        x.XMapWindow(d,win);x.XSetInputFocus(d,win,1,0);x.XFlush(d);time.sleep(.5)
        assert sample()=={0xff0000,0x0000ff},'restoring the window did not resume'
        command('open notes.txt');left=idle('preview left')
        command('open once.gif');time.sleep(.6)
        assert sample()=={0x0000ff},'finite GIF did not stop at its last frame'
        finite=idle('finished animation')
        screenshot('animated-final')
        print(json.dumps({'paused_main_wakeups':paused,'hidden_main_wakeups':hidden,'left_main_wakeups':left,'finished_main_wakeups':finite}),flush=True)
        close_window();p.wait(timeout=15);assert p.returncode==0
        print('PASS: animation frames, selection/copy pause, resume, hidden/left idle, finite loop')
        raise SystemExit(0)
    if args.window_controls:
        command('open notes.txt')
        key('percent', shift=True); copy_key(); time.sleep(.3)
        copied = clipboard(b'UTF8_STRING').decode()
        assert copied == (root/'notes.txt').read_text(), 'Ctrl+Shift+C did not publish editor selection'
        command('open pasted.txt'); key('i'); key('v', shift=True, ctrl=True); key('Escape'); command('write')
        assert (root/'pasted.txt').read_text() == copied, 'Ctrl+Shift+V did not paste copied text'
        key('percent', shift=True); reset_clipboard(); text(' cy'); time.sleep(.3)
        assert clipboard(b'UTF8_STRING').decode() == copied, 'Space c y did not publish text'
        # Plain Ctrl-v must use the same native owner, including image probing.
        command('open pasted-again.txt'); key('i'); key('v', ctrl=True); key('Escape'); command('write')
        assert (root/'pasted-again.txt').read_text() == copied, 'Ctrl-v could not read Space c y clipboard'
        command('open gradient.png'); time.sleep(1)
        drag((200,200),(400,350),shift=True); copy_key(); time.sleep(.3)
        assert clipboard(b'image/png').startswith(b'\x89PNG'), 'Ctrl+Shift+C did not copy image region'
        command('open image-paste.md'); key('i'); key('v',ctrl=True); key('Escape'); command('write')
        assert '[Image 1](' in (root/'image-paste.md').read_text(), 'native clipboard image did not paste as a reference'
        assert list((root/'.runyte/cache/images').glob('*.png')), 'image paste did not retain PNG bytes'
        (root/'paste-command.txt').write_text('touch clipboard-terminal-ok')
        command('open paste-command.txt'); key('percent', shift=True); reset_clipboard(); text(' cy')
        assert clipboard(b'UTF8_STRING').decode() == 'touch clipboard-terminal-ok'
        command('terminal'); time.sleep(.4); key('v', shift=True, ctrl=True); key('Return'); time.sleep(.4)
        assert (root/'clipboard-terminal-ok').exists(), 'clipboard paste did not reach terminal child'
        # A known first-row selection exercises native right-click routing into
        # terminal review, independently of the shell's prompt and scrollback.
        (root/'right-click.txt').write_text('\x1b[2J\x1b[HRIGHTCLICK')
        text('cat right-click.txt'); key('Return'); time.sleep(.4)
        key('backslash',ctrl=True); key('backslash',ctrl=True); time.sleep(.2)
        drag((15,30),(95,30)); time.sleep(.2)
        reset_clipboard(); mouse(40,30); button(3,True); button(3,False); time.sleep(.3)
        screenshot('terminal-right-click')
        terminal_copied = clipboard(b'UTF8_STRING').decode()
        assert terminal_copied == 'RIGHTCLICK', repr(terminal_copied)
        key('i')
        def terminal_size(name):
            text('stty size > '+name); key('Return'); time.sleep(.4)
            return tuple(map(int, (root/name).read_text().split()))
        initial = terminal_size('font-initial')
        key('equal', shift=True, ctrl=True); time.sleep(.5)
        enlarged = terminal_size('font-enlarged')
        screenshot('font-enlarged')
        assert all(a > b for a,b in zip(initial,enlarged)), (initial,enlarged)
        key('minus', ctrl=True); time.sleep(.5)
        assert terminal_size('font-restored') == initial
        assert 'font_size' not in (storage/'config/config.yaml').read_text(), 'temporary zoom changed config'
        if args.mux:
            (root/'wait.txt').write_text('Original text\n')
            text(str(binary)+' --wait wait.txt && touch wait-done'); key('Return'); time.sleep(1)
            key('i'); text('Parent edit '); key('Escape'); command('wq'); time.sleep(.5)
            assert (root/'wait.txt').read_text() == 'Parent edit Original text\n', 'wait did not open in parent window'
            assert (root/'wait-done').exists(), 'wait client did not finish successfully'
        key('equal', ctrl=True); time.sleep(.5)
        text('exit'); key('Return'); time.sleep(.4)
        close_window(); p.wait(timeout=15); assert p.returncode == 0
        # A newly opened window reads config even when its mux host already exists.
        # A bare configured launch must keep selecting mux to reach the existing host.
        (storage/'config/config.yaml').write_text('mode: ' + ('mux' if args.configured_mode else 'ide') + '\nlsp:\n  enable: false\neditor:\n  font_size: 21\n')
        existing=set(children(x.XDefaultRootWindow(d)))
        previous_attachment=attachment(root) if args.mux else None
        p=subprocess.Popen(launch,cwd=root,env=env,stdout=log,stderr=log)
        win=None
        for _ in range(150):
            for w in children(x.XDefaultRootWindow(d)):
                if w not in existing and name(w)==b'Runyte':
                    attr=Attr();x.XGetWindowAttributes(d,w,C.byref(attr))
                    if attr.map_state==2:win=w;break
            if win:break
            assert p.poll() is None,(root/'window.log').read_text()[-3000:]
            time.sleep(.1)
        assert win, 'restart did not create a window'
        x.XSetInputFocus(d,win,1,0);x.XFlush(d)
        if args.mux:
            wait_host(root,lambda state:state['mode']=='Normal',
                      'reattached host was not painted',previous_attachment)
        else:
            time.sleep(1)
        command('terminal'); time.sleep(.4)
        configured=terminal_size('font-configured')
        screenshot('font-configured')
        assert all(a > b for a,b in zip(enlarged,configured)), (enlarged,configured)
        text('exit'); key('Return'); time.sleep(.4); close_window(); p.wait(timeout=15)
        assert p.returncode == 0
        print('PASS: native clipboard copy/paste, terminal paste, font resizing, restart config' + (', parent editor wait' if args.mux else ''))
        raise SystemExit(0)
    if args.mux:command('open notes.txt')
    key('i');text('Native edit ');key('Escape');command('write')
    assert (root/'notes.txt').read_text().startswith('Native edit '),'typing or save failed'
    command('open gradient.png');time.sleep(2);image_pixels,_=screenshot('02-image');assert len(set(image_pixels)) > 100
    key('equal');key('equal');time.sleep(.5);zoomed,_=screenshot('02a-image-zoom');assert zoomed[(300*1080+200)*3:(300*1080+200)*3+3] != image_pixels[(300*1080+200)*3:(300*1080+200)*3+3],'keyboard zoom did not change image pixels'
    for direction in ['h','j','k','l']:
        before_pan,_=screenshot('02a-before-'+direction)
        key(direction);time.sleep(.2);after_pan,_=screenshot('02a-pan-'+direction)
        assert after_pan != before_pan, 'zoomed image did not pan with '+direction
    drag((500,350),(650,420),number=2);panned,_=screenshot('02b-image-pan');assert panned != zoomed,'middle-drag did not pan image'
    mouse(500,350);wheel(4,ctrl=True);wheel_pixels,_=screenshot('02c-pointer-zoom');assert wheel_pixels != panned,'Ctrl-wheel did not zoom'
    key('z');key('f');time.sleep(.5)
    drag((200,200),(400,350),shift=True);copy_key('y',shift=False,ctrl=False);time.sleep(.5)
    region=clipboard(b'image/png');assert region.startswith(b'\x89PNG'),'region clipboard is not a PNG'
    assert 1 < struct.unpack('!I',region[16:20])[0] < width,'copied region did not crop image'
    screenshot('02d-region-selection')
    key('equal');time.sleep(.2)
    key('g');time.sleep(.4);hint_image,_=screenshot('02e-image-hints');assert len(set(hint_image)) > 100, 'hints hid image'
    key('Escape');time.sleep(.2)
    key('Escape');time.sleep(.2)  # Fit before clearing the selected region.
    copy_key('y',shift=False,ctrl=False);time.sleep(.2)
    assert clipboard(b'image/png') == region, 'image fit Escape cleared its region selection'
    key('Escape');time.sleep(.2)  # Clear the selected region.
    key('Escape');time.sleep(.3);screenshot('02f-image-explorer')
    key('Return');time.sleep(.4);_,reopened_image=screenshot('02g-image-reopened')
    command('open pages.pdf');time.sleep(2);first_page,first_color=screenshot('03-pdf-first');assert first_color[2] > first_color[0] + 100, first_color
    # Left-drag across the first line selects real PDF words, not page markers.
    drag((130,155),(500,155));copy_key('y',shift=False,ctrl=False);time.sleep(.3)
    assert clipboard(b'UTF8_STRING').decode()=='Hello Runyte','PDF selection did not copy real text'
    screenshot('03a-pdf-selection')
    key('equal');time.sleep(.3);zoomed_pdf,_=screenshot('03b-pdf-zoom')
    key('j');time.sleep(.3);panned_pdf,panned_color=screenshot('03c-pdf-pan')
    assert panned_pdf != zoomed_pdf, 'j did not pan the zoomed PDF'
    assert panned_color[2] > panned_color[0] + 100, 'j changed the zoomed PDF page'
    key('k');time.sleep(.2)
    key('g');key('Escape');time.sleep(.2)
    _,still_zoomed_color=screenshot('03d-pdf-prefix-dismissed')
    assert still_zoomed_color[2] > still_zoomed_color[0] + 100, 'prefix Escape left the PDF'
    key('Escape');time.sleep(.3);_,fitted_color=screenshot('03e-pdf-fit-with-selection')
    assert fitted_color[2] > fitted_color[0] + 100, 'zoom Escape left the PDF'
    # The first Escape fitted the page without clearing the selected words.
    copy_key('y',shift=False,ctrl=False);time.sleep(.2)
    assert clipboard(b'UTF8_STRING').decode()=='Hello Runyte', 'fit Escape cleared the PDF selection'
    key('Escape');key('v');key('l');copy_key('y',shift=False,ctrl=False);time.sleep(.3)
    assert clipboard(b'UTF8_STRING').decode()=='Hello Runyte','keyboard PDF selection failed'
    key('Escape');key('j');time.sleep(.15);second_page,second_color=screenshot('04-pdf-second');assert second_color[0] > second_color[2] + 100, second_color
    key('equal')
    for previous,next_page in [('p','n'),('b','f'),('u','d')]:
        key(previous,ctrl=True);time.sleep(.3);_,page_color=screenshot('04-shortcut-'+previous)
        assert page_color[2] > page_color[0] + 100, 'previous-page shortcut failed at zoom: '+previous
        key(next_page,ctrl=True);time.sleep(.3);_,page_color=screenshot('04-shortcut-'+next_page)
        assert page_color[0] > page_color[2] + 100, 'next-page shortcut failed at zoom: '+next_page
    key('Escape');time.sleep(.2)  # Return to fit before testing the page-buffer step.
    key('g');time.sleep(.4);_,hint_color=screenshot('04a-pdf-hints');assert hint_color[0] > hint_color[2] + 100, 'hints hid PDF'
    mouse(80,40);button(1,True);button(1,False)
    mouse(200,650);button(1,True);button(1,False)  # Hints must not select hidden page rows.
    key('Escape');time.sleep(.2)  # Cancel the key prefix, stay in preview.
    _,after_hint_click=screenshot('04a-after-hint-click');assert after_hint_click[0] > after_hint_click[2] + 100, 'hint click changed the PDF page'
    key('Escape');time.sleep(.4);_,rows_color=screenshot('04b-page-buffer');assert rows_color[0] < 100, 'Escape did not show page rows'
    key('g');key('g');key('Return');time.sleep(.4);_,picked_color=screenshot('04c-picked-first');assert picked_color[2] > picked_color[0] + 100, picked_color
    key('Escape');time.sleep(.3);key('j');key('Return');time.sleep(.4);_,picked_color=screenshot('04d-picked-second');assert picked_color[0] > picked_color[2] + 100, picked_color
    key('Escape');time.sleep(.3);key('Escape');time.sleep(.3);screenshot('04e-pdf-explorer')
    key('Return');time.sleep(.4);_,reopened_color=screenshot('04f-pdf-reopened');assert reopened_color[0] > reopened_color[2] + 100, 'PDF page was not retained'
    key('space');time.sleep(.5);screenshot('05-key-hints');key('Escape')
    x.XResizeWindow(d, win, 1000, 700);x.XFlush(d);time.sleep(.5)
    key('w', ctrl=True); key('v'); time.sleep(.5)
    command('open notes.txt'); screenshot('06-split')
    command('terminal'); time.sleep(.5)
    text('printf native-terminal-ok > terminal-result.txt'); key('Return'); time.sleep(.5)
    assert (root/'terminal-result.txt').read_text() == 'native-terminal-ok', 'terminal input did not reach shell'
    text('cat terminal-result.txt'); key('Return'); time.sleep(.5)
    screenshot('07-terminal')
    if args.mux:
        key('backslash', ctrl=True)
        command('open notes.txt'); key('i'); text('Unsaved '); key('Escape')
        command('quit-all'); assert p.poll() is None, 'quit discarded protected session state'
        destination = storage / 'other'
        destination.mkdir()
        subprocess.run(['git','init','-q',str(destination)],check=True,env=env)
        switch_workspace(destination,'session-attach '+str(destination))
        switch_workspace(root)  # Return to the protected source.
        switch_workspace(destination)  # Back to the clean destination.
        switch_workspace(root,'quit-all')
        assert p.poll() is None, 'quit did not reuse the window for the source session'
        close_window();p.wait(timeout=15);assert p.returncode == 0
        assert not (root/'notes.txt').read_text().startswith('Unsaved ')
        # A real terminal client takes over without a second attachment loop.
        import pty, select, fcntl, termios
        master, slave = pty.openpty()
        fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack('HHHH',40,120,0,0))
        terminal = subprocess.Popen([str(binary),'--mux','--config',str(storage/'config/config.yaml')],cwd=root,env=env,stdin=slave,stdout=slave,stderr=slave,start_new_session=True)
        os.close(slave)
        try:
            output = bytearray();deadline=time.monotonic()+15
            while b'--window' not in output and time.monotonic()<deadline:
                if select.select([master],[],[],.1)[0]:output.extend(os.read(master,65536))
            assert b'Media viewing needs' in output and b'--window' in output, output[-2000:]
            os.write(master,b':detach\r')
            assert wait_pty_exit(terminal, master) == 0
        finally:
            try:
                stop_process(terminal)
            finally:
                os.close(master)
        existing=set(children(x.XDefaultRootWindow(d)))
        previous_attachment=attachment(root) if args.mux else None
        p=subprocess.Popen(launch,cwd=root,env=env,stdout=log,stderr=log)
        win=None
        for _ in range(150):
            for w in children(x.XDefaultRootWindow(d)):
                if w not in existing and name(w)==b'Runyte':
                    attr=Attr();x.XGetWindowAttributes(d,w,C.byref(attr))
                    if attr.map_state==2:win=w;break
            if win:break
            assert p.poll() is None,(root/'window.log').read_text()[-3000:]
            time.sleep(.1)
        assert win,'reattachment did not create a window'
        x.XSetInputFocus(d,win,1,0);x.XFlush(d)
        if args.mux:
            wait_host(root,lambda state:state['mode']=='Normal',
                      'reattached host was not painted',previous_attachment)
        else:
            time.sleep(1)
        screenshot('08-reattached');command('write')
        assert (root/'notes.txt').read_text().startswith('Unsaved Native edit '), 'handoff lost unsaved text or quit fallback selected the wrong session'
        close_window();p.wait(timeout=15);assert p.returncode==0
    else:
        text('exit'); key('Return'); time.sleep(.5)
        key('backslash', ctrl=True)
        # Closing with dirty text must refuse; subsequently saving and closing exits.
        command('open notes.txt'); key('i'); text('Unsaved '); key('Escape')
        close_window(); assert p.poll() is None, 'dirty close discarded changes'
        assert not (root/'notes.txt').read_text().startswith('Unsaved ')
        screenshot('08-dirty-refusal')
        command('write'); close_window(); p.wait(timeout=15)
        assert p.returncode==0,p.returncode
    print('PASS: first paint, window identity/icon, key-driven edit/save, image, PDF paging/page-buffer/back navigation/text selection, zoom/pan/region clipboard, hints, split, terminal; ' + ('persistent detach, terminal/window handoff, unsaved state, live child, switching, quit fallback' if args.mux else 'dirty close refusal, quit'))
except Exception:
    # Preserve evidence before the fixture and its host logs are removed.
    # Only fixture-owned logs are read; keep CI failure output bounded.
    log.flush()
    print('Native acceptance failed; editor exit status:', p.poll(), flush=True)
    if args.output:
        try:
            screenshot('failure')
            (args.output/'host-state.json').write_text(json.dumps(native_states(),indent=2))
        except Exception as error:
            print('Could not capture failure state:', error, flush=True)
    diagnostics = [root/'window.log'] + [path for path in sorted(storage.rglob('*.log'))
                                       if path != root/'window.log']
    for diagnostic in diagnostics[:8]:
        try:
            with diagnostic.open('rb') as stream:
                stream.seek(0, os.SEEK_END)
                limit = 131072 if diagnostic.name.startswith('input-') else 32768
                stream.seek(max(0, stream.tell() - limit))
                tail = stream.read(limit).decode(errors='replace')
            print('Fixture log:', diagnostic.relative_to(storage), '\n' + tail, flush=True)
            if args.output:
                name = '__'.join(diagnostic.relative_to(storage).parts)
                (args.output/name).write_text(tail)
        except OSError as error:
            print('Could not read fixture log:', error, flush=True)
    raise
finally:
    cleanup_errors = []
    try:
        stop_process(p)
    finally:
        try:
            if args.mux:
                for project in [root, storage/'other']:
                    try:
                        # A project may already have been stopped by quit-all,
                        # or never started after an earlier fixture failure.
                        subprocess.run([str(binary),'--session-stop','--force',str(project)],cwd=root,env=env,stdout=log,stderr=log,timeout=15)
                    except (OSError, subprocess.SubprocessError) as error:
                        cleanup_errors.append(f'{project.name}: {error}')
        finally:
            log.close()
            fixture.cleanup()
        if cleanup_errors:
            raise RuntimeError('Could not stop fixture hosts: ' + '; '.join(cleanup_errors))
