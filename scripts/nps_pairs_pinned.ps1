param([string]$base, [string]$new, [string]$file = "games/tl_many.g", [int]$minutes = 8, [int]$nodes = 20000, [int]$mask = 0x40)
# scripts/nps_pairs_pinned.ps1 -base a.exe -new b.exe [-file games/tl_many.g] [-minutes 8] [-nodes 20000]: far less noisy than nps_pairs.sh.
# Interleaved NPS pairs, each run pinned to one logical core at High priority.
$env:AB_NODES = "$nodes"
$deadline = (Get-Date).AddMinutes($minutes)
$ratios = @()
$pair = 0
$tmp = [System.IO.Path]::GetTempFileName()
function Run-One([string]$exe) {
    $p = Start-Process -FilePath $exe -ArgumentList "abbench $file 99" -NoNewWindow -PassThru -RedirectStandardOutput $tmp -RedirectStandardError "$tmp.err"
    try { $p.ProcessorAffinity = [IntPtr]$mask; $p.PriorityClass = 'High' } catch {}
    $p.WaitForExit()
    $line = Get-Content $tmp | Select-Object -Last 1
    if ($line -match 'nodes (\d+) in [0-9.]+s \((\d+) nps\)') { return @([int64]$matches[1], [double]$matches[2]) }
    throw "bench failed: $line"
}
$last = 0
while ($true) {
    $now = Get-Date
    if ($pair -gt 0 -and $now.AddSeconds($last) -gt $deadline) { break }
    $t0 = Get-Date
    if ($pair % 2 -eq 0) { $b = Run-One $base; $n = Run-One $new } else { $n = Run-One $new; $b = Run-One $base }
    $last = ((Get-Date) - $t0).TotalSeconds
    if ($b[0] -ne $n[0]) { Write-Output "WARNING: node counts differ ($($b[0]) vs $($n[0]))" }
    $r = $n[1] / $b[1]
    $ratios += $r
    $pair++
    Write-Output ("pair {0}: base {1} new {2} ratio {3:N4}" -f $pair, $b[1], $n[1], $r)
}
$s = $ratios | Sort-Object
$m = if ($s.Count % 2) { $s[($s.Count - 1) / 2] } else { ($s[$s.Count / 2 - 1] + $s[$s.Count / 2]) / 2 }
$mean = ($ratios | Measure-Object -Average).Average
Write-Output ("median {0:N4} mean {1:N4} over {2} pairs (min {3:N4} max {4:N4})" -f $m, $mean, $s.Count, $s[0], $s[-1])
