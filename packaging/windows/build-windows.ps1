$ErrorActionPreference = "Stop"
$AppDir = Resolve-Path "$PSScriptRoot\..\.."
$DistDir = Join-Path $AppDir "dist\windows"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

Write-Host "==> Building NeatCraft release binary for Windows..."
Push-Location $AppDir
cargo build --release
Pop-Location

$ZipPath = Join-Path $DistDir "NeatCraft-0.1.0-Windows-x64-Portable.zip"
Compress-Archive -Path "$AppDir\target\release\neatcraft.exe", "$AppDir\assets\icon.ico" -DestinationPath $ZipPath -Force
Write-Host "==> Portable ZIP created: $ZipPath"

if (Get-Command makensis -ErrorAction SilentlyContinue) {
    Write-Host "==> Building Windows Setup.exe via NSIS..."
    # makensis resolves the script's relative paths from the current folder, so run it from here
    Push-Location $PSScriptRoot
    makensis neatcraft.nsi
    if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }
    Pop-Location
    Write-Host "==> Installer created: $DistDir\NeatCraft-0.1.0-Windows-x64-Setup.exe"
} else {
    Write-Host "NOTE: Install NSIS (winget install NSIS.NSIS) and re-run to also generate the .exe installer."
}
