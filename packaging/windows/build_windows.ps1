param(
    [switch]$NoEmbeddedDb,
    [string]$Target = "x86_64-pc-windows-msvc"
)

$ErrorActionPreference = "Stop"
$RootDir = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$DistDir = Join-Path $RootDir "dist\ChipGenie-windows"

$BuildArgs = @("build", "--manifest-path", (Join-Path $RootDir "Cargo.toml"), "--release", "-p", "chipgenie-desktop", "--target", $Target)
if ($NoEmbeddedDb) {
    $BuildArgs += "--no-default-features"
}

& cargo @BuildArgs
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
Copy-Item -Force (Join-Path $RootDir "target\$Target\release\chipgenie-desktop.exe") (Join-Path $DistDir "chipgenie-desktop.exe")
$DbPath = Join-Path $RootDir "data\chips.toml"
if (Test-Path $DbPath) {
    Copy-Item -Force $DbPath (Join-Path $DistDir "chips.toml")
}
$ExtraDbPath = Join-Path $RootDir "data\chipgenie.toml"
if (Test-Path $ExtraDbPath) {
    Copy-Item -Force $ExtraDbPath (Join-Path $DistDir "chipgenie.toml")
}

Write-Host "Packaged Windows build at: $DistDir"
