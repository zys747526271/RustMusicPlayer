"""基于 PrintWindow 的可靠窗口截图（不受窗口遮挡 / DWM 合成影响）。

用法: python tools/capture_pw.py out.png [标题]
默认标题为「韵律Music」。截图为窗口客户区物理像素，兼容 150% 缩放。
"""
import sys
import ctypes
from ctypes import wintypes
from PIL import Image

u = ctypes.windll.user32
g = ctypes.windll.gdi32
try:
    u.SetProcessDPIAware()
except Exception:
    pass

title = sys.argv[2] if len(sys.argv) > 2 else "韵律Music"
out = sys.argv[1]
hwnd = u.FindWindowW(None, title)
if not hwnd:
    # 退而求其次：按进程名找主窗口
    raise SystemExit("WINDOW_NOT_FOUND")

r = wintypes.RECT()
u.GetWindowRect(hwnd, ctypes.byref(r))
w, h = r.right - r.left, r.bottom - r.top

hdc_screen = u.GetDC(0)
mem = g.CreateCompatibleDC(hdc_screen)
bmp = g.CreateCompatibleBitmap(hdc_screen, w, h)
g.SelectObject(mem, bmp)
ok = u.PrintWindow(hwnd, mem, 2)  # PW_RENDERFULLCONTENT

class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG),
        ("biHeight", wintypes.LONG), ("biPlanes", wintypes.WORD),
        ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
        ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
        ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD),
        ("biClrImportant", wintypes.DWORD),
    ]

bi = BITMAPINFOHEADER()
bi.biSize = ctypes.sizeof(bi)
bi.biWidth, bi.biHeight = w, h
bi.biPlanes, bi.biBitCount = 1, 32
buf = ctypes.create_string_buffer(w * h * 4)
g.GetDIBits(mem, bmp, 0, h, buf, ctypes.byref(bi), 0)

# DIB 为自下而上的 BGRA
img = Image.frombuffer("RGBA", (w, h), buf.raw, "raw", "BGRA", 0, 1)
img = img.transpose(Image.Transpose.FLIP_TOP_BOTTOM).convert("RGB")
img.save(out)

g.DeleteObject(bmp)
g.DeleteDC(mem)
u.ReleaseDC(0, hdc_screen)
print(f"CAPTURED {w}x{h} -> {out} (PrintWindow ok={ok})")
