# The Windows desktop lane, shared by a real Windows host and the hosted job.
#
# Every step here is the same command the release gate runs, so a green local
# run and a green CI run mean the same thing. Build outputs, staging and the
# packaged ZIP are produced by the repository scripts, not by this driver.
[CmdletBinding()]
param(
  [ValidateSet('debug', 'release')][string]$Mode = 'debug',
  [string[]]$Steps = @('tests', 'flutter-static', 'probe', 'build', 'stage', 'journey', 'zip', 'installer'),
  [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
  [string]$Archive = ''
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows_lane_common.ps1')

# A single token such as `-Steps stage,zip` arrives as one string when the
# script is started through `pwsh -File`, which silently ran no steps at all
# and still reported PASS. Split it, and refuse a name that is not a step.
$Steps = @($Steps | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$known = @('tests', 'flutter-static', 'probe', 'build', 'stage', 'journey', 'zip', 'installer')
$unknown = @($Steps | Where-Object { $known -notcontains $_ })
if ($Steps.Count -eq 0 -or $unknown.Count -gt 0) {
  throw "unknown lane step(s): $($unknown -join ', '); expected some of $($known -join ', ')"
}

# The hosted job puts the pinned FFmpeg bin directory on PATH, so media-probe
# tests find ffprobe.exe the same way they do in CI.
if ($env:FFMPEG_INSTALL_PREFIX) {
  $ffmpegBin = Join-Path $env:FFMPEG_INSTALL_PREFIX 'bin'
  if (Test-Path $ffmpegBin) { $env:PATH = "$ffmpegBin;$env:PATH" }
}

# ffmpeg-sys prefers FFMPEG_DIR and only falls back to pkg-config, which the
# hosted job does not install on Windows. The hook does not always inherit an
# exported value, so pin it where cargo always reads it, exactly as CI does.
if (-not $env:FFMPEG_DIR -and $env:FFMPEG_INSTALL_PREFIX) {
  $env:FFMPEG_DIR = $env:FFMPEG_INSTALL_PREFIX
}
if ($env:FFMPEG_INSTALL_PREFIX) {
  & (Join-Path $PSScriptRoot 'configure_windows_cargo_for_ffmpeg.ps1') -Prefix $env:FFMPEG_INSTALL_PREFIX -RepoRoot $RepoRoot | Out-Null
}

# bindgen opens libclang from LIBCLANG_PATH, and libclang in turn loads the other
# clang64 DLLs from its own directory. The hosted job gets that directory on PATH
# from the msys2 action, so the real host has to add it explicitly or every Rust
# build that runs bindgen fails with "LoadLibraryExW failed".
if ($env:LIBCLANG_PATH -and (Test-Path $env:LIBCLANG_PATH)) {
  $env:PATH = "$($env:LIBCLANG_PATH);$env:PATH"
}

Set-Location $RepoRoot

if ([string]::IsNullOrWhiteSpace($Archive)) {
  $Archive = Join-Path $RepoRoot "apps/or_app/build/windows/or-windows-x64-$Mode.zip"
}

function Invoke-Step([string]$Name, [scriptblock]$Body) {
  Write-Output "=== STEP $Name $(Get-Date -Format o)"
  & $Body
  if ($LASTEXITCODE -ne 0) { throw "step failed: $Name (exit $LASTEXITCODE)" }
  Write-Output "=== OK $Name"
}

if ($Steps -contains 'tests') {
  $cargoTests = @(
    @{ Name = 'or_core project storage'; Args = @('test', '-p', 'or_core', '--test', 'project_storage') },
    @{ Name = 'or_core project recovery'; Args = @('test', '-p', 'or_core', '--test', 'project_recovery') },
    @{ Name = 'or_core persistent cache'; Args = @('test', '-p', 'or_core', 'cache::tests') },
    @{ Name = 'or_core media artifacts'; Args = @('test', '-p', 'or_core', 'media_artifacts::tests') },
    @{ Name = 'or_ipc local transport'; Args = @('test', '-p', 'or_ipc', '--test', 'local_transport') },
    @{ Name = 'or_ipc live host'; Args = @('test', '-p', 'or_ipc', '--test', 'live_host') },
    @{ Name = 'or_cli semantic cli'; Args = @('test', '-p', 'or_cli', '--test', 'semantic_cli') },
    @{ Name = 'or_ipc endpoint access control'; Args = @('test', '-p', 'or_ipc', '--lib') }
  )
  foreach ($test in $cargoTests) {
    Invoke-Step "cargo $($test.Name)" { cargo @($test.Args) }
  }
}

if ($Steps -contains 'flutter-static') {
  Push-Location (Join-Path $RepoRoot 'apps/or_app')
  try {
    Invoke-Step 'flutter pub get' { flutter pub get }
    Invoke-Step 'flutter analyze' { flutter analyze }
    Invoke-Step 'flutter test' { flutter test }
  }
  finally {
    Pop-Location
  }
}

$configuration = if ($Mode -eq 'release') { 'Release' } else { 'Debug' }
$bundle = Join-Path $RepoRoot "apps/or_app/build/windows/x64/runner/$configuration"

if ($Steps -contains 'build') {
  Push-Location (Join-Path $RepoRoot 'apps/or_app')
  try {
    Invoke-Step "flutter build windows $Mode" { flutter build windows "--$Mode" }
  }
  finally {
    Pop-Location
  }
}

if ($Steps -contains 'probe') {
  Invoke-Step 'production media probe' {
    cargo build --locked --release --manifest-path (Join-Path $RepoRoot 'tools/ffmpeg-link-probe/Cargo.toml')
  }
}

if ($Steps -contains 'stage') {
  # The packaged runtime is copied from `target/release`, so a stale build would
  # ship a CLI that reports the previous version. Building them here keeps a
  # local `stage,installer` run as honest as the hosted one.
  Invoke-Step 'build the packaged CLI and provider' {
    cargo build --locked --release -p or_cli -p or_whisper_provider
  }
  # The windows bundle serves the same Flutter web editor as the window: Web
  # Remote reads `data/web` beside the executable (the same placement the Linux
  # and macOS packages stage), and `check_app_bundle.py --platform windows`
  # requires `data/web/index.html` and `data/web/main.dart.js`. Without this
  # step a Windows package had no browser editor at all. `flutter build windows`
  # rewrites the bundle, so the web build is staged after it and before the
  # installer.
  Invoke-Step 'build and stage the web editor beside the Windows app' {
    # `flutter build web` is a ~95 s fixed cost on this host; reuse the last web
    # build when the app's web inputs (lib/, web/, pubspec) are unchanged and
    # its output is still on disk (a source-hash marker, the Linux lane's idea).
    $appDir = Join-Path $RepoRoot 'apps/or_app'
    $webOut = Join-Path $appDir 'build/web'
    $webMarker = Join-Path $appDir '.dart_tool/or_web_inputs'
    $inputFiles = @()
    $inputFiles += (Join-Path $appDir 'pubspec.yaml')
    foreach ($sub in @('lib', 'web')) {
      $dir = Join-Path $appDir $sub
      if (Test-Path $dir) {
        $inputFiles += @(Get-ChildItem -Path $dir -Recurse -File -ErrorAction SilentlyContinue |
          Where-Object { $_.Extension -in @('.dart', '.html', '.json', '.css', '.png', '.svg') } |
          ForEach-Object { $_.FullName })
      }
    }
    $hasher = [System.Security.Cryptography.SHA256]::Create()
    $stream = New-Object System.IO.MemoryStream
    foreach ($file in ($inputFiles | Sort-Object)) {
      $bytes = [System.IO.File]::ReadAllBytes($file)
      $stream.Write($bytes, 0, $bytes.Length)
    }
    $webHash = [System.BitConverter]::ToString($hasher.ComputeHash($stream.ToArray())).Replace('-', '').ToLowerInvariant()
    $stream.Dispose()
    $previous = if (Test-Path $webMarker) { (Get-Content $webMarker -Raw).Trim() } else { '' }
    if ((Test-Path (Join-Path $webOut 'main.dart.js')) -and ($webHash -eq $previous)) {
      Write-Output 'web editor inputs unchanged: reusing apps/or_app/build/web'
    } else {
      Push-Location $appDir
      try {
        & flutter --no-version-check build web --release --no-pub --no-web-resources-cdn
        if ($LASTEXITCODE -ne 0) { throw 'flutter build web failed' }
      }
      finally {
        Pop-Location
      }
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $webMarker) | Out-Null
      Set-Content -Path $webMarker -Value $webHash -NoNewline
    }
    $webSource = Join-Path $RepoRoot 'apps/or_app/build/web'
    foreach ($required in @((Join-Path $webSource 'index.html'), (Join-Path $webSource 'main.dart.js'))) {
      if (-not (Test-Path $required -PathType Leaf)) { throw "the web build is missing $required" }
    }
    $webDestination = Join-Path $bundle 'data/web'
    if (Test-Path $webDestination) { Remove-Item -Recurse -Force $webDestination }
    New-Item -ItemType Directory -Force -Path $webDestination | Out-Null
    Copy-Item -Path (Join-Path $webSource '*') -Destination $webDestination -Recurse -Force
    if (-not (Test-Path (Join-Path $webDestination 'main.dart.js') -PathType Leaf)) {
      throw 'main.dart.js did not arrive in data/web'
    }
    Write-Output "WINDOWS_WEB_EDITOR=$webDestination"
  }
  Invoke-Step 'stage packaged runtime' {
    & (Join-Path $PSScriptRoot 'stage_windows_bundle.ps1') -Bundle $bundle -Mode $Mode -RepoRoot $RepoRoot
  }
}

if ($Steps -contains 'journey') {
  # `flutter test -d windows` runs the Debug build, so the journey has to use the
  # Debug bundle even when the lane packages a release build: the app resolves
  # its FFmpeg helpers beside its own executable, and a helper staged only into
  # Release leaves the thumbnail job with nothing to spawn.
  $journeyBundle = Join-Path $RepoRoot 'apps/or_app/build/windows/x64/runner/Debug'
  Push-Location (Join-Path $RepoRoot 'apps/or_app')
  try {
    Invoke-Step 'flutter build windows debug' { flutter build windows --debug }
  }
  finally {
    Pop-Location
  }
  Invoke-Step 'stage journey runtime' {
    & (Join-Path $PSScriptRoot 'stage_windows_bundle.ps1') -Bundle $journeyBundle -Mode debug -RepoRoot $RepoRoot
  }
  $env:OR_PACKAGED_HELPERS_DIRECTORY = $journeyBundle
  $env:OR_PACKAGED_BRIDGE_DIRECTORY = $journeyBundle
  if (-not $env:FFMPEG_DIR -and $env:FFMPEG_INSTALL_PREFIX) {
    $env:FFMPEG_DIR = $env:FFMPEG_INSTALL_PREFIX
  }
  Invoke-Step 'packaged product journey' { python (Join-Path $RepoRoot 'scripts/run_packaged_desktop_journey.py') }
}

if ($Steps -contains 'installer') {
  $versionLine = Get-Content (Join-Path $RepoRoot 'apps/or_app/pubspec.yaml') |
    Where-Object { $_ -match '^version:' } | Select-Object -First 1
  $version = (($versionLine -split '\s+')[1] -split '\+')[0]
  $candidates = @()
  $command = Get-Command iscc.exe -ErrorAction SilentlyContinue
  if ($command) { $candidates += $command.Source }
  foreach ($root in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
    if ($root) { $candidates += (Join-Path $root 'Inno Setup 6\ISCC.exe') }
  }
  # winget installs Inno Setup per user, where neither Program Files path sees it.
  if ($env:LOCALAPPDATA) {
    $candidates += (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
  }
  $iscc = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
  if (-not $iscc) {
    throw "Inno Setup 6 is not installed; install it with 'choco install innosetup -y' or set ISCC."
  }
  $installerOut = Join-Path $RepoRoot 'apps/or_app/build/windows'
  New-Item -ItemType Directory -Force -Path $installerOut | Out-Null
  $setup = Join-Path $installerOut "Opencut-Reinforced-$version-windows-x64-setup.exe"
  # LZMA2 over the ~64 MB payload is a ~200 s fixed cost; skip ISCC when the
  # staged bundle tree, the .iss and the version are unchanged since the last
  # installer (the output bytes would be identical). The marker hashes every
  # payload file + the installer script.
  $installerMarker = Join-Path $installerOut '.or_installer_inputs'
  $issPath = Join-Path $RepoRoot 'scripts/windows_installer.iss'
  # `or.exe` is excluded from the byte hash: every cargo relink changes its PE
  # TimeDateStamp and CodeView RSDS GUID, so its bytes never match (only it
  # differed between two identical stage runs). Its identity is included by
  # value instead (`or version --json`, which carries the build commit).
  $hashFiles = @($issPath)
  $hashFiles += @(Get-ChildItem -Path $Bundle -Recurse -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -ne 'or.exe' } | ForEach-Object { $_.FullName })
  $insHasher = [System.Security.Cryptography.SHA256]::Create()
  $insStream = New-Object System.IO.MemoryStream
  $verBytes = [System.Text.Encoding]::UTF8.GetBytes($version)
  $insStream.Write($verBytes, 0, $verBytes.Length)
  foreach ($file in ($hashFiles | Sort-Object)) {
    $bytes = [System.IO.File]::ReadAllBytes($file)
    # MSVC also stamps a fresh TimeDateStamp into every PE link (bytes at
    # e_lfanew+8); zero it for the hash input so an unchanged rebuild of a DLL
    # does not change the hash.
    if ($bytes.Length -gt 0x40 -and ($bytes[0] -eq 0x4D) -and ($bytes[1] -eq 0x5A)) {
      $peOffset = [System.BitConverter]::ToInt32($bytes, 0x3C)
      if ($peOffset -gt 0 -and ($peOffset + 12) -lt $bytes.Length -and
          ($bytes[$peOffset] -eq 0x50) -and ($bytes[$peOffset + 1] -eq 0x45)) {
        for ($i = 0; $i -lt 4; $i++) { $bytes[$peOffset + 8 + $i] = 0 }
      }
    }
    $insStream.Write($bytes, 0, $bytes.Length)
  }
  $bundleCli = Join-Path $Bundle 'or.exe'
  if (Test-Path $bundleCli -PathType Leaf) {
    $cliIdentity = (& $bundleCli version --json 2>$null | Out-String)
    if ($LASTEXITCODE -eq 0 -and $cliIdentity.Trim().Length -gt 0) {
      $identityBytes = [System.Text.Encoding]::UTF8.GetBytes($cliIdentity)
      $insStream.Write($identityBytes, 0, $identityBytes.Length)
    }
  }
  # `or version --json` carries no build commit, so the identity above does not
  # move when or_cli/shared code changes at the same version: a stale setup.exe
  # would ship the previous or.exe. Include the checkout's commit (a release
  # builds from a clean commit; a dirty tree falls back to the file hash) and a
  # hash of or.exe with the PE timestamp zeroed so an identical rebuild still
  # reuses the installer while any real code change rebuilds it.
  $headCommit = ''
  try { $headCommit = (& git -C $RepoRoot rev-parse HEAD 2>$null | Out-String).Trim() } catch { $headCommit = '' }
  $dirty = ''
  try { $dirty = (& git -C $RepoRoot status --porcelain 2>$null | Out-String).Trim() } catch { $dirty = '' }
  $cliBytes = [System.Text.Encoding]::UTF8.GetBytes("commit=$headCommit;dirty=$dirty")
  $insStream.Write($cliBytes, 0, $cliBytes.Length)
  $orExePath = Join-Path $Bundle 'or.exe'
  if (Test-Path $orExePath -PathType Leaf) {
    $orBytes = [System.IO.File]::ReadAllBytes($orExePath)
    if ($orBytes.Length -gt 0x40 -and ($orBytes[0] -eq 0x4D) -and ($orBytes[1] -eq 0x5A)) {
      $peOff = [System.BitConverter]::ToInt32($orBytes, 0x3C)
      if ($peOff -gt 0 -and ($peOff + 12) -lt $orBytes.Length -and $orBytes[$peOff] -eq 0x50 -and $orBytes[$peOff + 1] -eq 0x45) {
        for ($i = 0; $i -lt 4; $i++) { $orBytes[$peOff + 8 + $i] = 0 }
      }
    }
    $orHasher = [System.Security.Cryptography.SHA256]::Create()
    $orDigest = [System.BitConverter]::ToString($orHasher.ComputeHash($orBytes)).Replace('-', '').ToLowerInvariant()
    $orDigestBytes = [System.Text.Encoding]::UTF8.GetBytes("or.exe=$orDigest")
    $insStream.Write($orDigestBytes, 0, $orDigestBytes.Length)
  }
  $installerHash = [System.BitConverter]::ToString($insHasher.ComputeHash($insStream.ToArray())).Replace('-', '').ToLowerInvariant()
  $insStream.Dispose()
  $insPrevious = if (Test-Path $installerMarker) { (Get-Content $installerMarker -Raw).Trim() } else { '' }
  if ((Test-Path $setup) -and ($installerHash -eq $insPrevious)) {
    Write-Output 'installer inputs unchanged: reusing the built setup.exe'
  } else {
    & $iscc "/DAppVersion=$version" "/DSourceDir=$Bundle" "/DOutputDir=$installerOut" "/DOutputBaseFilename=$([System.IO.Path]::GetFileNameWithoutExtension($setup))" $issPath
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed with exit code $LASTEXITCODE" }
    Set-Content -Path $installerMarker -Value $installerHash -NoNewline
  }
  if (-not (Test-Path $setup)) { throw "Inno Setup did not produce $setup" }
  Write-Output "WINDOWS_INSTALLER=$setup"
  Write-Output 'STEP_DONE=installer'
}

if ($Steps -contains 'zip') {
  Invoke-Step 'desktop ZIP install, replacement and removal' {
    python (Join-Path $RepoRoot 'scripts/test_desktop_archive_install.py') $bundle --archive $Archive
  }
}

Write-Output 'WINDOWS_LANE=PASS'
