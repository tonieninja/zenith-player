param([string]$Thumbprint = '')

$ErrorActionPreference = 'Stop'

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  $here = $MyInvocation.MyCommand.Path
  Write-Host 'Elevating to Administrator (UAC)...'
  $argv = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $here)
  if ($Thumbprint) { $argv += @('-Thumbprint', $Thumbprint) }
  $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -ArgumentList $argv
  exit $p.ExitCode
}

$subjects = @(
  'CN=Zenith Player, O=Zenith Player, C=PL',
  'CN=Zenith Player Dev'
)

# tylko własny, samopodpisany cert z kluczem i dokładnym tematem: każdy inny trafiłby do zaufanych korzeni maszyny
function Find-ZenithCert {
  foreach ($subject in $subjects) {
    $c = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert -ErrorAction SilentlyContinue |
      Where-Object { $_.Subject -eq $subject -and $_.Issuer -eq $_.Subject -and $_.HasPrivateKey } |
      Where-Object { $_.NotAfter -gt (Get-Date) -and (-not $Thumbprint -or $_.Thumbprint -eq $Thumbprint) } |
      Sort-Object NotAfter -Descending |
      Select-Object -First 1
    if ($c) { return $c }
  }
  return $null
}

$cert = Find-ZenithCert

if (-not $cert) {
  Write-Host 'No local signing cert, creating one first'
  & (Join-Path $PSScriptRoot 'gen-dev-codesign-cert.ps1')
  $cert = Find-ZenithCert
}

if (-not $cert) {
  throw 'Could not create or find a Zenith code-signing certificate'
}

if ($cert.Thumbprint -ne $Thumbprint) {
  Write-Host "About to trust as a root CA on this PC: $($cert.Subject)"
  Write-Host "Thumbprint: $($cert.Thumbprint), created $($cert.NotBefore)"
  if ((Read-Host 'Is this the certificate gen-dev-codesign-cert.ps1 printed? Type yes') -ne 'yes') {
    throw 'Not trusted'
  }
}

$tmp = Join-Path $env:TEMP ("zenith-publisher-" + $cert.Thumbprint + ".cer")
Export-Certificate -Cert $cert -FilePath $tmp -Type CERT | Out-Null

$stores = @(
  'Cert:\LocalMachine\TrustedPublisher',
  'Cert:\LocalMachine\Root',
  'Cert:\CurrentUser\TrustedPublisher',
  'Cert:\CurrentUser\Root'
)

foreach ($storePath in $stores) {
  $store = Get-Item $storePath
  $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
  $imported = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2 $tmp
  $store.Add($imported)
  $store.Close()
  Write-Host "Trusted: $storePath"
}

Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue

Write-Host "Publisher trusted: $($cert.Subject)"
Write-Host "Thumbprint: $($cert.Thumbprint)"
Write-Host 'Locally built, signed Zenith installers on this PC should no longer trip SmartScreen'
Write-Host 'This cert only helps builds made on this PC, GitHub downloads stay unsigned'
exit 0
