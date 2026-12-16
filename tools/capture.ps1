param(
    [string]$Out = "tools/shot.png",
    [int]$Width = 0,
    [int]$Height = 0,
    [int]$X = 40,
    [int]$Y = 20,
    [switch]$Fast
)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Cap {
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@
# 声明 DPI 感知，避免 150% 缩放下 GetClientRect 返回逻辑像素导致截图不完整
[Cap]::SetProcessDPIAware() | Out-Null
$proc = Get-Process -Name rust_music_player -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $proc) { Write-Output "PROCESS_NOT_FOUND"; exit 1 }
$h = $proc.MainWindowHandle
if ($h -eq [IntPtr]::Zero) { Write-Output "WINDOW_NOT_FOUND"; exit 1 }
if ([Cap]::IsIconic($h)) { [Cap]::ShowWindow($h, 9) | Out-Null; Start-Sleep -Milliseconds 500 }
if ($Width -gt 0 -and $Height -gt 0) {
    [Cap]::MoveWindow($h, $X, $Y, $Width, $Height, $true) | Out-Null
    Start-Sleep -Milliseconds 700
}
if (-not $Fast) {
    [Cap]::SetForegroundWindow($h) | Out-Null
    Start-Sleep -Milliseconds 500
}
$r = New-Object Cap+RECT
[Cap]::GetClientRect($h, [ref]$r) | Out-Null
$pt = New-Object Cap+POINT
[Cap]::ClientToScreen($h, [ref]$pt) | Out-Null
$w = $r.Right - $r.Left
$ht = $r.Bottom - $r.Top
$bmp = New-Object System.Drawing.Bitmap($w, $ht)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($pt.X, $pt.Y, 0, 0, (New-Object System.Drawing.Size($w, $ht)))
$path = Join-Path (Get-Location) $Out
$dir = Split-Path $path -Parent
if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }
$bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
Write-Output ("CAPTURED {0}x{1} at ({2},{3}) -> {4}" -f $w, $ht, $pt.X, $pt.Y, $Out)
