[CmdletBinding()]
param(
    [string]$SourceIcon,
    [string]$OutputDir
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $SourceIcon) {
    $SourceIcon = Join-Path $repoRoot 'src-tauri\icons\icon.png'
}
if (-not $OutputDir) {
    $OutputDir = Join-Path $PSScriptRoot 'msix\Assets'
}
if (-not (Test-Path -LiteralPath $SourceIcon)) {
    throw "Source icon not found: $SourceIcon"
}

Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null

function Save-CenteredIcon {
    param(
        [System.Drawing.Image]$Source,
        [string]$DestinationPath,
        [int]$CanvasWidth,
        [int]$CanvasHeight,
        [double]$IconRatio
    )

    $bitmap = New-Object System.Drawing.Bitmap($CanvasWidth, $CanvasHeight, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.Clear([System.Drawing.Color]::Transparent)
            $graphics.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceOver
            $graphics.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
            $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
            $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality

            $baseDim = [Math]::Min($CanvasWidth, $CanvasHeight)
            $iconSize = [Math]::Max(1, [int][Math]::Round($baseDim * $IconRatio))
            $offsetX = ($CanvasWidth - $iconSize) / 2.0
            $offsetY = ($CanvasHeight - $iconSize) / 2.0

            $attrs = New-Object System.Drawing.Imaging.ImageAttributes
            try {
                $attrs.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
                $destRect = New-Object System.Drawing.Rectangle(
                    [int][Math]::Round($offsetX),
                    [int][Math]::Round($offsetY),
                    $iconSize,
                    $iconSize
                )
                $graphics.DrawImage($Source, $destRect, 0, 0, $Source.Width, $Source.Height, [System.Drawing.GraphicsUnit]::Pixel, $attrs)
            }
            finally {
                $attrs.Dispose()
            }
        }
        finally {
            $graphics.Dispose()
        }

        $bitmap.Save($DestinationPath, [System.Drawing.Imaging.ImageFormat]::Png)
    }
    finally {
        $bitmap.Dispose()
    }
}

$sourceImage = [System.Drawing.Image]::FromFile($SourceIcon)
try {
    $scaleSpecs = @(
        @{ Prefix = 'StoreLogo'; BaseW = 50; BaseH = 50; Ratio = 0.88 },
        @{ Prefix = 'Square44x44Logo'; BaseW = 44; BaseH = 44; Ratio = 0.88 },
        @{ Prefix = 'Square71x71Logo'; BaseW = 71; BaseH = 71; Ratio = 0.68 },
        @{ Prefix = 'Square150x150Logo'; BaseW = 150; BaseH = 150; Ratio = 0.62 },
        @{ Prefix = 'Wide310x150Logo'; BaseW = 310; BaseH = 150; Ratio = 0.66 },
        @{ Prefix = 'Square310x310Logo'; BaseW = 310; BaseH = 310; Ratio = 0.56 }
    )
    $scales = @(100, 125, 150, 200, 400)

    $count = 0
    foreach ($spec in $scaleSpecs) {
        foreach ($scale in $scales) {
            $w = [int][Math]::Ceiling($spec.BaseW * ($scale / 100.0))
            $h = [int][Math]::Ceiling($spec.BaseH * ($scale / 100.0))
            $fileName = "$($spec.Prefix).scale-$scale.png"
            Save-CenteredIcon -Source $sourceImage -DestinationPath (Join-Path $OutputDir $fileName) -CanvasWidth $w -CanvasHeight $h -IconRatio $spec.Ratio
            $count++
        }
    }

    $targetSizes = @(
        @{ Size = 16; Ratio = 0.92 },
        @{ Size = 24; Ratio = 0.92 },
        @{ Size = 32; Ratio = 0.92 },
        @{ Size = 48; Ratio = 0.88 },
        @{ Size = 256; Ratio = 0.88 }
    )
    $targetVariants = @('', '_altform-unplated', '_altform-lightunplated')

    foreach ($ts in $targetSizes) {
        foreach ($variant in $targetVariants) {
            $fileName = "Square44x44Logo.targetsize-$($ts.Size)$variant.png"
            Save-CenteredIcon -Source $sourceImage -DestinationPath (Join-Path $OutputDir $fileName) -CanvasWidth $ts.Size -CanvasHeight $ts.Size -IconRatio $ts.Ratio
            $count++
        }
    }

    Write-Output "Generated $count MSIX asset PNGs in $OutputDir"
}
finally {
    $sourceImage.Dispose()
}
