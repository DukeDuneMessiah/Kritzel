# Measures CPU, GPU and clock rate during a pen test. Read-only, no window or screen access.
# Unlike Get-Counter, the CIM classes do not depend on the Windows display language.
param(
    [Parameter(Mandatory = $true)][string]$Output,
    [string]$ProcessName = 'kritzel-desktop',
    [int]$IntervalSeconds = 2,
    [int]$MaxSeconds = 900
)

$deadline = (Get-Date).AddSeconds($MaxSeconds)
$process = $null
while (-not $process -and (Get-Date) -lt $deadline) {
    $process = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $process) { Start-Sleep -Milliseconds 300 }
}
if (-not $process) { exit 1 }

$cores = [Environment]::ProcessorCount
"zeit_s,prozess_cpu_prozent_gesamt,threads_oben,gpu3d_prozent,gpu_kopie_prozent,gpu_gesamt_system_prozent,takt_mhz,leistung_prozent,kerne_auslastung" |
    Out-File -FilePath $Output -Encoding utf8

$start = Get-Date
$lastTime = $start
$lastCpu = $process.TotalProcessorTime
$lastThreads = @{}
foreach ($t in $process.Threads) { $lastThreads[$t.Id] = $t.TotalProcessorTime }

while (-not $process.HasExited -and (Get-Date) -lt $deadline) {
    Start-Sleep -Seconds $IntervalSeconds
    $process.Refresh()
    if ($process.HasExited) { break }
    $now = Get-Date
    $span = ($now - $lastTime).TotalSeconds
    $cpu = $process.TotalProcessorTime
    $total = (($cpu - $lastCpu).TotalSeconds / $span / $cores) * 100

    # The three most active threads, with priority: 15 input (TIME_CRITICAL), 2 present, 1 UI.
    $rows = foreach ($t in $process.Threads) {
        $before = $lastThreads[$t.Id]
        if ($null -ne $before) {
            [pscustomobject]@{
                Priority = $t.CurrentPriority
                Core = (($t.TotalProcessorTime - $before).TotalSeconds / $span) * 100
            }
        }
        $lastThreads[$t.Id] = $t.TotalProcessorTime
    }
    $top = ($rows | Sort-Object Core -Descending | Select-Object -First 4 |
        ForEach-Object { 'p{0}:{1:N1}' -f $_.Priority, $_.Core }) -join ' '

    $gpu = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -ErrorAction SilentlyContinue
    $own = $gpu | Where-Object { $_.Name -match "pid_$($process.Id)_" }
    $gpu3d = ($own | Where-Object { $_.Name -match 'engtype_3D' } | Measure-Object UtilizationPercentage -Sum).Sum
    $gpuCopy = ($own | Where-Object { $_.Name -match 'engtype_Copy' } | Measure-Object UtilizationPercentage -Sum).Sum
    $gpuAll = ($gpu | Where-Object { $_.Name -match 'engtype_3D' } | Measure-Object UtilizationPercentage -Sum).Sum

    $info = Get-CimInstance Win32_PerfFormattedData_Counters_ProcessorInformation -Filter "Name='_Total'" -ErrorAction SilentlyContinue
    $perCore = Get-CimInstance Win32_PerfFormattedData_Counters_ProcessorInformation -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -notmatch '_Total' } | Sort-Object Name |
        ForEach-Object { $_.PercentProcessorTime }

    '{0:N1},{1:N2},"{2}",{3},{4},{5},{6},{7},"{8}"' -f `
        ($now - $start).TotalSeconds, $total, $top, [int]$gpu3d, [int]$gpuCopy, [int]$gpuAll, `
        $info.ProcessorFrequency, $info.PercentProcessorPerformance, ($perCore -join ' ') |
        Out-File -FilePath $Output -Encoding utf8 -Append

    $lastTime = $now
    $lastCpu = $cpu
}
