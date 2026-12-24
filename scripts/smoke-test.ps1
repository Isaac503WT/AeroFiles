# Smoke test post-compilación para AeroFiles (CI y uso local).
# Valida presencia de artefactos, imports PE (si dumpbin está disponible),
# marcador portable y ejecución sin GPU de `AeroFiles.exe --smoke-check`.

param(
    [Parameter(Mandatory = $false)]
    [string]$StageDir = "dist/AeroFiles",
    [switch]$ExpectPortable,
    [switch]$RunCargoThemeTest,
    [int]$TimeoutSeconds = 15
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $StageDir)) {
    throw "Stage directory not found: $StageDir"
}

$required = @(
    "AeroFiles.exe",
    "directlook.exe",
    "rustyfiles-elevated.exe",
    "rustyfiles_dialog.dll"
)

foreach ($name in $required) {
    $path = Join-Path $StageDir $name
    if (-not (Test-Path $path)) {
        throw "Missing required artifact: $path"
    }
    $item = Get-Item $path
    if ($item.Length -le 0) {
        throw "Artifact is empty: $path"
    }
    Write-Host "[OK] $name ($($item.Length) bytes)"
}

$portableMarker = Join-Path $StageDir ".aerofiles-portable"
if ($ExpectPortable -and -not (Test-Path $portableMarker)) {
    throw "Expected portable marker missing: $portableMarker"
}
if (-not $ExpectPortable -and (Test-Path $portableMarker)) {
    throw "Unexpected portable marker in non-portable stage: $portableMarker"
}

# Comprobar DLLs de depuración faltantes con dumpbin (si MSVC está instalado en el runner/PC).
$dumpbin = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
if (-not $dumpbin) {
    $vsBase = "${env:ProgramFiles}\Microsoft Visual Studio"
    if (Test-Path $vsBase) {
        $found = Get-ChildItem $vsBase -Recurse -Filter "dumpbin.exe" -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match "Hostx64\\x64\\dumpbin\.exe$" } |
            Select-Object -First 1
        if ($found) { $dumpbin = $found.FullName }
    }
}
if ($dumpbin) {
    $dumpbinPath = if ($dumpbin -is [string]) { $dumpbin } else { $dumpbin.Source }
    $exePath = (Resolve-Path (Join-Path $StageDir "AeroFiles.exe")).Path
    $deps = & $dumpbinPath /NOLOGO /DEPENDENTS $exePath 2>&1
    $bad = $deps | Select-String -Pattern "(?i)(vcruntime140d|msvcp140d|ucrtbased)\.dll"
    if ($bad) {
        throw "AeroFiles.exe depends on debug CRT DLL(s): $($bad -join ', ')"
    }
    Write-Host "[OK] PE dependents check passed (no debug CRT DLLs)"
} else {
    Write-Host "[SKIP] dumpbin.exe not found; skipping PE dependents check"
}

# Ejecutar --smoke-check en un directorio temporal aislado (no toca config real ni GPU).
$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("aerofiles-smoke-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null
try {
    $exeAbs = (Resolve-Path (Join-Path $StageDir "AeroFiles.exe")).Path
    $reportPath = Join-Path $tempDir "report.json"
    $proc = Start-Process -FilePath $exeAbs `
        -ArgumentList @("--smoke-check", "`"$reportPath`"") `
        -WorkingDirectory $tempDir `
        -PassThru `
        -NoNewWindow
    # Retain process handle so Windows PowerShell 5.1 populates ExitCode reliably after WaitForExit.
    $null = $proc.Handle
    $finished = $proc.WaitForExit($TimeoutSeconds * 1000)
    if (-not $finished) {
        try { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } catch {}
        throw "AeroFiles.exe --smoke-check timed out after ${TimeoutSeconds}s"
    }
    $proc.WaitForExit()
    $proc.Refresh()
    $exitCode = if ($null -eq $proc.ExitCode) { -1 } else { [int]$proc.ExitCode }
    if ($exitCode -ne 0) {
        $detail = if (Test-Path $reportPath) { Get-Content $reportPath -Raw } else { "(no report file)" }
        throw "AeroFiles.exe --smoke-check failed with exit code ${exitCode}: $detail"
    }
    if (-not (Test-Path $reportPath)) {
        throw "AeroFiles.exe --smoke-check exited 0 but did not produce report: $reportPath"
    }
    $report = Get-Content $reportPath -Raw | ConvertFrom-Json
    if (-not $report.ok -or [int]$report.builtin_themes -lt 15) {
        throw "Unexpected smoke report: $(Get-Content $reportPath -Raw)"
    }
    Write-Host "[OK] --smoke-check passed: v$($report.version), $($report.builtin_themes) built-in themes"
} finally {
    Remove-Item -Path $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}

if ($RunCargoThemeTest) {
    Write-Host "[RUN] cargo test -p rf-app --lib themes::tests"
    cargo test -p rf-app --lib themes::tests
    if ($LASTEXITCODE -ne 0) {
        throw "themes::tests failed with exit code $LASTEXITCODE"
    }
}

Write-Host "[PASS] All AeroFiles smoke tests succeeded."
