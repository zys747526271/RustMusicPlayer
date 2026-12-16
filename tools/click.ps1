param(
    [int]$X = 0,
    [int]$Y = 0,
    [int]$Count = 1,
    [int]$Gap = 120,
    [int]$Wheel = 0,
    [string]$Button = "left",
    [int]$DragToX = -1,
    [int]$DragToY = -1
)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Mouse2 {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, int data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@
# 声明 DPI 感知，使点击坐标与 150% 缩放下的物理像素截图一致
[Mouse2]::SetProcessDPIAware() | Out-Null
$proc = Get-Process -Name rust_music_player -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $proc) { Write-Output "PROCESS_NOT_FOUND"; exit 1 }
$h = $proc.MainWindowHandle
if ($h -eq [IntPtr]::Zero) { Write-Output "WINDOW_NOT_FOUND"; exit 1 }
[Mouse2]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 250
$r = New-Object Mouse2+RECT
[Mouse2]::GetClientRect($h, [ref]$r) | Out-Null
$pt = New-Object Mouse2+POINT
[Mouse2]::ClientToScreen($h, [ref]$pt) | Out-Null
$sx = $pt.X + $X
$sy = $pt.Y + $Y
[Mouse2]::SetCursorPos($sx, $sy) | Out-Null
Start-Sleep -Milliseconds 150
if ($Wheel -ne 0) {
    for ($i = 0; $i -lt [Math]::Abs($Wheel); $i++) {
        $delta = if ($Wheel -gt 0) { 120 } else { -120 }
        [Mouse2]::mouse_event(0x0800, 0, 0, $delta, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 70
    }
    Write-Output "WHEELED $Wheel at client ($X,$Y)"
    exit 0
}
$down = if ($Button -eq "right") { 0x0008 } else { 0x0002 }
$up = if ($Button -eq "right") { 0x0010 } else { 0x0004 }
if ($DragToX -ge 0 -and $DragToY -ge 0) {
    $tx = $pt.X + $DragToX
    $ty = $pt.Y + $DragToY
    [Mouse2]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 120
    $steps = 12
    for ($i = 1; $i -le $steps; $i++) {
        $mx = [int]($sx + ($tx - $sx) * $i / $steps)
        $my = [int]($sy + ($ty - $sy) * $i / $steps)
        [Mouse2]::SetCursorPos($mx, $my) | Out-Null
        Start-Sleep -Milliseconds 25
    }
    [Mouse2]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
    Write-Output "DRAGGED ($X,$Y) -> ($DragToX,$DragToY)"
    exit 0
}
for ($i = 0; $i -lt $Count; $i++) {
    [Mouse2]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
    [Mouse2]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
    if ($i -lt $Count - 1) { Start-Sleep -Milliseconds $Gap }
}
Write-Output "CLICKED $Count at client ($X,$Y) screen ($sx,$sy)"
