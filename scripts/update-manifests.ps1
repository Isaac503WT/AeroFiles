# Genera manifiestos listos para WinGet y Scoop a partir de los SHA-256 reales de un release.
# Uso:
#   pwsh scripts/update-manifests.ps1 -Version "0.6.0" -SetupSha256 "<HEX>" -PortableSha256 "<HEX>" -OutDir "dist/manifests"

param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[A-Fa-f0-9]{64}$')]
    [string]$SetupSha256,

    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[A-Fa-f0-9]{64}$')]
    [string]$PortableSha256,

    [Parameter(Mandatory = $false)]
    [string]$OutDir = "dist/manifests",

    [Parameter(Mandatory = $false)]
    [string]$ReleaseDate = (Get-Date -Format "yyyy-MM-dd")
)

$ErrorActionPreference = "Stop"

$wingetOut = Join-Path $OutDir "winget"
$scoopOut = Join-Path $OutDir "scoop"
New-Item -ItemType Directory -Force -Path $wingetOut, $scoopOut | Out-Null

$tokens = @{
    "__VERSION__"          = $Version
    "__SETUP_SHA256__"     = $SetupSha256.ToUpperInvariant()
    "__PORTABLE_SHA256__"  = $PortableSha256.ToLowerInvariant()
    "__RELEASE_DATE__"     = $ReleaseDate
}

function Render-Template {
    param([string]$Src, [string]$Dst)
    $content = Get-Content -Path $Src -Raw -Encoding UTF8
    foreach ($k in $tokens.Keys) {
        $content = $content.Replace($k, $tokens[$k])
    }
    Set-Content -Path $Dst -Value $content -Encoding UTF8 -NoNewline
    Write-Host "[OK] Generated $Dst"
}

$wingetSrc = "packaging/winget"
foreach ($file in @(
    "Isaac503WT.AeroFiles.yaml",
    "Isaac503WT.AeroFiles.installer.yaml",
    "Isaac503WT.AeroFiles.locale.en-US.yaml",
    "Isaac503WT.AeroFiles.locale.es-ES.yaml"
)) {
    Render-Template (Join-Path $wingetSrc $file) (Join-Path $wingetOut $file)
}

Render-Template "packaging/scoop/aerofiles.json" (Join-Path $scoopOut "aerofiles.json")

Write-Host "[PASS] Manifests generated in $OutDir for v$Version"
