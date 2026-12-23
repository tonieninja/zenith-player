# CI: prawdziwa instalacja na czystej maszynie, start okna i odinstalowanie, po którym nic nie może zostać
param([string[]]$Installers)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'installs Zenith for real, so only on CI' }

$id = 'com.zenithplayer.desktop'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$link = 'HKCU:\Software\Classes\zenith'
$log = Join-Path $env:LOCALAPPDATA "$id\logs\zenith.log"

function Invoke-Wait([string]$File, [string[]]$Arguments) {
  $p = Start-Process -FilePath $File -ArgumentList $Arguments -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "$File ${Arguments}: exit code $($p.ExitCode)" }
}

function Test-Start([string]$Exe) {
  $p = Start-Process -FilePath $Exe -PassThru
  foreach ($i in 1..60) {
    Start-Sleep -Seconds 1
    if ($p.HasExited) { break }
    $p.Refresh()
    $up = $p.MainWindowTitle -like '*Zenith' -and (Test-Path "$env:APPDATA\$id\zenith.db")
    if ($up) { break }
  }
  if ($up) { Start-Sleep -Seconds 10 }
  if (-not $up -or $p.HasExited) {
    if (Test-Path $log) { Get-Content $log -Tail 60 }
    throw "no live window from $Exe"
  }
  Stop-Process -Id $p.Id -Force
  Wait-Process -Id $p.Id -ErrorAction SilentlyContinue
}

foreach ($file in $Installers) {
  $file = (Resolve-Path $file).Path
  $msi = $file.EndsWith('.msi')
  Write-Host "== $file"
  if ($msi) {
    Invoke-Wait msiexec.exe @('/i', "`"$file`"", '/qn', '/l*v', "`"$env:RUNNER_TEMP\msi.log`"")
    $exe = Join-Path $env:ProgramFiles 'Zenith\zenith-player.exe'
  } else {
    Invoke-Wait $file @('/S')
    $exe = Join-Path $env:LOCALAPPDATA 'Zenith\zenith-player.exe'
  }
  $version = (Get-Item $exe).VersionInfo.ProductVersion
  if (-not $version) { throw "no version in $exe" }
  Test-Start $exe

  # to samo, co wpisuje aplikacja po włączeniu autostartu i linków
  Set-ItemProperty $run Zenith "`"$exe`" --minimized"
  New-Item "$link\shell\open\command" -Force -Value "`"$exe`" `"%1`"" | Out-Null

  if ($msi) {
    Invoke-Wait msiexec.exe @('/x', "`"$file`"", '/qn')
  } else {
    # bez _?= deinstalator kopiuje się do TEMP i wraca przed końcem
    $dir = Split-Path $exe
    Invoke-Wait "$dir\uninstall.exe" @('/S', "_?=$dir")
  }
  $left = @()
  if (Test-Path $exe) { $left += $exe }
  if (Get-ItemProperty $run -Name Zenith -ErrorAction SilentlyContinue) { $left += 'autostart' }
  if (Test-Path $link) { $left += 'zenith://' }
  $apps = 'HKCU:', 'HKLM:' | ForEach-Object { "$_\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" }
  if (Get-ItemProperty $apps -ErrorAction SilentlyContinue | Where-Object DisplayName -eq 'Zenith') { $left += 'installed apps entry' }
  if ($left) { throw "left after uninstall: $($left -join ', ')" }
  Write-Host "ok: Zenith $version installs, starts and leaves nothing behind"
}
