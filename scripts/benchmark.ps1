param(
    [int]$Runs = 5,
    [switch]$SkipBuild,
    [string]$JsonOut = ""
)

$ErrorActionPreference = "Stop"

# Safety check: never close or interfere with a running AeroFiles / rustyfiles instance.
$running = Get-Process -Name "*aero*","*rusty*" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "ERROR: Hay instancias de AeroFiles/rustyfiles en ejecución:" -ForegroundColor Red
    $running | Select-Object Id, ProcessName, Path | Format-Table -AutoSize
    Write-Host "Ciérralas manualmente antes de ejecutar el benchmark." -ForegroundColor Yellow
    exit 1
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot
try {
    if (-not $SkipBuild) {
        Write-Host "==> Compilando AeroFiles (--release)..." -ForegroundColor Cyan
        cargo build --release -p rf-app --bin rustyfiles
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        Write-Host "==> Compilando harness de benchmark (--release)..." -ForegroundColor Cyan
        cargo build --release -p rf-win --example phase4_bench
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    $exe = Join-Path $RepoRoot "target\release\rustyfiles.exe"
    $benchExe = Join-Path $RepoRoot "target\release\examples\phase4_bench.exe"

    if (-not (Test-Path $exe)) {
        throw "No se encontró $exe. Ejecuta sin -SkipBuild."
    }
    if (-not (Test-Path $benchExe)) {
        throw "No se encontró $benchExe. Ejecuta sin -SkipBuild."
    }

    $argsList = @("--exe", $exe, "--runs", "$Runs")
    if ($JsonOut -ne "") {
        $argsList += @("--json-out", $JsonOut)
    }

    Write-Host "==> Ejecutando benchmark aislado en %TEMP% ($Runs corridas medidas + 1 warm-up)..." -ForegroundColor Cyan
    & $benchExe @argsList
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}
