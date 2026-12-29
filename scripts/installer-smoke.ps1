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

function Test-Start([string]$Exe, [string]$Data = "$env:APPDATA\$id") {
  $p = Start-Process -FilePath $Exe -PassThru
  foreach ($i in 1..60) {
    Start-Sleep -Seconds 1
    if ($p.HasExited) { break }
    $p.Refresh()
    $up = $p.MainWindowTitle -like '*Zenith' -and (Test-Path "$Data\zenith.db")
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

# przenośny exe pisze tylko obok siebie, a to, co było w profilu, bierze ze sobą
function Test-Portable([string]$File, [switch]$Moved) {
  $dir = New-Item (Join-Path $env:RUNNER_TEMP "portable-$([guid]::NewGuid())") -ItemType Directory
  $exe = Copy-Item $File $dir -PassThru
  Test-Start $exe.FullName "$dir\Zenith data"
  if ($Moved) {
    if (-not (Test-Path "$dir\Zenith data\marker.txt")) { throw 'portable left the profile behind' }
  } elseif (Test-Path "$env:APPDATA\$id", "$env:LOCALAPPDATA\$id" -PathType Container | Where-Object { $_ }) {
    throw 'portable wrote to the Windows profile'
  }
  Write-Host "ok: portable keeps its data in $dir"
}

$portable = $Installers | Where-Object { $_ -like '*_portable.exe' }
$Installers = $Installers | Where-Object { $_ -notlike '*_portable.exe' }
$portable | ForEach-Object { Test-Portable $_ }

foreach ($file in $Installers) {
  $file = (Resolve-Path $file).Path
  $msi = $file.EndsWith('.msi')
  Write-Host "== $file"
  if ($msi) {
    Invoke-Wait msiexec.exe @('/i', "`"$file`"", '/qn', '/l*v', "`"$env:RUNNER_TEMP\msi.log`"")
    # paczka x86 na 64-bitowym Windowsie ląduje w drugim Program Files
    $exe = $env:ProgramFiles, ${env:ProgramFiles(x86)} | ForEach-Object { "$_\Zenith\zenith-player.exe" } | Where-Object { Test-Path $_ }
    if (-not $exe) { throw 'the MSI installed no program' }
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

Set-Content "$env:APPDATA\$id\marker.txt" moved
$portable | ForEach-Object { Test-Portable $_ -Moved }
