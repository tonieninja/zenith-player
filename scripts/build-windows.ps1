$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $root

if (-not $env:ZENITH_SKIP_CODESIGN -and -not $env:ZENITH_CODESIGN_PFX -and -not $env:ZENITH_CODESIGN_THUMBPRINT) {
  & (Join-Path $PSScriptRoot 'gen-dev-codesign-cert.ps1')
}

$version = (Get-Content (Join-Path $root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
$outDir = Join-Path $root 'dist-artifacts\windows'
if (Test-Path $outDir) { Remove-Item -Recurse -Force $outDir }
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

# jak w CI: te same flagi, te same paczki i te same nazwy plików co w wydaniu
$env:CARGO_ENCODED_RUSTFLAGS = (& (Join-Path $env:ProgramFiles 'Git\bin\bash.exe') -c '. scripts/release-flags.sh && printf %s "$CARGO_ENCODED_RUSTFLAGS"')
$env:ZENITH_APP_ID = 'com.zenithplayer.desktop'

$arches = @(
  @{ Triple = 'x86_64-pc-windows-msvc'; Tag = 'x64' },
  @{ Triple = 'i686-pc-windows-msvc'; Tag = 'x86' }
)

foreach ($arch in $arches) {
  $triple = $arch.Triple
  $tag = $arch.Tag
  Write-Host "== rustup target $triple =="
  rustup target add $triple
  if ($LASTEXITCODE -ne 0) { throw "rustup target add failed: $triple" }

  Write-Host "== build $triple =="
  cargo build --release --locked --manifest-path app/Cargo.toml --target-dir src-tauri/target --target $triple
  if ($LASTEXITCODE -ne 0) { throw "build failed: $triple" }
  pnpm tauri bundle --target $triple --bundles nsis,msi
  if ($LASTEXITCODE -ne 0) { throw "tauri bundle failed: $triple" }

  $releaseDir = Join-Path $root "src-tauri\target\$triple\release"
  $bundleDir = Join-Path $releaseDir 'bundle'
  $exe = Join-Path $releaseDir 'zenith-player.exe'
  if (-not (Test-Path $exe)) { throw "release exe not found under $releaseDir" }

  $portable = Join-Path $outDir "Zenith_${version}_${tag}_portable.exe"
  Copy-Item $exe $portable -Force
  & (Join-Path $PSScriptRoot 'sign-windows.ps1') $portable
  if ($LASTEXITCODE -ne 0) { throw "signing failed: $portable" }

  # dokładne nazwy z wersją: w bundle/ zostają instalatory z poprzednich buildów
  foreach ($name in "nsis\Zenith_${version}_${tag}-setup.exe", "msi\Zenith_${version}_${tag}_en-US.msi") {
    $src = Join-Path $bundleDir $name
    if (-not (Test-Path -LiteralPath $src)) { throw "installer missing: $src" }
    $dest = Join-Path $outDir (Split-Path $name -Leaf)
    Copy-Item -LiteralPath $src $dest -Force
    & (Join-Path $PSScriptRoot 'sign-windows.ps1') $dest
    if ($LASTEXITCODE -ne 0) { throw "signing failed: $dest" }
  }
}

Get-ChildItem $outDir -Recurse -Include *.exe, *.msi -ErrorAction SilentlyContinue |
  ForEach-Object {
    Unblock-File -LiteralPath $_.FullName -ErrorAction SilentlyContinue
  }

Write-Host '== Windows artifacts (setup, msi and portable per arch, named like the release) =='
Get-ChildItem $outDir | Format-Table Name, Length, LastWriteTime
try {
  Import-Module Microsoft.PowerShell.Security -ErrorAction Stop
  Get-ChildItem $outDir -Recurse -Include *.exe, *.msi | ForEach-Object {
    $sig = Get-AuthenticodeSignature $_.FullName
    Write-Host ("  {0}  {1}" -f $_.Name, $sig.Status)
  }
} catch {
  Write-Host 'Authenticode check skipped (module unavailable on this runner)'
}
