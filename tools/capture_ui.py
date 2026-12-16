"""临时窗口截图脚本：抓取播放器窗口，输出缩小位图供目视检查。用完即删。"""
import ctypes
from ctypes import wintypes
import struct

user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32

hwnd = user32.FindWindowW(None, "音乐")
if not hwnd:
    raise SystemExit("WINDOW_NOT_FOUND")

rect = wintypes.RECT()
user32.GetWindowRect(hwnd, ctypes.byref(rect))
w, h = rect.right - rect.left, rect.bottom - rect.top

mem_dc = gdi32.CreateCompatibleDC(0)
bitmap = gdi32.CreateCompatibleBitmap(user32.GetDC(0), w, h)
gdi32.SelectObject(mem_dc, bitmap)
user32.PrintWindow(hwnd, mem_dc, 0)


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG),
        ("biHeight", wintypes.LONG), ("biPlanes", wintypes.WORD),
        ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
        ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
        ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD),
        ("biClrImportant", wintypes.DWORD),
    ]


info = BITMAPINFOHEADER()
info.biSize = ctypes.sizeof(info)
info.biWidth, info.biHeight = w, h
info.biPlanes, info.biBitCount = 1, 24
buf = ctypes.create_string_buffer(w * h * 4)
gdi32.GetDIBits(mem_dc, bitmap, 0, h, buf, ctypes.byref(info), 0)

# 缩小到 60% 便于查看
scale = 0.6
sw, sh = int(w * scale), int(h * scale)
row_size = ((w * 3 + 3) // 4) * 4
out_row = ((sw * 3 + 3) // 4) * 4
rows = bytearray()
for sy in range(sh):
    src_y = int(sy / scale)
    row = bytearray()
    for sx in range(sw):
        x = int(sx / scale)
        o = src_y * row_size + x * 3
        b, g, r = buf.raw[o], buf.raw[o + 1], buf.raw[o + 2]
        row += bytes((b, g, r))
    row += bytes(out_row - len(row))
    rows += row

header = b"BM" + struct.pack("<IHHI", 54 + len(rows), 0, 0, 54)
dib = struct.pack("<IiiHHIIiiII", 40, sw, sh, 1, 24, 0, len(rows), 0, 0, 0, 0)
with open(r"D:\work\program\RustMusicPlayer\data\ui_preview.bmp", "wb") as f:
    f.write(header)
    f.write(dib)
    f.write(rows)

gdi32.DeleteObject(bitmap)
gdi32.DeleteDC(mem_dc)
print(f"CAPTURED {w}x{h} -> {sw}x{sh}")
