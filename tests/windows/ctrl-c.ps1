# Ctrl+C on Windows, with the signal of a real console. Usage: ctrl-c.ps1 <pcdd.exe> <empty folder>
param([Parameter(Mandatory)][string]$tool, [Parameter(Mandatory)][string]$work)
$ErrorActionPreference = 'Stop'

# The signal reaches every program of a console, so it is sent from one of its own.
$inside = @'
param($tool, $project, $started, $result, [string]$command)
Add-Type -Namespace Win32 -Name Console -MemberDefinition @"
[DllImport("kernel32.dll")] public static extern bool SetConsoleCtrlHandler(System.IntPtr handler, bool add);
[DllImport("kernel32.dll")] public static extern bool GenerateConsoleCtrlEvent(uint signal, uint group);
"@
[void][Win32.Console]::SetConsoleCtrlHandler([IntPtr]::Zero, $false)
$start = New-Object Diagnostics.ProcessStartInfo $tool, "--project ""$project"" $command"
$start.UseShellExecute = $false
$process = [Diagnostics.Process]::Start($start)
foreach ($attempt in 1..100) { if (Test-Path $started) { break }; Start-Sleep -Milliseconds 100 }
$ready = (Test-Path $started) -and -not $process.HasExited
Start-Sleep -Milliseconds 300
[void][Win32.Console]::SetConsoleCtrlHandler([IntPtr]::Zero, $true)
$sent = [Win32.Console]::GenerateConsoleCtrlEvent(0, 0)
$ended = $process.WaitForExit(10000)
$left = ''
if (-not $ended -and $env:DIAGNOSE) {
  $left = (Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(pcdd|git|sh|bash|sleep)' } | ForEach-Object { "$($_.Name)#$($_.ProcessId)<$($_.ParentProcessId)" }) -join ' '
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $ended = $process.WaitForExit(70000)
  $left += " waited=$($clock.Elapsed.TotalSeconds)"
}
$code = if ($ended) { $process.ExitCode } else { $process.Kill(); 'none' }
[IO.File]::WriteAllText($result, "ready=$ready sent=$sent ended=$ended code=$code left=[$left]")
'@
[IO.File]::WriteAllText("$work\inside.ps1", $inside)

function Interrupt($project, $started, $command) {
  $result = "$work\result.txt"
  Remove-Item $result -ErrorAction SilentlyContinue
  $shell = (Get-Process -Id $PID).Path
  $arguments = "-NoProfile -ExecutionPolicy Bypass -File ""$work\inside.ps1"" ""$tool"" ""$project"" ""$started"" ""$result"" ""$command"""
  Start-Process $shell -ArgumentList $arguments -WindowStyle Hidden -Wait
  $said = [IO.File]::ReadAllText($result)
  Write-Host "ctrl-c: $command -> $said"
  if ($said -notmatch 'ready=True sent=True ended=True code=(?!0$)') { throw "FAILED: Ctrl+C does not stop $command" }
}

function New-Project($name) {
  $project = "$work\$name"
  [void](New-Item -ItemType Directory -Path $project)
  git init -q $project
  & $tool --project $project init | Out-Null
  $project
}

$project = New-Project 'ctrl-c gate'
# The mark goes in .git: a gate that changes the project is never saved.
function Set-Gate($seconds) {
  [IO.File]::WriteAllText("$project\.pcdd\config.json", ('{"schema": 1, "gate": ["echo x> .git\\started.tmp&& ping -n ' + $seconds + ' 127.0.0.1"], "database_gate": []}'))
}
Set-Gate 1
& $tool --project $project gate | Out-Null
if (-not (Test-Path "$project\.git\pcdd-gate.json")) { throw 'FAILED: this gate has to be saved when nobody interrupts it' }
Remove-Item "$project\.git\pcdd-gate.json", "$project\.git\started.tmp"
Set-Gate 60
Interrupt $project "$project\.git\started.tmp" 'gate'
if (Test-Path "$project\.git\pcdd-gate.json") { throw 'FAILED: an interrupted gate was saved as passed' }
'ok: an interrupted gate is not saved'

$project = New-Project 'ctrl-c review'
git -C $project -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m start
# Git is slow to say which commit this is, so the signal finds it working.
$slow = "$work\slow"
[void](New-Item -ItemType Directory -Path $slow)
[IO.File]::WriteAllText("$slow\git.cs", @'
using System; using System.Diagnostics; using System.IO; using System.Threading;
class Git {
  static int Main(string[] arguments) {
    if (Array.IndexOf(arguments, "--verify") >= 0) { File.WriteAllText(Environment.GetEnvironmentVariable("SLOW_GIT_STARTED"), "x"); Thread.Sleep(60000); }
    for (int i = 0; i < arguments.Length; i++) arguments[i] = "\"" + arguments[i] + "\"";
    var start = new ProcessStartInfo(Environment.GetEnvironmentVariable("REAL_GIT"), string.Join(" ", arguments));
    start.UseShellExecute = false;
    var git = Process.Start(start); git.WaitForExit(); return git.ExitCode;
  }
}
'@)
& "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo "/out:$slow\git.exe" "$slow\git.cs"
if ($LASTEXITCODE -ne 0) { throw 'FAILED: the slow Git was not built' }
$path = $env:Path
$env:REAL_GIT = (Get-Command git -CommandType Application | Select-Object -First 1).Source
$env:SLOW_GIT_STARTED = "$work\slow.tmp"
$env:Path = "$slow;$path"
Interrupt $project $env:SLOW_GIT_STARTED 'review --pass someone'
$env:Path = $path
if ((Test-Path "$project\pcdd\reviews.md") -or (Test-Path "$project\.git\pcdd-review.json") -or (Test-Path "$project\.pcdd\lock")) {
  throw 'FAILED: an interrupted review was recorded'
}
'ok: an interrupted review is not recorded'
& $tool --project $project review --pass someone | Out-Null
if (-not (Test-Path "$project\.git\pcdd-review.json")) { throw 'FAILED: this review has to be recorded when nobody interrupts it' }

# DIAGNOSTIC: a hook of Git that may outlive the signal.
$project = New-Project 'ctrl-c hook'
git -C $project -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m start
[IO.File]::WriteAllText("$project\.git\wait.sh", "#!/bin/sh`necho x > .git/started`nsleep 60`n")
git -C $project config core.fsmonitor .git/wait.sh
$env:DIAGNOSE = '1'
try { Interrupt $project "$project\.git\started" 'review --pass someone' } catch { "hook: $_" }
$env:DIAGNOSE = ''
"hook: recorded=$(Test-Path "$project\pcdd\reviews.md") lock=$(Test-Path "$project\.pcdd\lock")"
