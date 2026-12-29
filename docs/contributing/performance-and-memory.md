# Performance and memory

Compare the same action on clean main and your change. Use release builds for reported numbers. Record the commits, Windows version, CPU, GPU, RAM, storage, display scale and refresh rate. Keep the same view, window size, files, sort, selection, preview state, renderer and cache conditions. Change one variable at a time.

## Prepare a copy

Follow [Start a test copy](testing.md#start-a-test-copy) through the environment lines. Set any trace flags before launch. For a release run use the following last line from the repository root.

```powershell
.\scripts\cargo-guard.cmd run --release -p rf-app --bin rustyfiles -- "$files"
```

Do not time Cargo or compilation. For measurements across launches, keep the executable, test configuration and input fixed. Take one warm-up and at least three measured runs. Report individual times and their median. Compare like with like. Starting a new process with cached files is different from reading a cold disk.

## Startup and folder opening

| Question | Method |
|---|---|
| Where did startup time go? | `RUSTYFILES_TRACE_START=1` writes [`start_mark`](../../crates/rf-app/src/lib.rs) times since process creation to stderr. Compare “main”, “settings loaded”, “opening the window” and “window opened”. Use the console debug build to locate a delay. The Windows release [entry point](../../crates/rf-app/src/main.rs) uses the GUI subsystem. A missing console line is not a zero. |
| When did the window and list appear? | Use **Settings › System › Diagnostics** and the speed test in a disposable environment. Record window time and settled time separately. Compare the empty folder, 1,000, 10,000 and 100,000 files and pictures. Flag timeouts separately. |
| Is the wait in the listing or applying the result? | Set `RUST_LOG=warn,rf_app=info` and `RUSTYFILES_TRACE_LIVE=1`. Read `rustyfiles.log` in the test configuration. [folder_view.rs](../../crates/rf-app/src/folder_view.rs) logs the first list and separates background relisting from time applying each live update. |
| What does the directory walk alone cost? | With a disposable tree in `$files`, run `.\scripts\cargo-guard.cmd run --release -p rf-win --example list_bench -- "$files"`. This [single-thread comparison](../../crates/rf-win/examples/list_bench.rs) excludes window creation and painting. |

The [Windows measurement](../../crates/rf-win/src/bench.rs) looks for a new window, sizes it to 1200 × 800 and samples its picture about every 30 ms. The last change before 500 ms of quiet is the settled time. The quiet wait is excluded. A moving overlay can spoil a run. The [test plan](../../crates/rf-app/src/bench.rs) discards round zero and measures three rounds with a 45-second open timeout.

**For a warm process**, use a fresh test shell with the same scratch setup. Replace the `RUSTYFILES_MULTI_INSTANCE` assignment with `$env:RUSTYFILES_INSTANCE = $tag`. Make sure the multi-instance variable is absent, even from the parent shell. The [speed test](../../crates/rf-app/src/bench_view.rs) gives its warm child a unique instance name. A multi-instance flag inherited from the parent can defeat handover. Confirm a shared process for warm runs and a new PID for cold runs. A shared process's memory includes work it was already doing.

The speed test uses `%LOCALAPPDATA%\rustyfiles\bench` when local app data is available. It creates files, can open other file managers and runs file operations. Use a disposable test account or VM. For a shorter Windows comparison, [bench_cli](../../crates/rf-app/examples/bench_cli.rs) with `quick` selects just the 10,000-file open test and includes detected applications. It needs the release executable beside the examples directory.

```powershell
.\scripts\cargo-guard.cmd build --release -p rf-app --bin rustyfiles
.\scripts\cargo-guard.cmd run --release -p rf-app --example bench_cli -- quick
```

## Drawing and responsiveness

1. Fix the renderer with `RUSTYFILES_RENDERER=gpu` or `cpu` for a comparison. Also try `auto` if switching matters. **Settings › System › Performance** shows the current backend, GPU and CPU load, last frame and switch count. A single last-frame reading cannot describe a whole scroll.
2. Replay a fixed sequence. For example, scroll the same folder down and back for ten seconds, moving selection twice per second. Repeat with previews on and off. Include a quiet interval. Record file count, thumbnail warmth, refresh rate and any concurrent changes.
3. With a frame trace, keep time spent drawing on the interface thread separate from gaps between frames. Report sample count, median, p95, p99, maximum and gaps above the display interval (1,000 divided by Hz, in ms). The [README](../../README.md#how-fast) names `GPUI_FRAME_LOG=frames.tsv`. Verify the particular GPUI build actually writes a file and check its units before using it. If unavailable, report only the observations you made.
4. `RUSTYFILES_TRACE_STALL=1` enables the [stall trace](../../crates/rf-app/src/ui_stall.rs). A 10 ms wake-up measures lateness, with a default threshold of 50 ms. A value of at least 10 sets the threshold in ms. Report stalls separately from frame cost. Compare an untraced run as well.
5. For textures and glass, use `RUST_LOG=warn,rf_app=info,rf_glass=info`, `RUSTYFILES_GPU_LOG=1` and `RUSTYFILES_GLASS_STATS=1`. [GPU logging](../../crates/rf-app/src/last_window.rs) samples dedicated and shared GPU memory every five seconds. [Glass statistics](../../crates/rf-glass/src/lib.rs) help find drawing that continues at rest. Keep the same logging in both builds. The GPU logger itself starts a thread.

For HyperGlass, run [lens_pace](../../crates/rf-win/examples/lens_pace.rs) on a Windows test desktop. It opens two windows and moves a lens 14 times. Change only the background between runs.

```powershell
.\scripts\cargo-guard.cmd run --release -p rf-win --example lens_pace -- still
.\scripts\cargo-guard.cmd run --release -p rf-win --example lens_pace -- moving
```

Record glass state, time to first draw, median, p90, p99 and worst gap between draws, and the count over 12 ms. Discard a run with no draws. These intervals describe the glass engine. Measure the file list separately.

## Required leak check

**Run a leak check for every change that can leave resources alive for the life of the program.** Include repeated window creation and close, caches, watchers, threads, timers, subscriptions, handles, GDI and USER objects, COM objects and textures. This also applies to a resident add-on.

### Read one process

Pick the test process in Task Manager's Details tab. Check its PID and executable path. Choose the process that owns the resource, for example the Dock host for an island. Run this in a second Windows PowerShell session under the same user. Type the numeric PID when asked. The snippet only samples that process. It never starts or closes the target. Use a separate run for each helper.

```powershell
if (-not ('RustyfilesCounters' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class RustyfilesCounters {
    [DllImport("user32.dll", SetLastError = true)]
    public static extern uint GetGuiResources(IntPtr process, uint flags);
}
'@
}

[int]$processId = Read-Host 'PID of the test process'
$target = Get-Process -Id $processId -ErrorAction Stop
try {
    $started = $target.StartTime
    $target.ProcessName
    $readings = foreach ($stage in 'Warm baseline','After N','Rest','After another N','Rest again') {
        [void](Read-Host "$stage - press Enter to sample")
        $target.Refresh()
        if ($target.HasExited -or $target.StartTime -ne $started) {
            throw 'Target exited. Restart the comparison with a new baseline.'
        }
        $handle = $target.Handle
        $gdiCount = [RustyfilesCounters]::GetGuiResources($handle, 0)
        $userCount = [RustyfilesCounters]::GetGuiResources($handle, 1)
        $sample = [pscustomobject]@{
            Stage = $stage
            Time = Get-Date -Format 'HH:mm:ss'
            ProcessId = $processId
            PrivateMiB = [math]::Round($target.PrivateMemorySize64 / 1MB, 2)
            ResidentMiB = [math]::Round($target.WorkingSet64 / 1MB, 2)
            Handles = $target.HandleCount
            GDI = $gdiCount
            USER = $userCount
            Threads = $target.Threads.Count
            CpuSeconds = [math]::Round($target.TotalProcessorTime.TotalSeconds, 2)
        }
        $sample | Format-List | Out-Host
        $sample
    }
    $readings | Format-Table -AutoSize
} finally {
    $target.Dispose()
}
```

A zero GUI count can mean no such objects or a failed query. Cross-check unexpected zeros with the GDI objects and USER objects columns in Task Manager. If access fails, check the PID and user. Do not elevate.

### Repeat the lifetime

1. Keep one test window or the resident process alive. Warm up the feature once, close it and wait for outstanding work to finish. Sample the baseline. Keep recording the **same PID**. For an add-on that exits after a command, verify each process exits and measure any persistent host separately.
2. Define a round precisely. For example, open a second window on the same pictures, preview one file, close the preview and window, then return to the first folder. Use the same inputs for N rounds, for example 30. Sample immediately after the last close.
3. Leave the process alone for a fixed interval, for example 60 seconds. Allow longer than any known delayed cleanup. Sample again. Repeat another N rounds and the same rest. Check cancellation, errors and a folder change while a request is pending in separate runs.
4. Repeat with different inputs until a cache should evict. Record its actual limit. For example the [switcher icon cache](../../crates/rf-app/src/shell/switcher/view.rs) clears on insertion when it already holds 96 entries. Check both eviction and reuse.
5. Compare rested samples on both builds. A bounded cache can rise during warm-up and then level off or cycle at its limit. An allocator can retain freed pages. A lasting rise per identical round, increasing counts after each rest or an object still owned after its expected release needs investigation. A lost handle is a leak even with flat memory.

**PrivateMiB** is private committed memory. **ResidentMiB** is the working set currently in RAM, including shared pages. It can shrink when pages leave RAM while private commit keeps growing. The benchmark's private working set is a different measure again. Never add these figures together.

**Handles** count process handles to system objects. **GDI** counts drawing objects such as bitmaps and brushes. **USER** includes windows and menus. Compare thread counts and the change in cumulative CPU seconds across equal idle periods. A timer can keep waking with flat counts. Check that watchers stop, subscriptions drop, COM references are released on their owning apartment and GPU allocations settle. These counters alone cannot prove those lifetimes.

## Evidence for the pull request

Give the action, N, rest duration, machine, profile, process role, cache limit, time samples and the five rows from each build. Include idle CPU and GPU observations where relevant. Explain any retained resources and how you checked their owners. Report errors, timeouts and untested paths. Keep personal paths and raw private logs out of the report.
