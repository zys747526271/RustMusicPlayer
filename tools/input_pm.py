"""通过 PostMessage 向播放器窗口发送鼠标消息（绕过前台锁定 / 锁屏隔离）。

坐标是窗口客户区坐标（该应用无边框，客户区 == 窗口区）。

用法:
  python tools/input_pm.py move X Y
  python tools/input_pm.py click X Y [left|right] [count]
  python tools/input_pm.py drag X1 Y1 X2 Y2
  python tools/input_pm.py wheel X Y delta   # delta 为 120 的倍数，正上负下
"""
import sys
import ctypes
import time
from ctypes import wintypes

u = ctypes.windll.user32
try:
    u.SetProcessDPIAware()
except Exception:
    pass

TITLE = "韵律Music"
HWND = u.FindWindowW(None, TITLE)
if not HWND:
    raise SystemExit("WINDOW_NOT_FOUND")

WM_MOUSEMOVE = 0x0200
WM_LBUTTONDOWN = 0x0201
WM_LBUTTONUP = 0x0202
WM_RBUTTONDOWN = 0x0204
WM_RBUTTONUP = 0x0205
WM_MOUSEWHEEL = 0x020A

MK_LBUTTON = 0x0001
MK_RBUTTON = 0x0002


def lp(x, y):
    return (int(y) << 16) | (int(x) & 0xFFFF)


def post(msg, x, y, wparam=0):
    u.PostMessageW(HWND, msg, wparam, lp(x, y))


def move(x, y):
    post(WM_MOUSEMOVE, x, y)


def click(x, y, button="left", count=1):
    move(x, y)
    time.sleep(0.05)
    if button == "right":
        down, up, flag = WM_RBUTTONDOWN, WM_RBUTTONUP, MK_RBUTTON
    else:
        down, up, flag = WM_LBUTTONDOWN, WM_LBUTTONUP, MK_LBUTTON
    for _ in range(count):
        post(down, x, y, flag)
        time.sleep(0.04)
        post(up, x, y, 0)
        time.sleep(0.08)


def drag(x1, y1, x2, y2):
    move(x1, y1)
    time.sleep(0.05)
    post(WM_LBUTTONDOWN, x1, y1, MK_LBUTTON)
    steps = 16
    for i in range(1, steps + 1):
        x = int(x1 + (x2 - x1) * i / steps)
        y = int(y1 + (y2 - y1) * i / steps)
        move(x, y)
        time.sleep(0.02)
    post(WM_LBUTTONUP, x2, y2, 0)


def wheel(x, y, delta):
    # WPARAM 高 16 位为 delta，低 16 位为按键状态
    wparam = (delta & 0xFFFF) << 16
    post(WM_MOUSEWHEEL, x, y, wparam)


if __name__ == "__main__":
    cmd = sys.argv[1]
    try:
        if cmd == "move":
            move(int(sys.argv[2]), int(sys.argv[3]))
        elif cmd == "click":
            click(int(sys.argv[2]), int(sys.argv[3]),
                  sys.argv[4] if len(sys.argv) > 4 else "left",
                  int(sys.argv[5]) if len(sys.argv) > 5 else 1)
        elif cmd == "drag":
            drag(*map(int, sys.argv[2:6]))
        elif cmd == "wheel":
            wheel(int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]))
        print(f"POSTED {cmd} hwnd={HWND}")
    except Exception as e:
        print("ERR", e)
