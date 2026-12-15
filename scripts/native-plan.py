#!/usr/bin/env python3
"""Drives a running nsh Linux host window from a simple plan file.

Used by scripts/native-shot.sh when NSH_SHOT_PLAN is set: clicks with XTest,
resizes and moves the window through Xlib, and saves cropped screenshots with
scrot. Plan lines (blank lines and # comments ignored):

    click X Y
    move X Y [SLEEP]   # moves the pointer; optional wait (default 0.1s)
    down [SLEEP]       # button-1 down; optional wait (default 0.1s)
    up [SLEEP]         # button-1 up; optional wait (default 0.1s)
    key KEYSYM
    scroll X Y STEPS   # wheel down STEPS times (negative scrolls up)
    resize W H
    sleep SECONDS
    shot PATH
    frames PREFIX COUNT INTERVAL   # rapid window frames PREFIX-0000.png ...
"""
import ctypes
import ctypes.util
import hashlib
import os
import re
import subprocess
import sys
import time

TITLE = "Clash Verge"

libX11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
libXtst = ctypes.CDLL(ctypes.util.find_library("Xtst") or "libXtst.so.6")

libX11.XOpenDisplay.argtypes = [ctypes.c_char_p]
libX11.XOpenDisplay.restype = ctypes.c_void_p
libX11.XFlush.argtypes = [ctypes.c_void_p]
libX11.XResizeWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_uint, ctypes.c_uint]
libX11.XMoveWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int]
libX11.XUnmapWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
libXtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
libXtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
libXtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
libX11.XStringToKeysym.argtypes = [ctypes.c_char_p]
libX11.XStringToKeysym.restype = ctypes.c_ulong
libX11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
libX11.XKeysymToKeycode.restype = ctypes.c_uint

display = libX11.XOpenDisplay(None)
if not display:
    raise SystemExit("native-plan: cannot open the X display")


def window_id():
    out = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True)
    for line in out.splitlines():
        if f'"{TITLE}"' in line:
            match = re.search(r"(0x[0-9a-fA-F]+)", line)
            if match:
                return int(match.group(1), 16)
    raise SystemExit(f"native-plan: no window titled {TITLE!r}")


def geometry(wid):
    out = subprocess.check_output(["xwininfo", "-id", hex(wid)], text=True)
    width = int(re.search(r"Width:\s*(\d+)", out).group(1))
    height = int(re.search(r"Height:\s*(\d+)", out).group(1))
    x = int(re.search(r"Absolute upper-left X:\s*(-?\d+)", out).group(1))
    y = int(re.search(r"Absolute upper-left Y:\s*(-?\d+)", out).group(1))
    return x, y, width, height


def click(x, y, button=1):
    libXtst.XTestFakeMotionEvent(display, -1, int(x), int(y), 0)
    libX11.XFlush(display)
    time.sleep(0.05)
    libXtst.XTestFakeButtonEvent(display, button, 1, 0)
    libX11.XFlush(display)
    time.sleep(0.04)
    libXtst.XTestFakeButtonEvent(display, button, 0, 0)
    libX11.XFlush(display)


def shot(path, wid):
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    x, y, width, height = geometry(wid)
    area = f"{x},{y},{width},{height}"
    prev = None
    for _ in range(60):
        time.sleep(0.2)
        tmp = path + ".tmp.png"
        subprocess.run(["scrot", "-z", "-a", area, tmp], check=True)
        with open(tmp, "rb") as handle:
            data = handle.read()
        digest = hashlib.md5(data).hexdigest()
        if digest == prev and len(data) > 10000:
            os.replace(tmp, path)
            print(f"shot {path} ({width}x{height}, {len(data)} bytes)")
            return
        prev = digest
    os.replace(path + ".tmp.png", path)
    print(f"shot {path} (unstable)")


wid = window_id()
for raw in open(sys.argv[1], encoding="utf-8"):
    line = raw.strip()
    if not line or line.startswith("#"):
        continue
    parts = line.split()
    command, args = parts[0], parts[1:]
    if command == "click":
        click(int(args[0]), int(args[1]))
    elif command == "move":
        libXtst.XTestFakeMotionEvent(display, -1, int(args[0]), int(args[1]), 0)
        libX11.XFlush(display)
        time.sleep(float(args[2]) if len(args) > 2 else 0.1)
    elif command == "down":
        libXtst.XTestFakeButtonEvent(display, 1, 1, 0)
        libX11.XFlush(display)
        time.sleep(float(args[0]) if args else 0.1)
    elif command == "up":
        libXtst.XTestFakeButtonEvent(display, 1, 0, 0)
        libX11.XFlush(display)
        time.sleep(float(args[0]) if args else 0.1)
    elif command == "key":
        keysym = libX11.XStringToKeysym(args[0].encode())
        keycode = libX11.XKeysymToKeycode(display, keysym)
        libXtst.XTestFakeKeyEvent(display, keycode, 1, 0)
        libXtst.XTestFakeKeyEvent(display, keycode, 0, 0)
        libX11.XFlush(display)
        time.sleep(0.1)
    elif command == "scroll":
        x, y, steps = int(args[0]), int(args[1]), int(args[2])
        libXtst.XTestFakeMotionEvent(display, -1, x, y, 0)
        libX11.XFlush(display)
        time.sleep(0.05)
        button = 5 if steps >= 0 else 4
        for _ in range(abs(steps)):
            libXtst.XTestFakeButtonEvent(display, button, 1, 0)
            libXtst.XTestFakeButtonEvent(display, button, 0, 0)
            libX11.XFlush(display)
            time.sleep(0.04)
    elif command == "resize":
        libX11.XResizeWindow(display, wid, int(args[0]), int(args[1]))
        libX11.XFlush(display)
        time.sleep(0.4)
    elif command == "sleep":
        time.sleep(float(args[0]))
    elif command == "shot":
        shot(args[0], wid)
    elif command == "frames":
        prefix, count, interval = args[0], int(args[1]), float(args[2])
        os.makedirs(os.path.dirname(prefix) or ".", exist_ok=True)
        x, y, width, height = geometry(wid)
        area = f"{x},{y},{width},{height}"
        for index in range(count):
            subprocess.run(
                ["scrot", "-z", "-a", area, f"{prefix}-{index:04d}.png"],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            time.sleep(interval)
        print(f"frames {prefix}-0000.png .. {prefix}-{count - 1:04d}.png")
    else:
        raise SystemExit(f"native-plan: unknown command {command}")
