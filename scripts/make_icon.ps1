# Generate PNG-backed ICO frames for Explorer, shortcuts and the taskbar.
[CmdletBinding()]
param(
    # Return the encoded ICO frames for the brand preview.
    [switch]$PassThru
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$images = Join-Path (Split-Path -Parent $PSScriptRoot) 'assets\images'
$source = [Drawing.Image]::FromFile((Join-Path $images 'logo.png'))
$frames = [ordered]@{}
try {
    foreach ($size in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
        $bitmap = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        $stream = [IO.MemoryStream]::new()
        $attributes = [Drawing.Imaging.ImageAttributes]::new()
        try {
            $graphics.Clear([Drawing.Color]::Transparent)
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $attributes.SetWrapMode([Drawing.Drawing2D.WrapMode]::TileFlipXY)
            $scale = $size / [Math]::Max($source.Width, $source.Height)
            $w = [Math]::Max(1, [int]($source.Width * $scale))
            $h = [Math]::Max(1, [int]($source.Height * $scale))
            $rect = [Drawing.Rectangle]::new(($size - $w) / 2, ($size - $h) / 2, $w, $h)
            $graphics.DrawImage($source, $rect, 0, 0, $source.Width, $source.Height,
                [Drawing.GraphicsUnit]::Pixel, $attributes)
            $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
            $frames.Add($size, $stream.ToArray())
        } finally {
            $attributes.Dispose()
            $stream.Dispose()
            $graphics.Dispose()
            $bitmap.Dispose()
        }
    }
} finally {
    $source.Dispose()
}
$path = Join-Path $images 'logo.ico'
$writer = [IO.BinaryWriter]::new([IO.File]::Create($path))
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$frames.Count)
    $offset = 6 + 16 * $frames.Count
    foreach ($frame in $frames.GetEnumerator()) {
        $side = [byte]($frame.Key % 256)
        $writer.Write($side)
        $writer.Write($side)
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$frame.Value.Length)
        $writer.Write([uint32]$offset)
        $offset += $frame.Value.Length
    }
    foreach ($bytes in $frames.Values) { $writer.Write([byte[]]$bytes) }
} finally {
    $writer.Dispose()
}
if ($PassThru) {
    return $frames
}
Write-Output "Generated $path ($($frames.Count) sizes)"
