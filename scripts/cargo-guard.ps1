# Runs cargo while other builds or agents may be running on this machine:
# one cargo build at a time, at most 4 compiler jobs, no incremental cache and
# no debug info in dev/test builds. Pass a toolchain first if needed
# (scripts\cargo-guard.cmd +1.100.1 test -p rf-core). Run this through
# cargo-guard.cmd from PowerShell so `--` is not dropped by PowerShell.
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '4' }
if (-not $env:CARGO_INCREMENTAL) { $env:CARGO_INCREMENTAL = '0' }
if (-not $env:CARGO_PROFILE_DEV_DEBUG) { $env:CARGO_PROFILE_DEV_DEBUG = '0' }
if (-not $env:CARGO_PROFILE_TEST_DEBUG) { $env:CARGO_PROFILE_TEST_DEBUG = '0' }

$CargoArgs = @($args)

$mutex = New-Object System.Threading.Mutex($false, 'Local\rustyfiles-cargo-guard')
$locked = $false
$code = 0
try {
    # (a build that was killed leaves the mutex "abandoned": the wait throws, but it is ours then)
    try {
        if (-not $mutex.WaitOne(0)) {
            Write-Host 'cargo-guard: another cargo build is running, waiting...'
            $mutex.WaitOne() | Out-Null
        }
    } catch [System.Threading.AbandonedMutexException] {}
    $locked = $true
    try { [System.Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal' } catch {}
    & cargo @CargoArgs 2>&1 | ForEach-Object {
        if ($_ -is [System.Management.Automation.ErrorRecord]) { Write-Host $_.Exception.Message }
        else { Write-Host $_ }
    }
    $code = $LASTEXITCODE
} finally {
    if ($locked) { try { $mutex.ReleaseMutex() } catch {} }
    $mutex.Dispose()
}
exit $code
