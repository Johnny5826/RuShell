# Rebuild the RuShell artwork and native-size comparison sheet on Windows.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$images = Join-Path $root 'assets\images'
$icons = Join-Path $root 'assets\icons'
$target = Join-Path $root 'crates\fs-panels\target'
foreach ($directory in $images, $icons, $target) {
    [void][IO.Directory]::CreateDirectory($directory)
}

function Resize-Icon([Drawing.Bitmap]$source, [int]$size) {
    $result = [Drawing.Bitmap]::new($size, $size)
    $g = [Drawing.Graphics]::FromImage($result)
    try {
        $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.DrawImage($source, 0, 0, $size, $size)
        return $result
    } finally {
        $g.Dispose()
    }
}

function Draw-Logo([Drawing.Graphics]$g) {
    # 512-unit design grid. Long Bezier shoulders soften the corners of the tile.
    $tile = [Drawing.Drawing2D.GraphicsPath]::new()
    $tile.AddBezier(8, 154, 8, 50, 50, 8, 154, 8)
    $tile.AddBezier(358, 8, 462, 8, 504, 50, 504, 154)
    $tile.AddBezier(504, 350, 504, 454, 462, 496, 358, 496)
    $tile.AddBezier(154, 496, 50, 496, 8, 454, 8, 350)
    $tile.CloseFigure()

    $navy = [Drawing.ColorTranslator]::FromHtml('#002945')
    $blue = [Drawing.ColorTranslator]::FromHtml('#278BFF')
    $edge = [Drawing.SolidBrush]::new($navy)
    $face = [Drawing.Drawing2D.LinearGradientBrush]::new(
        [Drawing.Point]::new(0, 512), [Drawing.Point]::new(512, 0), $navy, $blue)
    $blend = [Drawing.Drawing2D.ColorBlend]::new(4)
    $blend.Colors = [Drawing.Color[]]@($navy, [Drawing.ColorTranslator]::FromHtml('#064681'),
        [Drawing.ColorTranslator]::FromHtml('#1263CB'), $blue)
    $blend.Positions = [single[]]@(0, 0.38, 0.68, 1)
    $face.InterpolationColors = $blend
    $rim = [Drawing.Drawing2D.LinearGradientBrush]::new(
        [Drawing.Point]::new(0, 0), [Drawing.Point]::new(0, 512),
        [Drawing.Color]::FromArgb(90, 255, 255, 255), [Drawing.Color]::FromArgb(20, 133, 201, 255))
    $highlight = [Drawing.Pen]::new($rim, 4)

    $highlight.Alignment = [Drawing.Drawing2D.PenAlignment]::Inset

    # Both strokes share the same baseline. The cursor is two pixels tall at 16 px.
    $prompt = [Drawing.Drawing2D.GraphicsPath]::new()
    $prompt.AddLine(112, 128, 240, 256)
    $prompt.AddLine(240, 256, 112, 384)
    $stroke = [Drawing.Pen]::new([Drawing.Color]::White, 64)
    $stroke.LineJoin = [Drawing.Drawing2D.LineJoin]::Round
    $stroke.StartCap = $stroke.EndCap = [Drawing.Drawing2D.LineCap]::Round
    $cursor = [Drawing.Drawing2D.GraphicsPath]::new()
    $cursor.AddArc(256, 352, 36, 36, 180, 90)
    $cursor.AddArc(396, 352, 36, 36, 270, 90)
    $cursor.AddArc(396, 380, 36, 36, 0, 90)
    $cursor.AddArc(256, 380, 36, 36, 90, 90)
    $cursor.CloseFigure()
    $signal = [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml('#DDF6FF'), 28)
    $signal.StartCap = $signal.EndCap = [Drawing.Drawing2D.LineCap]::Round
    $online = [Drawing.Drawing2D.LinearGradientBrush]::new(
        [Drawing.Point]::new(352, 188), [Drawing.Point]::new(352, 260),
        [Drawing.ColorTranslator]::FromHtml('#62FFB3'), [Drawing.ColorTranslator]::FromHtml('#22C55E'))
    try {
        $g.TranslateTransform(0, 8)
        $g.FillPath($edge, $tile)
        $g.TranslateTransform(0, -8)
        $g.FillPath($face, $tile)
        $g.DrawPath($highlight, $tile)
        $g.DrawPath($stroke, $prompt)
        $g.FillPath([Drawing.Brushes]::White, $cursor)
        # Two concentric signal arcs around the green connection indicator.
        $g.DrawArc($signal, 208, 80, 288, 288, -133, 86)
        $g.DrawArc($signal, 272, 144, 160, 160, -133, 86)
        $g.FillEllipse($online, 318, 190, 68, 68)
    } finally {
        foreach ($item in $tile, $edge, $face, $highlight, $rim, $prompt, $stroke, $cursor, $signal, $online) {
            $item.Dispose()
        }
    }
}

$gearColor = [Drawing.ColorTranslator]::FromHtml('#2675BF')
function Draw-Gear([Drawing.Graphics]$g) {
    # Eight rounded teeth overlap a ring with a true transparent bore.
    $ink = [Drawing.SolidBrush]::new($gearColor)
    $ring = [Drawing.Drawing2D.GraphicsPath]::new([Drawing.Drawing2D.FillMode]::Alternate)
    $ring.AddEllipse(-46, -46, 92, 92)
    $ring.AddEllipse(-21, -21, 42, 42)
    $tooth = [Drawing.Drawing2D.GraphicsPath]::new()
    $tooth.AddBezier(-17, -42, -13, -44, -12, -45, -11, -50)
    $tooth.AddLine(-11, -50, -10, -56)
    $tooth.AddBezier(-10, -56, -9, -60, -8, -60, -5, -60)
    $tooth.AddLine(-5, -60, 5, -60)
    $tooth.AddBezier(5, -60, 8, -60, 9, -60, 10, -56)
    $tooth.AddLine(10, -56, 11, -50)
    $tooth.AddBezier(11, -50, 12, -45, 13, -44, 17, -42)
    $tooth.CloseFigure()
    try {
        $g.TranslateTransform(64, 64)
        $g.FillPath($ink, $ring)
        for ($i = 0; $i -lt 8; $i++) {
            $g.FillPath($ink, $tooth)
            $g.RotateTransform(45)
        }
    } finally {
        $tooth.Dispose()
        $ring.Dispose()
        $ink.Dispose()
    }
}

function New-Artwork([int]$size, [scriptblock]$draw) {
    # Supersample the curves before the only reduction to the master PNG size.
    $canvas = [Drawing.Bitmap]::new($size * 4, $size * 4)
    $g = [Drawing.Graphics]::FromImage($canvas)
    try {
        $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.ScaleTransform(4, 4)
        & $draw $g
        return Resize-Icon $canvas $size
    } finally {
        $g.Dispose()
        $canvas.Dispose()
    }
}

function Write-Preview($frames, [Drawing.Bitmap]$gear, [string]$path) {
    # The logo samples come from the exact PNG bytes written into the ICO.
    $board = [Drawing.Bitmap]::new(1088, 704)
    $g = [Drawing.Graphics]::FromImage($board)
    $font = [Drawing.Font]::new('Segoe UI', 15, [Drawing.GraphicsUnit]::Pixel)
    $heading = [Drawing.Font]::new('Segoe UI Semibold', 18, [Drawing.GraphicsUnit]::Pixel)
    $center = [Drawing.StringFormat]::new()
    $center.Alignment = $center.LineAlignment = [Drawing.StringAlignment]::Center
    $paper = [Drawing.SolidBrush]::new([Drawing.Color]::White)
    $label = [Drawing.SolidBrush]::new([Drawing.Color]::Black)
    $rule = [Drawing.Pen]::new([Drawing.Color]::Gray)

    function Draw-Sample($bitmap, $x, $y, $captionY, $zoom = 1) {
        $side = $bitmap.Width * $zoom
        $left = $x - $side / 2
        $top = $y - $side / 2
        $text = "$($bitmap.Width) px"
        if ($zoom -eq 1) {
            $g.DrawImageUnscaled($bitmap, [int]$left, [int]$top)
        } else {
            $g.DrawImage($bitmap, [int]$left, [int]$top, $side, $side)
            $text += "  $([char]0xD7)$zoom"
        }
        $g.DrawString($text, $font, $label, [single]$x, [single]$captionY, $center)
    }

    try {
        $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
        $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::Half
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $positions = @{ 256 = 164; 128 = 432; 64 = 568; 48 = 660; 40 = 740;
                        32 = 812; 24 = 880; 20 = 944; 16 = 1008 }
        $gearPositions = @{ 32 = 568; 24 = 660; 18 = 740 }
        foreach ($row in 0, 352) {
            $paper.Color = [Drawing.ColorTranslator]::FromHtml(@('#F5F8FC', '#0A172A')[$row / 352])
            $label.Color = [Drawing.ColorTranslator]::FromHtml(@('#314660', '#C8D9EE')[$row / 352])
            $rule.Color = [Drawing.Color]::FromArgb(42, $label.Color)
            $g.FillRectangle($paper, 0, $row, 1088, 352)
            $g.DrawLine($rule, 328, ($row + 32), 328, ($row + 320))
            $g.DrawLine($rule, 368, ($row + 208), 1040, ($row + 208))
            $g.DrawLine($rule, 804, ($row + 232), 804, ($row + 320))
            $g.DrawString('Settings', $heading, $label, 432, ($row + 264), $center)
            foreach ($entry in $frames.GetEnumerator()) {
                $stream = [IO.MemoryStream]::new($entry.Value)
                $image = [Drawing.Bitmap]::new($stream)
                try {
                    if ($entry.Key -eq 256) {
                        Draw-Sample $image $positions[256] ($row + 160) ($row + 312)
                    } else {
                        Draw-Sample $image $positions[$entry.Key] ($row + 96) ($row + 182)
                    }
                    if ($entry.Key -eq 16) {
                        Draw-Sample $image 880 ($row + 264) ($row + 316) 4
                    }
                } finally {
                    $image.Dispose()
                    $stream.Dispose()
                }
            }
            foreach ($size in 32, 24, 18) {
                $small = Resize-Icon $gear $size
                try {
                    Draw-Sample $small $gearPositions[$size] ($row + 264) ($row + 316)
                    if ($size -eq 18) {
                        Draw-Sample $small 1008 ($row + 264) ($row + 316) 4
                    }
                } finally {
                    $small.Dispose()
                }
            }
        }
        $board.Save($path, [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        foreach ($item in $rule, $label, $paper, $center, $heading, $font, $g, $board) {
            $item.Dispose()
        }
    }
}

$logo = New-Artwork 512 ${function:Draw-Logo}
try {
    $logo.Save((Join-Path $images 'logo.png'), [Drawing.Imaging.ImageFormat]::Png)
} finally {
    $logo.Dispose()
}
$frames = & (Join-Path $PSScriptRoot 'make_icon.ps1') -PassThru
$gear = New-Artwork 128 ${function:Draw-Gear}
try {
    # Bicubic filtering can shift RGB near the outline. Keep coverage in alpha only.
    for ($y = 0; $y -lt $gear.Height; $y++) {
        for ($x = 0; $x -lt $gear.Width; $x++) {
            $alpha = $gear.GetPixel($x, $y).A
            if ($alpha) {
                $gear.SetPixel($x, $y, [Drawing.Color]::FromArgb($alpha, $gearColor))
            }
        }
    }
    $gearPath = Join-Path $icons 'gear.png'
    $gear.Save($gearPath, [Drawing.Imaging.ImageFormat]::Png)
    [IO.File]::Copy($gearPath, (Join-Path $icons 'settings.png'), $true)
    $preview = Join-Path $target 'brand-preview.png'
    Write-Preview $frames $gear $preview
} finally {
    $gear.Dispose()
}
Write-Output "Generated logo.png, logo.ico ($($frames.Count) sizes), gear.png and settings.png"
Write-Output "Preview: $preview"
