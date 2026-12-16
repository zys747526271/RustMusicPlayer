"""窗口交互助手：强制激活播放器窗口（绕过 Windows 前台锁定）。

用法:
  python tools/window.py activate
  python tools/window.py state
"""
import sys
import ctypes
from ctypes import wintypes

u = ctypes.windll.user32
k = ctypes.windll.kernel32
try:
    u.SetProcessDPIAware()
except Exception:
    pass

TITLE = "韵律Music"

def find():
    h = u.FindWindowW(None, TITLE)
    if not h:
        print("WINDOW_NOT_FOUND")
        sys.exit(1)
    return h

def force_foreground(hwnd):
    # ShowWindow restore
    u.ShowWindow(hwnd, 9)
    #  AttachThreadInput 到当前前台线程，绕过前台锁定
    fg = u.GetForegroundWindow()
    if fg == hwnd:
        return True
    cur_tid = k.GetCurrentThreadId()
    fg_tid = u.GetWindowThreadProcessId(fg, None)
    hwnd_tid = u.GetWindowThreadProcessId(hwnd, None)
    attached_fg = False
    attached_hwnd = False
    if fg_tid and fg_tid != cur_tid:
        attached_fg = u.AttachThreadInput(cur_tid, fg_tid, True)
    if hwnd_tid and hwnd_tid != cur_tid:
        attached_hwnd = u.AttachThreadInput(cur_tid, hwnd_tid, True)
    try:
        u.BringWindowToTop(hwnd)
        u.SetForegroundWindow(hwnd)
        u.SetActiveWindow(hwnd)
    finally:
        if attached_fg:
            u.AttachThreadInput(cur_tid, fg_tid, False)
        if attached_hwnd:
            u.AttachThreadInput(cur_tid, hwnd_tid, False)
    return u.GetForegroundWindow() == hwnd

if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "state"
    h = find()
    if cmd == "activate":
        ok = force_foreground(h)
        print("ACTIVATED" if ok else "ACTIVATE_FAILED")
    elif cmd == "state":
        fg = u.GetForegroundWindow()
        print(f"hwnd={h} fg={fg} is_fg={fg==h} iconic={u.IsIconic(h)} visible={u.IsWindowVisible(h)}")
