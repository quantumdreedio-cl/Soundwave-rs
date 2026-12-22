# Measure CPU and memory of soundwave.exe while it runs.
# Usage: .\scripts\measure.ps1 [-Seconds 30] [-Exe .\target\release\soundwave.exe]

param(
    [int]$Seconds = 30,
    [string]$Exe = ".\target\release\soundwave.exe"
)

if (-not (Test-Path $Exe)) {
    Write-Error "Binary not found: $Exe. Build first with 'cargo build --release'."
    exit 1
}

$proc = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 3

$samples = @()
$end = (Get-Date).AddSeconds($Seconds)
while ((Get-Date) -lt $end) {
    $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($p) {
        $samples += [PSCustomObject]@{
            CpuPercent = [math]::Round($p.CPU, 2)
            WorkingSetMB = [math]::Round($p.WorkingSet64 / 1MB, 2)
        }
    }
    Start-Sleep -Seconds 1
}

Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue

$cpu = ($samples | Measure-Object -Property CpuPercent -Average).Average
$mem = ($samples | Measure-Object -Property WorkingSetMB -Average).Average
$peakMem = ($samples | Measure-Object -Property WorkingSetMB -Maximum).Maximum

Write-Host ""
Write-Host "Measured over $Seconds seconds ($($samples.Count) samples):"
Write-Host ("  Average CPU:     {0:N2}%" -f $cpu)
Write-Host ("  Average memory:  {0:N2} MB" -f $mem)
Write-Host ("  Peak memory:     {0:N2} MB" -f $peakMem)
