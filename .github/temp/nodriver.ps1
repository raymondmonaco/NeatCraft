$env:RUST_BACKTRACE = '1'; New-Item shots-nodriver -ItemType Directory -Force | Out-Null
$p = Start-Process target/release/neatcraft.exe -PassThru -RedirectStandardError nodriver.err -RedirectStandardOutput nodriver.out
Start-Sleep 8; $p.Refresh(); "exited: $($p.HasExited) code: $($p.ExitCode) window: '$($p.MainWindowTitle)'"
Get-Content nodriver.err, nodriver.out; .github/temp/screen.ps1 shots-nodriver/desktop.png
if (!$p.HasExited) { $p.Kill() }
Get-CimInstance Win32_VideoController | Format-List Name, DriverVersion
