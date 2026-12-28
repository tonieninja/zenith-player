$ErrorActionPreference = 'Stop'
$base = 'https://github.com/tonieninja/zenith-player/releases/download/v4.7.0/Zenith_4.7.0'

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  softwareName   = 'Zenith'
  fileType       = 'exe'
  url            = "${base}_x86-setup.exe"
  checksum       = '0000000000000000000000000000000000000000000000000000000000000000'
  checksumType   = 'sha256'
  url64bit       = "${base}_x64-setup.exe"
  checksum64     = '0000000000000000000000000000000000000000000000000000000000000000'
  checksumType64 = 'sha256'
  silentArgs     = '/S'
  validExitCodes = @(0)
}

Install-ChocolateyPackage @packageArgs
