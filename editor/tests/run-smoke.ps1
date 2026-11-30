# Run the editor's smoke test (smoke.js) in the real program and fail if any step fails.
#   powershell -File editor/tests/run-smoke.ps1 [-Exe engine/target/release/3DTools.exe]
param([string]$Exe = "$PSScriptRoot\..\..\engine\target\release\3DTools.exe")

$ErrorActionPreference = 'Stop'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("3dtools-smoke-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $script = Join-Path $tmp 'smoke-run.js'
    $body = [IO.File]::ReadAllText("$PSScriptRoot\smoke.js")
    [IO.File]::WriteAllText($script, "const TMP = '$($tmp.Replace('\', '/'))';`n$body")
    $env:THREEDTOOLS_EDITOR_SCRIPT = $script
    Remove-Item Env:THREEDTOOLS_EDITOR_SHOT -ErrorAction SilentlyContinue
    $line = & $Exe | Select-String -Pattern '^\[script\] ' | Select-Object -First 1
    if (-not $line) { Write-Error 'the editor printed no result (did it start?)' }
    $result = $line.Line.Substring(9) | ConvertFrom-Json
    if ($result.scriptError) { Write-Error "the smoke test threw: $($result.scriptError)" }
    if (-not $result.ok) {
        $result.failures | ForEach-Object { Write-Host "FAILED: $_" }
        exit 1
    }
    Write-Host "Smoke test passed: $($result.steps) steps"
} finally {
    Remove-Item Env:THREEDTOOLS_EDITOR_SCRIPT -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
