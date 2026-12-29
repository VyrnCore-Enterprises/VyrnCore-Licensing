# Draws the wizard's header and side images. Run again only to change the artwork.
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
    $box = New-Object System.Drawing.Rectangle($x, $y, $size, $size)
    $fill = New-Object System.Drawing.Drawing2D.LinearGradientBrush($box, (Color '#43d0e6'), (Color '#2f6bea'), 45.0)
    $g.FillRectangle($fill, $box)
    $font = New-Object System.Drawing.Font('Segoe UI', ($size * 0.5), [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $centre = New-Object System.Drawing.StringFormat; $centre.Alignment = 'Center'; $centre.LineAlignment = 'Center'
    $g.DrawString('V', $font, (New-Object System.Drawing.SolidBrush(Color '#0a0e16')), [System.Drawing.RectangleF]$box, $centre)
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
