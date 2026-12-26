# Renders installer\assets\hero.bmp from the brand logo. Rerun only when the brand art changes.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$width = 493   # 370 x 142 installer units at 96 DPI
$height = 189
$logoWidth = 340

$logo = [System.Drawing.Image]::FromFile((Resolve-Path (Join-Path $PSScriptRoot "..\assets\brand\borncompress-logo.png")).Path)
$bitmap = [System.Drawing.Bitmap]::new($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.SmoothingMode = "AntiAlias"
$graphics.InterpolationMode = "HighQualityBicubic"
$graphics.PixelOffsetMode = "HighQuality"

$hero = [System.Drawing.Rectangle]::new(0, 0, $width, $height)
$gradient = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
    $hero, [System.Drawing.Color]::FromArgb(24, 34, 50), [System.Drawing.Color]::FromArgb(36, 82, 129), 25.0)
$graphics.FillRectangle($gradient, $hero)

$logoHeight = [int]($logoWidth * $logo.Height / $logo.Width)
$graphics.DrawImage($logo, [int](($width - $logoWidth) / 2), [int](($height - $logoHeight) / 2), $logoWidth, $logoHeight)

$bitmap.Save((Join-Path $PSScriptRoot "assets\hero.bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
$gradient.Dispose(); $graphics.Dispose(); $bitmap.Dispose(); $logo.Dispose()
