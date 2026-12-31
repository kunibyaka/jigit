param(
    [string]$Version = "",
    [string]$Target = "x86_64-pc-windows-msvc"
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $match = Select-String -Path (Join-Path $Root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if ($null -eq $match) {
        throw "Could not read version from Cargo.toml"
    }
    $Version = $match.Matches[0].Groups[1].Value
}

$Bin = if ($env:JIGIT_BIN) { $env:JIGIT_BIN } else { Join-Path $Root "target\$Target\release\jigit.exe" }
if (-not (Test-Path $Bin)) {
    $fallback = Join-Path $Root "target\release\jigit.exe"
    if (Test-Path $fallback) {
        $Bin = $fallback
    } else {
        throw "$Bin not found; run: cargo build --release"
    }
}

$Dist = if ($env:JIGIT_DIST_DIR) { $env:JIGIT_DIST_DIR } else { Join-Path $Root "dist" }
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
$Stage = Join-Path $Dist "Jigit-$Version-x86_64-windows"
if (Test-Path $Stage) {
    Remove-Item -Recurse -Force $Stage
}
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item $Bin (Join-Path $Stage "jigit.exe")
$readme = Join-Path $Root "README.md"
if (Test-Path $readme) {
    Copy-Item $readme (Join-Path $Stage "README.md")
}

$Out = Join-Path $Dist "Jigit-$Version-x86_64-windows.zip"
if (Test-Path $Out) {
    Remove-Item -Force $Out
}
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Out -CompressionLevel Optimal
Remove-Item -Recurse -Force $Stage
Write-Host "Created $Out"
