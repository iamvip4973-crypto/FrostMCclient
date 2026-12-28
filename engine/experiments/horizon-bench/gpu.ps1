# Appends GPU engine running time (100 ns units) and total CPU per process once a second: epoch;pid;engine;value
param($Out)
$cs = Get-Process -Id $PID
while ($true) {
  $t = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()/1000
  try { $s = (Get-Counter '\GPU Engine(*)\Running Time' -EA Stop).CounterSamples } catch { continue }
  $lines = $s | Where-Object { $_.RawValue -gt 0 -and $_.InstanceName -match 'pid_(\d+)_.*eng_(\d+)_engtype_(.*)$' } | ForEach-Object { "$t;$($Matches[1]);$($Matches[2])$($Matches[3]);$($_.RawValue)" }
  [IO.File]::AppendAllLines($Out, [string[]]$lines)
}
