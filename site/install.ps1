# Install the PCDD command-line tool on Windows.
#
#   irm https://pcdd.dev/install.ps1 | iex
#
# Downloads the program from the latest GitHub release, checks its SHA-256, puts it in
# %LOCALAPPDATA%\Programs\pcdd and adds that folder to your PATH. It does not need an
# administrator. A copy installed with uv is upgraded with uv.
# Source: https://github.com/aledepaoligampel/pcdd/blob/main/site/install.ps1
& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue' # Drawing the bar makes Windows PowerShell download slowly.
  $PSNativeCommandUseErrorActionPreference = $false

  function Say($text) { Write-Host "pcdd: $text" }
  function Fail($text) { throw "pcdd: error: $text" }

  # What a program prints, read as UTF-8: a path can have accents. Windows PowerShell takes a
  # redirected stderr for an error of the script.
  function Ask($program, [string[]]$arguments) {
    $ErrorActionPreference = 'Continue'
    $before = [Console]::OutputEncoding
    try { [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false } catch { } # Without a console.
    try { & $program @arguments 2>$null } finally { try { [Console]::OutputEncoding = $before } catch { } }
  }

  function Find-Program($name) {
    Get-Command $name -CommandType Application, ExternalScript -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
  }

  function Find-Uv {
    $found = Find-Program uv
    if ($found) { return $found }
    foreach ($folder in $env:UV_INSTALL_DIR, $env:XDG_BIN_HOME, "$env:USERPROFILE\.local\bin", "$env:USERPROFILE\.cargo\bin") {
      if ($folder -and (Test-Path -LiteralPath "$folder\uv.exe" -PathType Leaf)) { return "$folder\uv.exe" }
    }
  }

  function Save-Url($url, $file) {
    try { Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $file } catch { Fail "could not download $url ($($_.Exception.Message))" }
  }

  function Install-Program($folder, $tool) {
    if (-not [Environment]::Is64BitOperatingSystem) { Fail 'there is no program for 32-bit Windows' }
    $name = 'pcdd-x86_64-pc-windows-msvc.tar.gz'
    $id = [guid]::NewGuid().ToString('N')
    $temporary = Join-Path ([IO.Path]::GetTempPath()) "pcdd-$id"
    $staged = "$folder\.pcdd-$id.exe"
    try {
      [void][IO.Directory]::CreateDirectory($temporary)
      Say "downloading $name"
      Save-Url "$base/$name" "$temporary\$name"
      Save-Url "$base/$name.sha256" "$temporary\$name.sha256"
      $expected = ([IO.File]::ReadAllText("$temporary\$name.sha256").Trim() -split '\s+')[0]
      $actual = (Get-FileHash -LiteralPath "$temporary\$name" -Algorithm SHA256).Hash
      if ($expected -ne $actual) { Fail "the SHA-256 of $name does not match; nothing was installed" }
      # The tar of Windows, not the one of Git; a 32-bit window finds it in Sysnative. It works inside
      # the folder because it does not understand every alphabet in a path.
      $system = if (Test-Path -LiteralPath "$env:SystemRoot\Sysnative") { 'Sysnative' } else { 'System32' }
      Push-Location -LiteralPath $temporary
      try { & "$env:SystemRoot\$system\tar.exe" -xzf $name pcdd.exe } finally { Pop-Location }
      if ($LASTEXITCODE -ne 0) { Fail "could not extract $name; nothing was installed" }
      [void][IO.Directory]::CreateDirectory($folder)
      # Written next to its place and then renamed, so a failure never leaves half a program.
      [IO.File]::Copy("$temporary\pcdd.exe", $staged)
      try { $version = Ask $staged '--version' } catch { $version = $null }
      if (-not $version) { Fail 'the program does not run on this system; nothing was installed' }
      # Windows does not overwrite a program in use, but it lets it change its name.
      $old = "$folder\.pcdd-$id.old"
      $replaces = Test-Path -LiteralPath $tool
      if ($replaces) { [IO.File]::Move($tool, $old) }
      try { [IO.File]::Move($staged, $tool) } catch {
        if ($replaces) { [IO.File]::Move($old, $tool) }
        throw
      }
    } finally {
      foreach ($path in $temporary, $staged) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force -ErrorAction SilentlyContinue }
      }
      # One that is still in use goes away the next time.
      if (Test-Path -LiteralPath $folder) {
        Get-ChildItem -LiteralPath $folder -Filter '.pcdd-*.old' -Force | Remove-Item -Force -ErrorAction SilentlyContinue
      }
    }
  }

  function Test-Listed($path, $folder) {
    @($path -split ';' | Where-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -eq $folder }).Count -gt 0
  }

  function Add-ToPath($folder) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
    try {
      # Read as it is written, so the entries that use %NAMES% keep them.
      $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
      if (-not (Test-Listed $path $folder)) {
        $all = if ($path.Trim(';')) { $path.TrimEnd(';') + ';' + $folder } else { $folder }
        $key.SetValue('Path', $all, 'ExpandString')
        # Any change made this way tells the open programs to read the variables again.
        [Environment]::SetEnvironmentVariable('PCDD_INSTALLER', $null, 'User')
        Say "added $folder to your PATH"
      }
    } finally { $key.Close() }
  }

  if ($env:OS -ne 'Windows_NT') { Fail 'this script is for Windows; on macOS and Linux run: curl -fsSL https://pcdd.dev/install.sh | sh' }
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  $base = if ($env:PCDD_DOWNLOAD_URL) { $env:PCDD_DOWNLOAD_URL } else { 'https://github.com/aledepaoligampel/pcdd/releases/latest/download' }

  $uv = Find-Uv
  if ($uv -and (@(Ask $uv @('tool', 'list')) -match '^pcdd ')) {
    Say "pcdd was installed with uv; upgrading it with $uv"
    # uv reports its progress on stderr, and the editor of Windows PowerShell takes that for an error.
    & { $ErrorActionPreference = 'Continue'; & $uv tool install --upgrade pcdd }
    if ($LASTEXITCODE -ne 0) { Fail 'uv could not upgrade pcdd' }
    $folder = Ask $uv @('tool', 'dir', '--bin')
    $tool = "$folder\pcdd.exe"
  } else {
    $folder = "$env:LOCALAPPDATA\Programs\pcdd"
    $tool = "$folder\pcdd.exe"
    $other = Find-Program pcdd
    if ($other -and (Test-Path -LiteralPath "$(Split-Path $other)\node_modules\@pcdd-dev\cli")) {
      Fail "pcdd was installed with npm, at $other; run npm uninstall -g @pcdd-dev/cli and then this again"
    }
    if ($other -and $other -ne $tool) {
      Fail "pcdd is already at $other; upgrade it there, for example with pipx upgrade pcdd, or delete it and run this again"
    }
    Install-Program $folder $tool
  }
  Add-ToPath $folder
  if (-not (Test-Listed $env:Path $folder)) { $env:Path = "$env:Path;$folder" }
  Say "done: $(Ask $tool '--version')"
  Say 'next: cd your-project; pcdd init'
}
