# Start-up programs at sign-in

The [planner](../crates/rf-startup/src/plan.rs) decides what to start and in which order.
The [Windows implementation](../crates/rf-win/src/startup/mod.rs) supplies the list and launcher.
Beside Explorer, use only the list and dry run. Explorer already handles sign-in.

The [shell host](../crates/rf-app/src/shell/startup.rs) starts the run on its own thread after its windows exist.
It must have been started by the guard as the Windows shell. It checks for Explorer and a sign-in marker before launching anything.
The marker normally lives with settings and accounts for linked Windows tokens. A guard restart should not repeat the run.

## What is listed

In the order Windows handles them (research note 1, section 5.1):

1. `Policies\Explorer\Run` (HKLM, HKLM 32-bit view, HKCU)
2. `Run` (HKLM, HKLM 32-bit view, HKCU), with the user's on/off choice from `Explorer\StartupApproved\{Run, Run32}` (for machine-wide entries, `HKCU` overlays `HKLM`)
3. `RunOnce` (HKLM, HKLM 32-bit view, HKCU)
4. the user's Startup folder, then the common one, with `Explorer\StartupApproved\StartupFolder` (for the common folder, `HKCU` overlays `HKLM`)

Per entry: source, name, the command as stored, program and arguments (cut as `CreateProcess` cuts a command line), on/off,
whether the program exists, whether a process with that image path runs now.

## What is not listed, and why

* **Packaged (Store) apps' start-up tasks.** There is no documented, read-only way to list them. Explorer uses an internal WinRT
  class; the state lives under `HKCU\Software\Classes\Local Settings\...\AppModel\SystemAppData\<package family>\<task id>` in a
  layout that was only observed (`State` 2 = enabled, 1 = disabled by the user). Reading that would be a guess about an
  undocumented layout, so they are left out, and a run cannot start them. Task Manager's Startup tab does show them, so its count is
  larger than ours by that many entries.
* `RunOnceEx`, group-policy start-up scripts, logon scripts and anything the Task Scheduler starts.

## What the plan does

* Shell-critical entries (`ctfmon.exe` and the wallpaper exception below) first, then a wait for the shell (limit 30 s), a settle time (2 s), then everything else in
  source order, 500 ms apart. `RunOnce` values named with `!` (delete after the command ran, waited for up to 60 s each) go last, so a
  hung installer delays nothing else.
* The planner skips entries in Safe Mode except for `*` RunOnce values. Other reasons to skip include HKLM RunOnce without an elevated shell, disabled by the user, an on/off value of unknown
  layout (never guessed), shortcut unreadable, no program, program missing, a registry command with an unexpanded `%VARIABLE%`, a
  shortcut that asks to run as administrator, already running (also: a process of the same file name whose path cannot be read, as
  an elevated instance is), same command as an earlier entry. A program that is given a link to open
  (`steam.exe steam://rungameid/3419430`, a Steam game) starts even when it already runs. A RunOnce job is never a duplicate: it has a value to delete.
* RunOnce: the value is deleted before the command starts (a failed delete means no start); with `!` after the command ran to its
  end. A skipped value is never deleted.
* Just before a launch the launcher is asked again whether the program runs (the list is read once, launches come seconds later).
* [The launcher](../crates/rf-win/src/startup/system.rs) tries `CreateProcess` for an executable with a 15-second launch limit.
  If elevation is required, it retries through the shell only when the session policy permits silent elevation.
  Other files use `ShellExecuteEx`. An associated program may prompt.
* A stop request never splits a delete + launch pair; a wait for a `!` job ends on a stop request.
* `run_session` runs once per sign-in: it asks a marker (the logon session's LUID in a small file) and marks after a run that was not
  stopped, so a host the guard restarts does not start the whole list again.
* The real launcher and the real RunOnce delete cannot be built without a `ShellModeToken`, which `ShellModeToken::detect()` hands
  out only when no `explorer.exe` of the Windows folder runs in the session.

## What remains to verify in a disposable VM

Use the planner tests and fakes for routine changes. Never test a live sign-in or change the shell on a working PC.

1. Whether Explorer expands `%VARIABLES%` in a plain REG_SZ Run value. Until settled such an entry is skipped
   (`unexpanded-variable`), never started with a command cut at the wrong space.
2. Confirm on Windows that when a user toggles a machine-wide entry (`RunMachine`, `RunMachine32`, or `StartupFolderCommon`) in Task Manager, Windows writes the override under `HKCU\...\StartupApproved\{Run, Run32, StartupFolder}` and overlays it on `HKLM` (already implemented in `collect::approvals`: `HKLM` is read first and `HKCU` overrides matching names).
3. The working folder Explorer gives a Run command (we pass none; a shortcut keeps its own).
4. Whether Explorer enforces the documented 260-character limit on a Run value (we split up to the 32,767 of `CreateProcess`).
5. Whether the 32-bit view of `Policies\Explorer\Run` is read by Explorer (the notes do not name it; it is listed, and empty here).
6. Whether the Startup folders and the policy keys are skipped in Safe Mode as Run is (documented for Run only).
7. The default delay Explorer applies (`Explorer\Serialize\StartupDelayInMSec`, absent here): our settle and stagger times are our own.
8. WOW64 file-system redirection is not reproduced.
9. Running with the real launcher: that a Run command starts, that `!` waits and deletes, that the elevation policy is respected, that a second `run_session` in one sign-in starts nothing. Never run on the development PC.

## Probe

`.\scripts\cargo-guard.cmd run -p rf-win --example startup_probe` prints counts per source and the dry-run plan with every entry named by its source and
number (`HKCU Run #3: exists, enabled, already running -> skip`); `-- --names` adds the names, for the user's own eyes. It opens the
registry for reading, lists the Startup folders, reads shortcuts on the shell thread and takes a process snapshot. It creates no
window and starts nothing.

## Wallpaper Engine at sign-in

With rustyfiles as the shell and its live wallpaper host running, enabled
`wallpaper32.exe` and `wallpaper64.exe` startup entries join the early launch
group. They avoid the ordinary two-second settle and half-second per-app gaps.
This does not change CPU priority, create startup entries, or schedule Steam,
services or scheduled tasks.
