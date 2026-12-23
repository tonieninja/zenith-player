param(
  [Parameter(Mandatory)][string]$Exe,
  [string]$Arguments,
  [string]$Download,
  [int]$Runs = 20,
  [int]$Settle = 60
)
$ErrorActionPreference = 'Stop'
$name = [IO.Path]::GetFileNameWithoutExtension($Exe)
if ($Download) { $Download = Resolve-Path $Download }
if (Get-Process -Name $name -ErrorAction SilentlyContinue) { Write-Error "close $name first" }

function Stop-App {
  # zwykle zamkniecie czesto chowa odtwarzacz do zasobnika, a nastepny start bylby wtedy tylko pokazaniem okna
  Get-Process -Name $name -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Seconds 3
}

$start = @{ FilePath = $Exe; PassThru = $true }
if ($Arguments) { $start.ArgumentList = $Arguments }
$times = @()
for ($i = 1; $i -le $Runs; $i++) {
  $p = Start-Process @start
  # start bywa oddawany drugiemu procesowi o tej samej nazwie, wiec okno szukane jest po nazwie
  do {
    Start-Sleep -Milliseconds 10
    $w = Get-Process -Name $name -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }
    if (((Get-Date) - $p.StartTime).TotalSeconds -gt 60) { Stop-App; Write-Error "$name showed no window in 60 s" }
  } until ($w)
  $ms = [int]((Get-Date) - $p.StartTime).TotalMilliseconds
  $times += $ms
  Write-Host "start $i/${Runs}: $ms ms"
  if ($i -lt $Runs) { Stop-App }
}
$sorted = @($times | Sort-Object)
$mid = ($sorted[[math]::Floor(($Runs - 1) / 2)] + $sorted[[math]::Floor($Runs / 2)]) / 2
$dir = Split-Path -Parent (Resolve-Path $Exe)
$size = (Get-ChildItem $dir -Recurse -File | Measure-Object Length -Sum).Sum / 1MB

Write-Host ''
Write-Host "Now play a song with its lyrics open. Memory and CPU are sampled in $Settle s."
Start-Sleep -Seconds $Settle
$csv = Join-Path ([IO.Path]::GetTempPath()) "$name-bench.csv"
& (Join-Path $PSScriptRoot 'soak.ps1') -Name $name -Interval 5 -Minutes 2 -SkipMin 0 -Out $csv | Out-Null
$rows = @(Import-Csv $csv)
function Get-Median($col) {
  $v = @($rows | Where-Object { $_.$col } | ForEach-Object { [double]::Parse($_.$col, [Globalization.CultureInfo]::InvariantCulture) } | Sort-Object)
  $v[[math]::Floor($v.Count / 2)]
}

$ram = Get-Median 'ws_private_mb'
$cpu = Get-Median 'cpu_pct'
$file = if ($Download) { '{0:N0} MB' -f ((Get-Item $Download).Length / 1MB) } else { '?' }
$version = (Get-Item $Exe).VersionInfo.ProductVersion

Write-Host ''
Write-Host ("{0}, {1}" -f $name, (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim())
Write-Host "first window     $mid ms, median of $Runs starts"
Write-Host "memory, playing  $ram MB in $($rows[-1].processes) processes"
Write-Host "CPU, playing     $cpu % of the whole machine"
Write-Host ("installed size   {0:N0} MB in {1}" -f $size, $dir)
Write-Host ''
Write-Host '| Player | First window | Memory | CPU | Download |'
Write-Host '| --- | --- | --- | --- | --- |'
Write-Host "| $name $version | $mid ms | $ram MB | $cpu % | $file |"
