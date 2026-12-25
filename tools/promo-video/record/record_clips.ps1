# Human-like 60 FPS clip recorder for AeroFiles v0.6.0 promo video.
# Uses cubic Bezier mouse trajectories with organic micro-jitter, ease-out deceleration,
# natural reading pauses before clicking, and variable per-keystroke human typing cadence.

param(
    [Parameter(Mandatory = $false)]
    [string]$AeroFilesExe = "$env:LOCALAPPDATA\Programs\AeroFiles\AeroFiles.exe",
    [Parameter(Mandatory = $false)]
    [string]$RepoRoot = "D:\Explorador Rust\AeroFiles-src",
    [Parameter(Mandatory = $false)]
    [string]$OutDir = "D:\Explorador Rust\AeroFiles-src\tools\promo-video\public\clips",
    [Parameter(Mandatory = $false)]
    [string[]]$Only = @()
)

$ErrorActionPreference = "Stop"

Add-Type -TypeDefinition (Get-Content "$PSScriptRoot\WinInput.cs" -Raw) -Language CSharp
Add-Type -AssemblyName System.Windows.Forms

$rng = [System.Random]::new()

# --- Human-like motion & typing helpers ---
function Move-MouseHuman {
    param([int]$ToX, [int]$ToY, [int]$DurationMs = 520)
    $pt = New-Object WinInput+POINT
    [WinInput]::GetCursorPos([ref]$pt) | Out-Null
    $x0 = [double]$pt.X; $y0 = [double]$pt.Y
    $x3 = [double]$ToX;  $y3 = [double]$ToY
    $dx = $x3 - $x0;     $dy = $y3 - $y0
    $dist = [Math]::Sqrt($dx * $dx + $dy * $dy)
    if ($dist -lt 4) {
        [WinInput]::SetCursorPos($ToX, $ToY) | Out-Null
        return
    }
    # Perpendicular offset for organic curved arc (never a straight robotic line)
    $nx = -$dy / $dist
    $ny =  $dx / $dist
    $arcSign = if ($rng.Next(2) -eq 0) { 1.0 } else { -1.0 }
    $arcAmp = [Math]::Min(120.0, [Math]::Max(22.0, $dist * (0.14 + $rng.NextDouble() * 0.14))) * $arcSign
    $c1x = $x0 + $dx * 0.28 + $nx * $arcAmp
    $c1y = $y0 + $dy * 0.28 + $ny * $arcAmp
    $c2x = $x0 + $dx * 0.72 + $nx * ($arcAmp * 0.45)
    $c2y = $y0 + $dy * 0.72 + $ny * ($arcAmp * 0.45)

    $steps = [Math]::Max(18, [int]($DurationMs / 8))
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    for ($i = 1; $i -le $steps; $i++) {
        $u = $i / [double]$steps
        # Ease-out cubic deceleration as cursor approaches target
        $t = 1.0 - [Math]::Pow(1.0 - $u, 3.0)
        $mt = 1.0 - $t
        $bx = $mt*$mt*$mt*$x0 + 3*$mt*$mt*$t*$c1x + 3*$mt*$t*$t*$c2x + $t*$t*$t*$x3
        $by = $mt*$mt*$mt*$y0 + 3*$mt*$mt*$t*$c1y + 3*$mt*$t*$t*$c2y + $t*$t*$t*$y3
        # Subtle organic hand jitter (fades to 0 at arrival)
        $jitterScale = (1.0 - $u) * 1.4
        $jx = ($rng.NextDouble() - 0.5) * 2.0 * $jitterScale
        $jy = ($rng.NextDouble() - 0.5) * 2.0 * $jitterScale
        [WinInput]::SetCursorPos([int]($bx + $jx), [int]($by + $jy)) | Out-Null
        $targetMs = [int]($u * $DurationMs)
        $wait = $targetMs - [int]$sw.ElapsedMilliseconds
        if ($wait -gt 0) { Start-Sleep -Milliseconds $wait }
    }
    [WinInput]::SetCursorPos($ToX, $ToY) | Out-Null
}

function Click-Human {
    param([int]$X, [int]$Y, [int]$MoveMs = 520)
    Move-MouseHuman -ToX $X -ToY $Y -DurationMs $MoveMs
    Start-Sleep -Milliseconds ($rng.Next(300, 560))
    [WinInput]::LeftClick()
}

function Type-Human {
    param([string]$Text)
    foreach ($ch in $Text.ToCharArray()) {
        $escaped = switch ($ch) {
            '+' { '{+}' }
            '^' { '{^}' }
            '%' { '{%}' }
            '~' { '{~}' }
            '(' { '{(}' }
            ')' { '{)}' }
            '[' { '{[}' }
            ']' { '{]}' }
            '{' { '{{}' }
            '}' { '{}}' }
            default { [string]$ch }
        }
        [System.Windows.Forms.SendKeys]::SendWait($escaped)
        $delay = $rng.Next(45, 110)
        if ($ch -eq ' ' -or $ch -eq ':') { $delay += $rng.Next(55, 130) }
        Start-Sleep -Milliseconds $delay
    }
}

function Scroll-Human {
    param([int]$Notches, [int]$Ticks = 6)
    for ($i = 0; $i -lt $Ticks; $i++) {
        [WinInput]::ScrollWheel($Notches * 120)
        Start-Sleep -Milliseconds ($rng.Next(65, 115))
    }
}

function Start-ClipCapture {
    param([string]$OutFile, [object]$Bounds, [double]$Seconds)
    $w = ($Bounds.Right - $Bounds.Left)
    $h = ($Bounds.Bottom - $Bounds.Top)
    # H.264 yuv420p requires even dimensions
    if ($w % 2 -ne 0) { $w-- }
    if ($h % 2 -ne 0) { $h-- }
    $x = $Bounds.Left
    $y = $Bounds.Top
    Write-Host "  [REC] $OutFile (${w}x${h} @ ${x},${y}, 60fps, ${Seconds}s)"
    $args = @(
        "-y", "-hide_banner", "-loglevel", "error",
        "-f", "gdigrab", "-framerate", "60",
        "-draw_mouse", "1",
        "-offset_x", "$x", "-offset_y", "$y",
        "-video_size", "${w}x${h}",
        "-t", "$Seconds",
        "-i", "desktop",
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "14",
        "-pix_fmt", "yuv420p",
        "`"$OutFile`""
    )
    return Start-Process -FilePath "ffmpeg" -ArgumentList $args -PassThru -NoNewWindow
}

function Wait-ClipCapture {
    param([System.Diagnostics.Process]$Proc)
    $Proc.WaitForExit()
    Start-Sleep -Milliseconds 200
}

function Wait-AeroWindow {
    param([int]$ProcId, [int]$TimeoutSec = 15)
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt $TimeoutSec) {
        $p = Get-Process -Id $ProcId -ErrorAction SilentlyContinue
        if ($p -and $p.MainWindowHandle -ne [IntPtr]::Zero -and [WinInput]::IsWindowVisible($p.MainWindowHandle)) {
            return $p.MainWindowHandle
        }
        Start-Sleep -Milliseconds 150
    }
    throw "Timed out waiting for AeroFiles window (PID=$ProcId)"
}

function Position-DemoWindow {
    param([IntPtr]$Hwnd)
    $targetW = 1440; $targetH = 810
    $x = [int]((1920 - $targetW) / 2)
    $y = [int]((1080 - $targetH) / 2) - 18
    [WinInput]::ShowWindow($Hwnd, 9) | Out-Null
    [WinInput]::MoveWindow($Hwnd, $x, $y, $targetW, $targetH, $true) | Out-Null
    [WinInput]::SetForegroundWindow($Hwnd) | Out-Null
    Start-Sleep -Milliseconds 450
    return [WinInput]::GetVisibleBounds($Hwnd)
}

function Apply-DemoTheme {
    param([string]$DataDir, [string]$ThemeName)
    $settingsPath = Join-Path $DataDir "settings.toml"
    $text = if (Test-Path $settingsPath) { Get-Content $settingsPath -Raw } else { "" }
    if ($text -match '(?m)^theme_folder\s*=') {
        $text = $text -replace '(?m)^theme_folder\s*=.*$', "theme_folder = `"$ThemeName`""
    } else {
        $text += "`ntheme_folder = `"$ThemeName`"`n"
    }
    Set-Content -Path $settingsPath -Value $text -Encoding UTF8 -NoNewline
}

function Prepare-DemoWorkspace {
    $demoRoot = Join-Path $env:TEMP "aerofiles-demo-v06"
    $binDir   = Join-Path $demoRoot "app"
    $dataDir  = Join-Path $binDir "data"
    $projDir  = Join-Path $demoRoot "AeroFiles-Project"
    $renDir   = Join-Path $projDir "Samples-Rename"

    if (Test-Path $demoRoot) { Remove-Item $demoRoot -Recurse -Force -ErrorAction SilentlyContinue }
    New-Item -ItemType Directory -Force -Path $binDir, $dataDir, $projDir, $renDir, (Join-Path $projDir "src") | Out-Null

    # Copy installed AeroFiles binaries into isolated portable demo folder
    $srcBin = Split-Path $AeroFilesExe -Parent
    foreach ($f in @("AeroFiles.exe", "directlook.exe", "rustyfiles-elevated.exe", "rustyfiles_dialog.dll", "AeroFiles.ico")) {
        $p = Join-Path $srcBin $f
        if (Test-Path $p) { Copy-Item $p $binDir -Force }
    }
    Set-Content -Path (Join-Path $binDir ".aerofiles-portable") -Value "portable=1" -Encoding ASCII

    # Seed clean Aero OLED settings (welcome skipped so clips open straight into the app)
    @"
theme = "dark"
theme_folder = "Aero OLED"
backdrop = "acrylic"
aero_welcome_done = true
show_statusbar = true
show_toolbar = true
show_experimental_settings = false
"@ | Set-Content -Path (Join-Path $dataDir "settings.toml") -Encoding UTF8

    # Copy real small Rust/TOML files from the AeroFiles repo so Deep Search & Project Bar are authentic
    Copy-Item "$RepoRoot\Cargo.toml" "$projDir\Cargo.toml" -Force
    Copy-Item "$RepoRoot\README.md" "$projDir\README.md" -Force
    Copy-Item "$RepoRoot\crates\rf-app\src\terminal_pane.rs" "$projDir\src\terminal_pane.rs" -Force
    Copy-Item "$RepoRoot\crates\rf-app\src\rules_daemon.rs" "$projDir\src\rules_daemon.rs" -Force
    Copy-Item "$RepoRoot\crates\rf-core\src\deep_search.rs" "$projDir\src\deep_search.rs" -Force

    # Create a real tabular themes.json for DirectLook demo
    @"
[
  { "tema": "Aero", "acento": "#38BDF8", "fondo": "#0B1120", "modo": "OLED + Claro", "iconos": "19 SVG" },
  { "tema": "Aero OLED", "acento": "#38BDF8", "fondo": "#000000", "modo": "Negro Puro", "iconos": "19 SVG" },
  { "tema": "Aero Amber", "acento": "#FACC15", "fondo": "#0C0A09", "modo": "Dorado", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Emerald", "acento": "#34D399", "fondo": "#022C22", "modo": "Esmeralda", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Sunset", "acento": "#FB7185", "fondo": "#1C0B10", "modo": "Coral", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Violet", "acento": "#A78BFA", "fondo": "#0F0A1F", "modo": "Violeta", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Cyan", "acento": "#22D3EE", "fondo": "#06151C", "modo": "Cian", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Crimson", "acento": "#FB7185", "fondo": "#1A070B", "modo": "Carmesí", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Coral", "acento": "#FB923C", "fondo": "#1A0D06", "modo": "Coral Vivo", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Mint", "acento": "#2DD4BF", "fondo": "#041A18", "modo": "Menta", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Ocean", "acento": "#60A5FA", "fondo": "#071426", "modo": "Océano", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Indigo", "acento": "#818CF8", "fondo": "#0B0D24", "modo": "Índigo", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Rose", "acento": "#E879F9", "fondo": "#1B071E", "modo": "Rosa Neón", "iconos": "Carpetas teñidas" },
  { "tema": "Aero Slate", "acento": "#94A3B8", "fondo": "#0F172A", "modo": "Pizarra", "iconos": "Carpetas teñidas" },
  { "tema": "Aero OLED Gold", "acento": "#FACC15", "fondo": "#000000", "modo": "OLED Dorado", "iconos": "Carpetas teñidas" }
]
"@ | Set-Content -Path (Join-Path $projDir "themes.json") -Encoding UTF8

    # Create authentic messy sample files for Aero Rename
    $samples = @(
        "Canción #1  --  Final!.mp3",
        "Foto  Vacaciones  Año 2026%.png",
        "Informe Trimestral #2 @Borrador.pdf",
        "Notas Reunión  Diseño!.md",
        "Presentación Cliente #3 (Año).pptx",
        "Respaldo  Configuración%!.zip"
    )
    foreach ($s in $samples) {
        Set-Content -Path (Join-Path $renDir $s) -Value "AeroFiles v0.6.0 sample file: $s" -Encoding UTF8
    }

    return @{
        Root = $demoRoot
        BinDir = $binDir
        DataDir = $dataDir
        Exe = (Join-Path $binDir "AeroFiles.exe")
        ProjDir = $projDir
        RenDir = $renDir
    }
}

function Launch-Demo {
    param([hashtable]$Demo, [string]$Folder)
    $env:RUSTYFILES_MULTI_INSTANCE = "1"
    $proc = Start-Process -FilePath $Demo.Exe -ArgumentList "`"$Folder`"" -WorkingDirectory $Demo.BinDir -PassThru
    $hwnd = Wait-AeroWindow -ProcId $proc.Id -TimeoutSec 20
    $bounds = Position-DemoWindow -Hwnd $hwnd
    return @{ Proc = $proc; Hwnd = $hwnd; Bounds = $bounds }
}

function Stop-Demo {
    param([hashtable]$Session)
    try { Stop-Process -Id $Session.Proc.Id -Force -ErrorAction SilentlyContinue } catch {}
    Start-Sleep -Milliseconds 400
}

function Should-Run {
    param([string]$Name)
    return ($Only.Count -eq 0 -or $Only -contains $Name)
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$demo = Prepare-DemoWorkspace

# Temporarily hide the TopMost desktop widget ("Norbanner") during capture only, restoring it in finally.
$hiddenOverlays = @()
foreach ($np in (Get-Process -Name "norbanner" -ErrorAction SilentlyContinue)) {
    if ($np.MainWindowHandle -ne [IntPtr]::Zero -and [WinInput]::IsWindowVisible($np.MainWindowHandle)) {
        $nr = [WinInput]::GetVisibleBounds($np.MainWindowHandle)
        if ($nr.Left -ge -100 -and $nr.Left -lt 1920) {
            [WinInput]::ShowWindow($np.MainWindowHandle, 0) | Out-Null
            $hiddenOverlays += $np.MainWindowHandle
        }
    }
}
Start-Sleep -Milliseconds 300

try {
    # --- CLIP 1: 01-hero-themes.mp4 (~6.5s) ---
    if (Should-Run "01") {
        Apply-DemoTheme $demo.DataDir "Aero OLED"
        $s = Launch-Demo $demo $demo.ProjDir
        $b = $s.Bounds
        Start-Sleep -Milliseconds 1200
        # Dismiss Welcome modal cleanly if shown ("Empezar" button)
        Click-Human -X ($b.Left + 945) -Y ($b.Top + 530) -MoveMs 250
        Start-Sleep -Milliseconds 700
        # Open Settings (Ctrl+,) and let Settings finish loading before capture starts
        [WinInput]::Chord(@(0x11), 0xBC)
        Start-Sleep -Milliseconds 1300
        # Click Appearance (2nd item in Settings sidebar), then expand "Tema y colores"
        Click-Human -X ($b.Left + 340) -Y ($b.Top + 250) -MoveMs 350
        Start-Sleep -Milliseconds 650
        Click-Human -X ($b.Left + 680) -Y ($b.Top + 195) -MoveMs 350
        Start-Sleep -Milliseconds 700
        $rec = Start-ClipCapture (Join-Path $OutDir "01-hero-themes.mp4") $b 6.5
        Start-Sleep -Milliseconds 450
        # Sweep organically across the live 15-theme swatch gallery
        Move-MouseHuman -ToX ($b.Left + 610) -Y ($b.Top + 440) -DurationMs 620
        Start-Sleep -Milliseconds 350
        [WinInput]::LeftClick()
        Start-Sleep -Milliseconds 850
        Move-MouseHuman -ToX ($b.Left + 790) -Y ($b.Top + 440) -DurationMs 550
        Start-Sleep -Milliseconds 350
        [WinInput]::LeftClick()
        Start-Sleep -Milliseconds 850
        Move-MouseHuman -ToX ($b.Left + 950) -Y ($b.Top + 440) -DurationMs 550
        Start-Sleep -Milliseconds 350
        [WinInput]::LeftClick()
        Wait-ClipCapture $rec
        Stop-Demo $s
    }

    # --- CLIP 2: 02-deep-search.mp4 (~9s) ---
    if (Should-Run "02") {
        Apply-DemoTheme $demo.DataDir "Aero OLED"
        $s = Launch-Demo $demo $demo.ProjDir
        $b = $s.Bounds
        Start-Sleep -Milliseconds 900
        $rec = Start-ClipCapture (Join-Path $OutDir "02-deep-search.mp4") $b 9.0
        Start-Sleep -Milliseconds 650
        # Ctrl+Alt+F opens Aero Deep Search modal
        [WinInput]::Chord(@(0x11, 0x12), 0x46)
        Start-Sleep -Milliseconds 650
        Type-Human "content:ConPTY ext:rs"
        Start-Sleep -Milliseconds 2200
        # Human move into results list and click first match
        Click-Human -X ($b.Left + 620) -Y ($b.Top + 345) -MoveMs 640
        Start-Sleep -Milliseconds 900
        Move-MouseHuman -ToX ($b.Left + 740) -Y ($b.Top + 420) -DurationMs 550
        Wait-ClipCapture $rec
        Stop-Demo $s
    }

    # --- CLIP 3: 03-directlook.mp4 (~7s) ---
    if (Should-Run "03") {
        Apply-DemoTheme $demo.DataDir "Aero OLED"
        $s = Launch-Demo $demo $demo.ProjDir
        $b = $s.Bounds
        Start-Sleep -Milliseconds 900
        $rec = Start-ClipCapture (Join-Path $OutDir "03-directlook.mp4") $b 7.0
        Start-Sleep -Milliseconds 500
        # Click themes.json (last item in list) cleanly, pause, then press Space for DirectLook
        Click-Human -X ($b.Left + 460) -Y ($b.Top + 332) -MoveMs 520
        Start-Sleep -Milliseconds 650
        [WinInput]::TapKey(0x20, 65) # Space -> DirectLook JSON table viewer
        Start-Sleep -Milliseconds 1800
        Move-MouseHuman -ToX ($b.Left + 720) -Y ($b.Top + 430) -DurationMs 580
        Scroll-Human -Notches -2 -Ticks 5
        Start-Sleep -Milliseconds 700
        Scroll-Human -Notches 2 -Ticks 4
        Wait-ClipCapture $rec
        Stop-Demo $s
    }

    # --- CLIP 4: 04-aero-rename.mp4 (~9s) ---
    if (Should-Run "04") {
        Apply-DemoTheme $demo.DataDir "Aero Amber"
        $s = Launch-Demo $demo $demo.RenDir
        $b = $s.Bounds
        Start-Sleep -Milliseconds 900
        $rec = Start-ClipCapture (Join-Path $OutDir "04-aero-rename.mp4") $b 9.0
        Start-Sleep -Milliseconds 600
        Click-Human -X ($b.Left + 480) -Y ($b.Top + 290) -MoveMs 460
        Start-Sleep -Milliseconds 250
        # Select all messy sample files (Ctrl+A) and open Aero Rename (F2)
        [WinInput]::Chord(@(0x11), 0x41)
        Start-Sleep -Milliseconds 650
        [WinInput]::TapKey(0x71, 60) # F2
        Start-Sleep -Milliseconds 1000
        # Click "Limpiar" tab (5th tab in centered 720x520 Aero Rename modal)
        Click-Human -X ($b.Left + 915) -Y ($b.Top + 236) -MoveMs 640
        Start-Sleep -Milliseconds 1800
        # Sweep gently across the live Antes -> Después preview table
        Move-MouseHuman -ToX ($b.Left + 620) -Y ($b.Top + 465) -DurationMs 750
        Start-Sleep -Milliseconds 700
        Move-MouseHuman -ToX ($b.Left + 830) -Y ($b.Top + 495) -DurationMs 650
        Wait-ClipCapture $rec
        Stop-Demo $s
    }

    # --- CLIP 5: 05-terminal.mp4 (~9s) ---
    if (Should-Run "05") {
        Apply-DemoTheme $demo.DataDir "Aero Emerald"
        $s = Launch-Demo $demo $demo.ProjDir
        $b = $s.Bounds
        Start-Sleep -Milliseconds 900
        $rec = Start-ClipCapture (Join-Path $OutDir "05-terminal.mp4") $b 9.0
        Start-Sleep -Milliseconds 500
        # Toggle integrated ConPTY terminal via Ctrl+Alt+T
        [WinInput]::Chord(@(0x11, 0x12), 0x54)
        Start-Sleep -Milliseconds 2200
        # Click inside terminal body to guarantee keyboard focus on PowerShell ConPTY
        Click-Human -X ($b.Left + 680) -Y ($b.Bottom - 95) -MoveMs 400
        Start-Sleep -Milliseconds 250
        Type-Human "cargo --version"
        [WinInput]::TapKey(0x0D, 50)
        Start-Sleep -Milliseconds 1000
        Type-Human "dir"
        [WinInput]::TapKey(0x0D, 50)
        Start-Sleep -Milliseconds 900
        Scroll-Human -Notches 2 -Ticks 4
        Start-Sleep -Milliseconds 400
        Scroll-Human -Notches -2 -Ticks 4
        Wait-ClipCapture $rec
        Stop-Demo $s
    }

    # --- CLIP 6: 06-cloud-outro.mp4 (~7s) ---
    if (Should-Run "06") {
        Apply-DemoTheme $demo.DataDir "Aero OLED"
        $s = Launch-Demo $demo $demo.ProjDir
        $b = $s.Bounds
        Start-Sleep -Milliseconds 900
        $rec = Start-ClipCapture (Join-Path $OutDir "06-cloud-outro.mp4") $b 7.0
        Start-Sleep -Milliseconds 500
        # Open Dual Pane (Ctrl+Shift+D)
        [WinInput]::Chord(@(0x11, 0x10), 0x44)
        Start-Sleep -Milliseconds 1100
        Move-MouseHuman -ToX ($b.Left + 460) -Y ($b.Top + 340) -DurationMs 620
        Start-Sleep -Milliseconds 550
        Move-MouseHuman -ToX ($b.Left + 1060) -Y ($b.Top + 340) -DurationMs 680
        Start-Sleep -Milliseconds 650
        # Open Command Palette (Ctrl+Shift+P) showing AeroCloud/Aero Drop/Git actions
        [WinInput]::Chord(@(0x11, 0x10), 0x50)
        Start-Sleep -Milliseconds 650
        Type-Human "Aero"
        Wait-ClipCapture $rec
        Stop-Demo $s
    }
} finally {
    foreach ($oh in $hiddenOverlays) {
        [WinInput]::ShowWindow($oh, 5) | Out-Null
    }
    Remove-Item $demo.Root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "=== ALL 6 CLIPS RECORDED IN $OutDir ==="
Get-ChildItem $OutDir -Filter "*.mp4" | Select-Object Name, Length | Format-Table -AutoSize
