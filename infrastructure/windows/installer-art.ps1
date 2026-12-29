# Draws the wizard's header and side images from the application icon.
# Run again after changing icons\icon.svg and `tauri icon`.
Add-Type -AssemblyName System.Drawing
$out = Join-Path $PSScriptRoot '..\..\apps\desktop\src-tauri\installer'
function Color($hex) { [System.Drawing.ColorTranslator]::FromHtml($hex) }
function New-Art($width, $height, $file, [scriptblock]$draw) {
    $bitmap = New-Object System.Drawing.Bitmap($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'ClearTypeGridFit'
    & $draw $g
    $bitmap.Save((Join-Path $out $file), [System.Drawing.Imaging.ImageFormat]::Bmp)
    $g.Dispose(); $bitmap.Dispose()
}
function Add-Mark($g, $x, $y, $size) {
    $icon = [System.Drawing.Image]::FromFile((Resolve-Path (Join-Path $out '..\icons\icon.png')).Path)
    $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
    $g.DrawImage($icon, $x, $y, $size, $size)
    $icon.Dispose()
}
function Add-Text($g, $text, $size, $hex, $x, $y, $style = 'Regular') {
    $font = New-Object System.Drawing.Font('Segoe UI', $size, [System.Drawing.FontStyle]$style, [System.Drawing.GraphicsUnit]::Pixel)
    $g.DrawString($text, $font, (New-Object System.Drawing.SolidBrush(Color $hex)), $x, $y)
}
New-Art 164 314 'sidebar.bmp' {
    param($g)
    $g.Clear((Color '#0d1320'))
    Add-Mark $g 20 28 48
    Add-Text $g 'VyrnCore' 22 '#eaf0fb' 16 92 'Bold'
    Add-Text $g 'Commerce' 22 '#43d0e6' 16 118
    Add-Text $g 'VyrnCore S.r.l.s.' 11 '#94a2bd' 17 286
}
# The header sits on the wizard's white bar.
New-Art 150 57 'header.bmp' {
    param($g)
    $g.Clear([System.Drawing.Color]::White)
    Add-Mark $g 106 10 36
}
