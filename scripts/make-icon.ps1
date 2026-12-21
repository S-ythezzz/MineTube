# Draws app-icon.png (1024x1024): a pickaxe mining a play-button block, with the app title.
# Then run: npx tauri icon app-icon.png
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$S = 1024
$bmp = New-Object System.Drawing.Bitmap $S, $S
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'; $g.PixelOffsetMode = 'HighQuality'
$g.Clear([System.Drawing.Color]::Transparent)

function Col($r, $gg, $b, $a = 255) { [System.Drawing.Color]::FromArgb($a, $r, $gg, $b) }
function RoundRect($x, $y, $w, $h, $r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure(); return $p
}
function PT($x, $y) { New-Object System.Drawing.PointF ([single]$x), ([single]$y) }

# --- background: dark rounded square ---
$bg = RoundRect 0 0 $S $S 200
$bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush (PT 0 0), (PT 0 $S), (Col 52 56 76), (Col 22 24 36)
$g.FillPath($bgBrush, $bg)

# --- the "tube" block: a play button being mined ---
$bx = 90; $by = 145; $bw = 620; $bh = 430
$block = RoundRect $bx $by $bw $bh 120
$blockBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush (PT 0 $by), (PT 0 ($by + $bh)), (Col 255 20 20), (Col 214 0 0)
$g.FillPath($blockBrush, $block)
$g.DrawPath((New-Object System.Drawing.Pen (Col 110 0 0), 8), $block)
$cx = $bx + $bw / 2; $cy = $by + $bh / 2
$tri = @((PT ($cx - 78) ($cy - 105)), (PT ($cx - 78) ($cy + 105)), (PT ($cx + 112) $cy))
$g.FillPolygon([System.Drawing.Brushes]::White, [System.Drawing.PointF[]]$tri)

# --- pickaxe geometry ---
$Mx = 755.0; $My = 240.0                    # head centre (where the handle meets the head)
$Bx = 850.0; $By = 665.0                    # handle butt
$len = [math]::Sqrt(($Bx - $Mx) * ($Bx - $Mx) + ($By - $My) * ($By - $My))
$dx = ($Bx - $Mx) / $len; $dy = ($By - $My) / $len     # head -> butt
$ax = -$dy; $ay = $dx                                    # head axis (points left, toward the block)
if ($ax -gt 0) { $ax = -$ax; $ay = -$ay }
$R = 255.0
$Ccx = $Mx + $dx * $R; $Ccy = $My + $dy * $R             # arc centre
function ArcPoint($phi) {
    $rad = $phi * [math]::PI / 180
    $px = $Ccx + $R * ([math]::Cos($rad) * (-$dx) + [math]::Sin($rad) * $ax)
    $py = $Ccy + $R * ([math]::Cos($rad) * (-$dy) + [math]::Sin($rad) * $ay)
    return @($px, $py)
}
$tip = ArcPoint 56
$tipX = $tip[0]; $tipY = $tip[1]

# cracks radiating from the impact point, clipped to the block
$g.SetClip($block)
$crack = New-Object System.Drawing.Pen (Col 105 6 22), 9
$crack.LineJoin = 'Round'; $crack.StartCap = 'Round'; $crack.EndCap = 'Round'
$g.DrawLines($crack, [System.Drawing.PointF[]]@((PT $tipX $tipY), (PT ($tipX - 40) ($tipY + 30)), (PT ($tipX - 62) ($tipY + 8)), (PT ($tipX - 120) ($tipY + 52))))
$g.DrawLines($crack, [System.Drawing.PointF[]]@((PT $tipX $tipY), (PT ($tipX - 18) ($tipY - 46)), (PT ($tipX - 58) ($tipY - 70)), (PT ($tipX - 70) ($tipY - 130))))
$g.DrawLines($crack, [System.Drawing.PointF[]]@((PT $tipX $tipY), (PT ($tipX + 10) ($tipY + 52)), (PT ($tipX - 14) ($tipY + 96))))
$crack.Width = 5
$g.DrawLines($crack, [System.Drawing.PointF[]]@((PT ($tipX - 62) ($tipY + 8)), (PT ($tipX - 96) ($tipY - 22))))
$g.ResetClip()

# flying chips
function Chip($x, $y, $size, $angle, $c) {
    $st = $g.Save()
    $g.TranslateTransform($x, $y); $g.RotateTransform($angle)
    $g.FillRectangle((New-Object System.Drawing.SolidBrush $c), -$size / 2, -$size / 2, $size, $size)
    $g.Restore($st)
}
Chip ($tipX + 34) ($tipY + 62) 30 25 (Col 235 40 62)
Chip ($tipX + 70) ($tipY + 20) 20 50 (Col 255 90 105)
Chip ($tipX - 4) ($tipY + 112) 22 10 (Col 205 18 45)
Chip ($tipX + 16) ($tipY - 58) 18 35 (Col 255 90 105)
Chip ($tipX + 92) ($tipY + 92) 16 60 (Col 235 40 62)

# handle
$outline = New-Object System.Drawing.Pen (Col 52 30 14), 50
$outline.StartCap = 'Round'; $outline.EndCap = 'Round'
$wood = New-Object System.Drawing.Pen (Col 168 110 56), 38
$wood.StartCap = 'Round'; $wood.EndCap = 'Round'
$shine = New-Object System.Drawing.Pen (Col 214 160 96), 9
$shine.StartCap = 'Round'; $shine.EndCap = 'Round'
$g.DrawLine($outline, [single]$Mx, [single]$My, [single]$Bx, [single]$By)
$g.DrawLine($wood, [single]$Mx, [single]$My, [single]$Bx, [single]$By)
$g.DrawLine($shine, [single]($Mx - 8), [single]($My + 24), [single]($Bx - 8), [single]($By - 10))

# head: tapered iron arc
$dark = New-Object System.Drawing.SolidBrush (Col 40 44 56)
$iron = New-Object System.Drawing.SolidBrush (Col 176 186 202)
$hi = New-Object System.Drawing.SolidBrush (Col 232 238 248)
for ($pass = 0; $pass -lt 3; $pass++) {
    for ($phi = -56; $phi -le 56; $phi += 1) {
        $pp = ArcPoint $phi
        $t = [math]::Abs($phi) / 56.0
        $rad = 30 * (1 - 0.78 * $t * $t)
        if ($pass -eq 0) { $r2 = $rad + 8; $br = $dark; $ox = 0; $oy = 0 }
        elseif ($pass -eq 1) { $r2 = $rad; $br = $iron; $ox = 0; $oy = 0 }
        else { $r2 = $rad * 0.34; $br = $hi; $ox = -$dx * 0 + $ax * 0; $oy = 0
               $pp = @(($pp[0] + (-$dx * 0) + (0)), ($pp[1])); $r2 = $rad * 0.34
               $pp[0] = $pp[0] - $dx * (-$rad * 0.35) - $dx * 0; $pp[1] = $pp[1] - $dy * (-$rad * 0.35) }
        $g.FillEllipse($br, [single]($pp[0] - $r2), [single]($pp[1] - $r2), [single](2 * $r2), [single](2 * $r2))
    }
}
# collar where handle meets head
$g.FillEllipse($dark, [single]($Mx - 30), [single]($My - 30), 60, 60)
$g.FillEllipse((New-Object System.Drawing.SolidBrush (Col 120 128 144)), [single]($Mx - 22), [single]($My - 22), 44, 44)

# --- title ---
$sf = New-Object System.Drawing.StringFormat; $sf.Alignment = 'Center'; $sf.LineAlignment = 'Center'
$title = 'Mine-a-Tube'
$size = 170
do {
    $f1 = New-Object System.Drawing.Font 'Arial Black', $size, ([System.Drawing.FontStyle]::Regular), 'Pixel'
    $w = $g.MeasureString($title, $f1).Width
    $size -= 4
} while ($w -gt 900)
$shadow = New-Object System.Drawing.SolidBrush (Col 0 0 0 120)
$rect = [System.Drawing.RectangleF]::new(0, 735, $S, 220)
$g.DrawString($title, $f1, $shadow, [System.Drawing.RectangleF]::new(0, 743, $S, 220), $sf)
$g.DrawString($title, $f1, [System.Drawing.Brushes]::White, $rect, $sf)
$g.Dispose()
$out = Join-Path $root 'app-icon.png'
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
Write-Host "wrote $out"
