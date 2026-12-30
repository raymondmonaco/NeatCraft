# Temporary: a real update on Windows. -Kind setup or portable.
param([string]$Kind)
$ErrorActionPreference = 'Continue'; $T = '.github/temp'; New-Item shots-out -ItemType Directory -Force | Out-Null
$state = "$env:APPDATA\NeatCraft\state.json"; Remove-Item $state -ErrorAction SilentlyContinue
if ($Kind -eq 'setup') {
  Start-Process (Get-Item dist/windows/*Setup.exe).FullName -ArgumentList '/S' -Wait; $dir = "$env:ProgramFiles\NeatCraft"
} else { $dir = "$env:USERPROFILE\nc-portable"; New-Item $dir -ItemType Directory -Force | Out-Null }
Copy-Item target/debug/neatcraft.exe $dir -Force; Copy-Item mesa/x/x64/opengl32.dll, mesa/x/x64/libgallium_wgl.dll $dir
$env:NEATCRAFT_UPDATE_FEED = 'http://127.0.0.1:8765/latest'; $env:GALLIUM_DRIVER = 'llvmpipe'
$before = (Get-FileHash "$dir\neatcraft.exe").Hash
$p = Start-Process "$dir\neatcraft.exe" -PassThru; Start-Sleep 10
& $T/screen.ps1 "shots-out/$Kind-1-asks.png"
powershell -NoProfile -File $T/press.ps1 -Id $p.Id -Name 'Download and Update'; Start-Sleep 4
& $T/screen.ps1 "shots-out/$Kind-2-ready.png"
powershell -NoProfile -File $T/press.ps1 -Id $p.Id -Name 'Install and Restart'
$ok = $false; for ($i = 0; $i -lt 60 -and !$ok; $i++) { Start-Sleep 1; $ok = (Test-Path $state) -and (Select-String -Path $state -Pattern 'was updated to 0.1.1' -Quiet) }
& $T/screen.ps1 "shots-out/$Kind-3-reopened.png"
"file changed: $((Get-FileHash "$dir\neatcraft.exe").Hash -ne $before)"; Get-Process neatcraft -ErrorAction SilentlyContinue | Format-Table Id, Path
if (Test-Path $state) { (Get-Content $state -Raw | ConvertFrom-Json).notices | Format-Table kind, title }
Get-ChildItem $dir | Format-Table Name, Length; Stop-Process -Name neatcraft -Force -ErrorAction SilentlyContinue
if (!$ok) { exit 1 }
