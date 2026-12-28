# Checks site/install.ps1 on a disposable Windows machine: it changes the user's PATH in the registry.
# Usage: installer.ps1 <folder with the release files and the wheel>, from the repository.
param([Parameter(Mandatory)][string]$built)
$ErrorActionPreference = 'Stop'
$root = (Get-Location).Path
$name = 'pcdd-x86_64-pc-windows-msvc.tar.gz'
$work = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString('N'))
$env:LOCALAPPDATA = "$work\Local App"
$env:USERPROFILE = "$work\Jos$([char]0xE9)" # An accent, without depending on the encoding of this file.
$served = "$work\served"
foreach ($folder in $env:LOCALAPPDATA, $env:USERPROFILE, "$served\changed") { [void](New-Item -ItemType Directory -Path $folder) }
Copy-Item "$built\$name", "$built\$name.sha256" $served
Copy-Item "$served\$name.sha256" "$served\changed"
[IO.File]::WriteAllBytes("$served\changed\$name", [IO.File]::ReadAllBytes("$served\$name") + [byte]1)
Copy-Item "$root\site\install.ps1" $served

function Check($what, $value) { if (-not $value) { throw "FAILED: $what" }; "ok: $what" }
function Install { Invoke-RestMethod "$url/install.ps1" | Invoke-Expression }
# Why it was refused, or nothing.
function Refused { try { Install; '' } catch { "$_" } }
function Registry { [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true) }
function Raw-Path { (Registry).GetValue('Path', '', 'DoNotExpandEnvironmentNames') }

$python = (Get-Command python).Source
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "(.*?)"').Groups[1].Value
$url = 'http://127.0.0.1:8765'
$server = Start-Process $python -ArgumentList '-m', 'http.server', '8765', '--bind', '127.0.0.1' -WorkingDirectory $served -PassThru -WindowStyle Hidden
$before = $env:Path
try {
  foreach ($attempt in 1..50) { try { [void](Invoke-WebRequest -UseBasicParsing "$url/install.ps1"); break } catch { Start-Sleep -Milliseconds 200 } }
  $folder = "$env:LOCALAPPDATA\Programs\pcdd"
  $tool = "$folder\pcdd.exe"
  (Registry).SetValue('Path', '%USERPROFILE%\mine;C:\Other\', 'ExpandString')

  Check 'nothing is installed yet' (-not (Get-Command pcdd, uv -ErrorAction SilentlyContinue))
  $env:PCDD_DOWNLOAD_URL = "$url/changed"
  Check 'a changed download is refused' ((Refused) -match 'does not match')
  Check 'and leaves nothing' (-not (Test-Path $folder) -and (Raw-Path) -eq '%USERPROFILE%\mine;C:\Other\')

  $env:PCDD_DOWNLOAD_URL = $url
  Install
  Check 'it is installed and works in the same window' ((pcdd --version) -eq $version)
  Check 'PATH keeps the other entries as they were' ((Raw-Path) -eq "%USERPROFILE%\mine;C:\Other\;$folder")
  Check 'and its kind' ((Registry).GetValueKind('Path') -eq 'ExpandString')

  # With the program in use, as when an agent runs it.
  $project = "$work\project"
  [void](New-Item -ItemType Directory -Path $project)
  git init -q $project
  pcdd --project $project init
  Check 'init works' ($LASTEXITCODE -eq 0)
  [IO.File]::WriteAllText("$project\.pcdd\config.json", '{"schema": 1, "gate": ["ping -n 60 127.0.0.1"], "database_gate": []}')
  $busy = Start-Process $tool -ArgumentList '--project', "$project", 'gate' -PassThru -WindowStyle Hidden
  Start-Sleep -Seconds 2
  Check 'the program is in use' (-not $busy.HasExited)
  Install
  Check 'a second run replaces it' ((pcdd --version) -eq $version)
  Check 'without repeating the PATH' ((Raw-Path) -eq "%USERPROFILE%\mine;C:\Other\;$folder")
  taskkill /F /T /PID $busy.Id | Out-Null
  $busy.WaitForExit()
  Install
  Check 'only the program is left' ((@(Get-ChildItem $folder -Force).Name -join ',') -eq 'pcdd.exe')

  $env:PCDD_DOWNLOAD_URL = "$url/changed"
  $installed = (Get-FileHash $tool).Hash
  Check 'a changed update is refused' ((Refused) -match 'does not match')
  Check 'and the installed program stays' ((Get-FileHash $tool).Hash -eq $installed -and @(Get-ChildItem $folder -Force).Count -eq 1)

  & "$root\tests\windows\ctrl-c.ps1" $tool $work

  # Each part starts without what the one before installed.
  Remove-Item $folder -Recurse -Force
  $other = "$work\other"
  [void](New-Item -ItemType Directory -Path $other)
  tar.exe -xzf "$served\$name" -C $other pcdd.exe
  $env:Path = "$other;$before"
  $env:PCDD_DOWNLOAD_URL = $url
  Check 'a copy from another tool is not repeated' ((Refused) -match 'already at' -and -not (Test-Path $tool))

  [void](New-Item -ItemType Directory -Path "$other\node_modules\@pcdd-dev\cli")
  Check 'the npm launcher is told apart' ((Refused) -match 'npm uninstall -g @pcdd-dev/cli')

  & $python -m venv "$work\venv"
  & "$work\venv\Scripts\python.exe" -m pip install -q uv
  $env:Path = "$work\venv\Scripts;$env:USERPROFILE\.local\bin;$before"
  $env:UV_FIND_LINKS = $built
  uv tool install pcdd==0.9.0
  Check 'uv installed the old version' ((pcdd --version) -eq '0.9.0')
  Install
  Check 'uv upgraded it' ((pcdd --version) -eq $version)
  Check 'and there is one copy' (-not (Test-Path $tool))
  Check 'whose folder is on PATH as it is written' ((Raw-Path) -eq "%USERPROFILE%\mine;C:\Other\;$folder;$env:USERPROFILE\.local\bin")
} finally {
  Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
}
