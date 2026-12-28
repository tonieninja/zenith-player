$ErrorActionPreference = 'Stop'
[array]$key = Get-UninstallRegistryKey -SoftwareName 'Zenith'

if ($key.Count -eq 1) {
  Uninstall-ChocolateyPackage -PackageName $env:ChocolateyPackageName -FileType 'exe' -SilentArgs '/S' `
    -File $key[0].UninstallString.Trim('"')
} elseif ($key.Count -eq 0) {
  Write-Warning 'Zenith has already been uninstalled by other means.'
} else {
  Write-Warning "$($key.Count) programs match 'Zenith', so none was removed:"
  $key | ForEach-Object { Write-Warning "- $($_.DisplayName)" }
}
