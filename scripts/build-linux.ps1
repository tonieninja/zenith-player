$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $root

$outDir = Join-Path $root 'dist-artifacts\linux'
$image = 'zenith-player-linux:local'

function Test-DockerReady {
  if (-not (Get-Command docker -ErrorAction SilentlyContinue)) { return $false }
  docker info 1>$null 2>$null
  return ($LASTEXITCODE -eq 0)
}

function Invoke-DockerLinuxBuild {
  Write-Host '== Linux AppImage via Docker (deb/rpm come from CI on ubuntu-22.04) =='
  docker build --platform linux/amd64 -f Dockerfile.linux -t $image $root
  if ($LASTEXITCODE -ne 0) { throw 'docker build of Linux toolchain image failed' }

  if (Test-Path $outDir) { Remove-Item -Recurse -Force $outDir }
  New-Item -ItemType Directory -Force -Path $outDir | Out-Null

  $outUnix = ($outDir -replace '\\', '/')
  docker run --rm --platform linux/amd64 `
    -v "${root}:/src" `
    -v zenith-player-arch-target:/src/src-tauri/target `
    -v zenith-player-linux-nm:/src/node_modules `
    -v "${outDir}:/out/linux" `
    $image
  if ($LASTEXITCODE -ne 0) { throw 'docker Linux build failed' }
}

# skrypt składa AppImage tylko na Archu, więc bierzemy dystrybucję Arch po nazwie, a nie domyślną
function Get-WslArch {
  $names = (wsl -l -q 2>$null) -replace "`0", '' | ForEach-Object { $_.Trim() } | Where-Object { $_ }
  return $names | Where-Object { $_ -match '^arch' } | Select-Object -First 1
}

function Invoke-WslLinuxBuild([string]$Distro) {
  Write-Host "== Linux AppImage via WSL ($Distro) =="
  $wslRoot = (wsl -d $Distro wslpath -a $root).Trim()
  if (-not $wslRoot) { throw 'wslpath failed' }
  wsl -d $Distro -e bash -lc "bash '$wslRoot/scripts/build-linux.sh'"
  if ($LASTEXITCODE -ne 0) { throw 'WSL Linux build failed' }
}

if (Test-DockerReady) {
  Invoke-DockerLinuxBuild
} elseif (Get-Command wsl -ErrorAction SilentlyContinue) {
  $distro = Get-WslArch
  if ($distro) {
    Invoke-WslLinuxBuild $distro
  } else {
    throw 'WSL has no Arch Linux distro. Install it (`wsl --install archlinux`) or Docker Desktop, then re-run pnpm dist:linux.'
  }
} elseif ($IsLinux) {
  bash (Join-Path $PSScriptRoot 'build-linux.sh')
  if ($LASTEXITCODE -ne 0) { throw 'native Linux build failed' }
} else {
  throw @'
Cannot build Linux on this PC: Docker is not running and WSL has no distro.

Install one of:
  winget install Docker.DockerDesktop
  wsl --install archlinux

Then reboot if Windows asks, start Docker, and run: pnpm dist:linux

This builds only the AppImage (Arch Linux container, glibc bundled). The .deb/.rpm come from GitHub Actions on ubuntu-22.04 for v* tags.
'@
}

if (-not (Test-Path $outDir) -or -not (Get-ChildItem $outDir -ErrorAction SilentlyContinue)) {
  throw "Linux artifacts missing under $outDir"
}

Write-Host '== Linux artifacts =='
Get-ChildItem $outDir | Format-Table Name, Length, LastWriteTime
