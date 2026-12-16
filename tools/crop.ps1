param(
    [string]$In = "tools/shot.png",
    [string]$Out = "tools/crop.png",
    [int]$X = 0,
    [int]$Y = 0,
    [int]$W = 400,
    [int]$H = 300,
    [double]$Scale = 2.0
)
Add-Type -AssemblyName System.Drawing
$src = [System.Drawing.Image]::FromFile((Join-Path (Get-Location) $In))
$w = [int]($W * $Scale)
$h = [int]($H * $Scale)
$dst = New-Object System.Drawing.Bitmap($w, $h)
$g = [System.Drawing.Graphics]::FromImage($dst)
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
$g.DrawImage($src, (New-Object System.Drawing.Rectangle(0, 0, $w, $h)), (New-Object System.Drawing.Rectangle($X, $Y, $W, $H)), [System.Drawing.GraphicsUnit]::Pixel)
$path = Join-Path (Get-Location) $Out
$dir = Split-Path $path -Parent
if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }
$dst.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $dst.Dispose(); $src.Dispose()
Write-Output "CROPPED $X,$Y ${W}x${H} x$Scale -> $Out"
