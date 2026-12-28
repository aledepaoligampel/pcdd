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
$code = if ($ended) { $process.ExitCode } else { $process.Kill(); 'none' }
[IO.File]::WriteAllText($result, "ready=$ready sent=$sent ended=$ended code=$code")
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
# Git waits for this hook while PCDD asks it for the changed files.
[IO.File]::WriteAllText("$project\.git\wait.sh", "#!/bin/sh`necho x > .git/started`nsleep 60`n")
git -C $project config core.fsmonitor .git/wait.sh
Interrupt $project "$project\.git\started" 'review --pass someone'
git -C $project config --unset core.fsmonitor
if ((Test-Path "$project\pcdd\reviews.md") -or (Test-Path "$project\.git\pcdd-review.json") -or (Test-Path "$project\.pcdd\lock")) {
  throw 'FAILED: an interrupted review was recorded'
}
'ok: an interrupted review is not recorded'
