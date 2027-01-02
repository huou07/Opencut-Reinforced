# Stage the packaged Windows runtime beside the built application.
#
# The hosted Windows job and a real Windows host both run this script, so a
# packaged build is assembled exactly one way: the Rust bridge DLL, the FFmpeg
# shared libraries, ffmpeg.exe/ffprobe.exe and the production media probe all
# land beside the app, and each is proven to load from those files alone.
[CmdletBinding()]
param(
  [string]$Bundle = '',
  [ValidateSet('debug', 'release')][string]$Mode = 'debug',
  [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
  [string]$FfmpegPrefix = $env:FFMPEG_INSTALL_PREFIX
)

$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($Bundle)) {
  $configuration = if ($Mode -eq 'release') { 'Release' } else { 'Debug' }
  $Bundle = Join-Path $RepoRoot "apps/or_app/build/windows/x64/runner/$configuration"
}
if (-not (Test-Path $Bundle -PathType Container)) {
  throw "Windows app bundle directory not found: $Bundle"
}
if ([string]::IsNullOrWhiteSpace($FfmpegPrefix)) {
  throw 'FFMPEG_INSTALL_PREFIX is not set; run scripts/build_windows_ffmpeg.sh first'
}

# A checkout can hold a Debug and a Release bridge DLL. The runtime has to land in
# the bundle the installer packages, so that bundle's bridge wins; the recursive
# search stays for a hosted job that stages into a separate directory.
$bridge = @(Get-ChildItem -Path $Bundle -Filter '*or_app_bridge*.dll' -Recurse -ErrorAction SilentlyContinue) | Select-Object -First 1
if ($null -eq $bridge) {
  $bridge = @(Get-ChildItem -Path (Join-Path $RepoRoot 'apps/or_app/build/windows') -Filter '*or_app_bridge*.dll' -Recurse) | Select-Object -First 1
}
if ($null -eq $bridge) { throw 'Packaged or_app_bridge DLL not found' }
$runtimeDir = $bridge.Directory.FullName
if ($env:GITHUB_ENV) {
  Add-Content -Path $env:GITHUB_ENV -Value "OR_PACKAGED_BRIDGE_DIRECTORY=$runtimeDir"
} else {
  $env:OR_PACKAGED_BRIDGE_DIRECTORY = $runtimeDir
}

# A caller may redirect Cargo's output (the local lane reuses one target
# directory), so look in the redirected release folder before the default one.
$probeCandidates = @(
  (Join-Path $RepoRoot 'tools/ffmpeg-link-probe/target/release/ffmpeg-link-probe.exe')
)
if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
  $probeCandidates += (Join-Path $env:CARGO_TARGET_DIR 'release/ffmpeg-link-probe.exe')
}
$probeSource = $probeCandidates | Where-Object { Test-Path $_ -PathType Leaf } | Select-Object -First 1
if ($null -eq $probeSource) { throw 'Production or_media FFmpeg probe was not built' }
Copy-Item -Path $probeSource -Destination (Join-Path $runtimeDir 'ffmpeg-link-probe.exe') -Force

$destinations = @($runtimeDir)
if ($Bundle -ne $runtimeDir) { $destinations += $Bundle }
foreach ($pattern in @('avcodec*.dll', 'avformat*.dll', 'avutil*.dll', 'swresample*.dll', 'swscale*.dll', 'avfilter*.dll')) {
  $libraries = Get-ChildItem -Path (Join-Path $FfmpegPrefix 'bin') -Filter $pattern -File
  if ($libraries.Count -eq 0) { throw "FFmpeg runtime library missing: $pattern" }
  foreach ($destination in $destinations) {
    Copy-Item -Path $libraries.FullName -Destination $destination -Force
  }
}

# 9B1 packaged media helpers live beside the app binary; zlib is statically
# linked into these helper executables.
foreach ($helper in @('ffmpeg.exe', 'ffprobe.exe')) {
  $source = Join-Path (Join-Path $FfmpegPrefix 'bin') $helper
  if (-not (Test-Path $source -PathType Leaf)) { throw "FFmpeg helper missing: $helper" }
  Copy-Item -Path $source -Destination $Bundle -Force
}

# Speech runtime and the `or` CLI come from the shared stager, so the Windows
# package carries the same helpers as macOS and Linux.
$stager = Join-Path $RepoRoot 'scripts/stage_desktop_runtime.py'
# An App Execution Alias named python3.exe can sit first on PATH and only
# opens the Store. Pick the first candidate that actually starts Python: the
# stager is mandatory, so a stub must not be mistaken for an interpreter.
$python = $null
$pythonArgs = @()
if ($env:OR_PYTHON -and (Test-Path $env:OR_PYTHON -PathType Leaf)) {
  # An explicit interpreter always wins: a machine whose PATH is dominated by
  # Store aliases can name the real one without editing the machine.
  $python = [pscustomobject]@{ Source = (Resolve-Path $env:OR_PYTHON).Path }
}
# A Store alias named python3.exe or python.exe can sit first on PATH and only
# opens the Store. It reports failure through a native stderr record, and this
# script runs with ErrorActionPreference = Stop, so ask each candidate with the
# preference relaxed and trust the exit code. The py launcher is tried last
# because its real interpreter is the one that actually ships Python.
$candidates = @(
    @{ Name = 'python3'; Args = @() },
    @{ Name = 'python'; Args = @() },
    @{ Name = 'py'; Args = @('-3') })
# A hosted runner may keep Python out of PATH (the tool cache installs it under
# a versioned folder), so the search also looks at the places a Windows machine
# actually keeps an interpreter before giving up.
$roots = @()
if ($env:RUNNER_TOOL_CACHE) { $roots += (Join-Path $env:RUNNER_TOOL_CACHE 'Python') }
if ($env:LOCALAPPDATA) { $roots += (Join-Path $env:LOCALAPPDATA 'Programs\Python') }
$roots += @('C:\Python313', 'C:\Python312', 'C:\Python311')
foreach ($root in $roots) {
  if (-not (Test-Path $root)) { continue }
  foreach ($found in @(Get-ChildItem -Path $root -Filter 'python.exe' -Recurse -File -ErrorAction SilentlyContinue)) {
    $candidates += @{ Name = $found.FullName; Args = @() }
  }
}
foreach ($candidate in $candidates) {
  $command = Get-Command $candidate.Name -ErrorAction SilentlyContinue
  if ($null -eq $command -or $null -ne $python) { continue }
  $previous = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  try {
    # `2>&1` can yield $null on success, and a comparison against $null is not
    # a boolean, so the output is flattened to a string before it is inspected.
    $probe = ((& $command.Source @($candidate.Args) -c "import sys" 2>&1) | Out-String)
    $ok = ($LASTEXITCODE -eq 0) -and
      (-not ($probe -match 'App execution alias')) -and
      (-not ($probe -match 'was not found'))
  }
  catch {
    $ok = $false
  }
  finally {
    $ErrorActionPreference = $previous
  }
  if ($ok) {
    $python = $command
    $pythonArgs = @($candidate.Args)
    break
  }
}
if ($null -eq $python) { throw 'Python 3 is required to stage the runtime; set OR_PYTHON to its executable (tried: ' + (($candidates | ForEach-Object { $_.Name }) -join ', ') + ')' }
$arch = if ($env:PROCESSOR_ARCHITECTURE -match 'ARM64') { 'arm64' } else { 'amd64' }
$required = ''
$download = @()
if ($env:OR_REQUIRE_RUNTIME -eq '1') {
  $required = 'whisper,provider,or'
  $download = @('--download-whisper')
}
# An empty --require loses its value when PowerShell unrolls the array, so the
# arguments are built explicitly instead of passed positionally.
$stagerArgs = @(
  '--os', 'windows',
  '--arch', $arch,
  '--runtime-dir', $runtimeDir,
  '--repo-root', $RepoRoot
)
# The stager defaults --require to "whisper,provider", so an unchecked local
# package has to say "nothing is required" explicitly; a bare --require with an
# empty value is dropped by PowerShell before the process starts.
$stagerArgs += @("--require=$required")
$stagerArgs += $download
& $python.Source @pythonArgs $stager @stagerArgs
if ($LASTEXITCODE -ne 0) { throw 'the shared runtime stager failed' }

# A staged engine that cannot start is a broken package, so prove it runs on
# the libraries that travel with it. Verification builds without the optional
# runtime skip this because there is nothing to run.
$stagedWhisper = Join-Path $runtimeDir 'whisper-cli.exe'
if (Test-Path $stagedWhisper -PathType Leaf) {
  & $stagedWhisper --help | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "the staged speech engine failed to start (exit $LASTEXITCODE)" }
  # A release package must not ship a CPU-only whisper: the Windows profile
  # names the Vulkan backend (GGML_VULKAN + GGML_BACKEND_DL), which loads
  # ggml-vulkan.dll at run time. Refuse the CPU archive before packaging (the
  # macOS DMG script asserts the Metal equivalent).
  if ($env:OR_REQUIRE_RUNTIME -eq '1') {
    $vulkan = Join-Path $runtimeDir 'ggml-vulkan.dll'
    if (-not (Test-Path $vulkan -PathType Leaf)) {
      throw "the staged whisper-cli.exe has no Vulkan backend (ggml-vulkan.dll missing); build it with scripts/build_windows_whisper_cli.sh (GGML_VULKAN=ON, GGML_BACKEND_DL=ON, GGML_CPU_ALL_VARIANTS=ON, GGML_NATIVE=OFF)"
    }
  }
}

# The packaged CLI carries a version the user can read: a stale
# `target/release/or` once produced a 0.1.16 installer whose `or version` said
# 0.1.15. Compare the staged binary with the workspace version before the
# package is written, so a mislabelled build cannot leave this machine.
$stagedCli = Join-Path $runtimeDir 'or.exe'
if (Test-Path $stagedCli -PathType Leaf) {
  $cargoToml = Get-Content (Join-Path $RepoRoot 'Cargo.toml') -Raw
  $versionMatch = [regex]::Match($cargoToml, '(?m)^version\s*=\s*"([^"]+)"')
  if (-not $versionMatch.Success) { throw 'Cargo.toml has no workspace version' }
  $expectedVersion = $versionMatch.Groups[1].Value
  $reportedVersion = ((& $stagedCli version) | Out-String).Trim()
  if (-not $reportedVersion.Contains($expectedVersion)) {
    throw "the staged or.exe reports '$reportedVersion' but the workspace version is $expectedVersion; rebuild it with cargo build --locked --release -p or_cli"
  }
}

$dumpbin = (Get-Command dumpbin.exe -ErrorAction Stop).Source
& $dumpbin /dependents (Join-Path $runtimeDir 'ffmpeg-link-probe.exe')

# ---- App-local import gate + VC++ runtime --------------------------------
# Every import of every staged PE must be either a Windows system DLL or a DLL
# that travels in the app folder. A clean Windows install has no Visual C++
# redistributable, so any VCRUNTIME140*.dll / MSVCP140*.dll imported by the
# Flutter runner, the Rust bridge or a plugin is copied from the Visual Studio
# redistributable folder into the bundle instead of being assumed installed.
function Get-PeDependents([string]$Path) {
  $lines = & $dumpbin /dependents $Path 2>$null
  $names = @()
  foreach ($line in $lines) {
    if ($line -match '^\s+([A-Za-z0-9_.+-]+\.dll)\s*$') {
      $name = $Matches[1]
      if ($name -ine 'Dump') { $names += $name }
    }
  }
  return $names
}

$appDirs = @($Bundle, $runtimeDir) | Select-Object -Unique
$known = @{}
foreach ($dir in $appDirs) {
  Get-ChildItem -Path $dir -Filter '*.dll' -File -ErrorAction SilentlyContinue | ForEach-Object { $known[$_.Name.ToLowerInvariant()] = $_.FullName }
}
function Find-BundledDll([string]$Name) {
  $key = $Name.ToLowerInvariant()
  if ($known.ContainsKey($key)) { return $known[$key] }
  return $null
}
$system32 = Join-Path $env:SystemRoot 'System32'
function Test-SystemDll([string]$Name) {
  $lower = $Name.ToLowerInvariant()
  if ($lower -like 'api-ms-win-*' -or $lower -like 'ext-ms-win-*') { return $true }
  return (Test-Path (Join-Path $system32 $Name)) -or (Test-Path (Join-Path $env:SystemRoot $Name))
}

# Visual Studio redistributable folder for the x64 CRT. vswhere gives the VS
# install path; the redist sits under VC\Redist\MSVC\<ver>\x64\Microsoft.VC*.CRT.
$crtCandidates = @()
if ($env:VCToolsRedistDir) { $crtCandidates += $env:VCToolsRedistDir }
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path $vswhere) {
  $vsPath = & $vswhere -all -products * -property installationPath | Select-Object -First 1
  if ($vsPath) { $crtCandidates += (Join-Path $vsPath 'VC\Redist\MSVC') }
}
function Find-CrtDll([string]$Name) {
  foreach ($base in $crtCandidates) {
    if (-not (Test-Path $base)) { continue }
    $hits = @(Get-ChildItem -Path $base -Recurse -Filter $Name -File -ErrorAction SilentlyContinue | Where-Object { $_.FullName -match '\\x64\\' -and $_.FullName -match 'Microsoft\.VC[0-9]+\.CRT' })
    if ($hits.Count -gt 0) { return $hits[0].FullName }
  }
  return $null
}

function Get-AppPeFiles([string]$Dir) {
  $files = @()
  $files += Get-ChildItem -Path $Dir -Filter '*.exe' -File -ErrorAction SilentlyContinue
  $files += Get-ChildItem -Path $Dir -Filter '*.dll' -File -ErrorAction SilentlyContinue
  return $files | Where-Object { $_.Name -notmatch '^unins\d+\.exe$' -and $_.Name -ne 'ffmpeg-link-probe.exe' }
}
$importQueue = New-Object System.Collections.Queue
foreach ($dir in $appDirs) {
  Get-AppPeFiles $dir | ForEach-Object { $importQueue.Enqueue($_.FullName) }
}
$checked = @{}
$copiedCrt = @{}
while ($importQueue.Count -gt 0) {
  $pe = $importQueue.Dequeue()
  if ($checked.ContainsKey($pe)) { continue }
  $checked[$pe] = $true
  if (-not (Test-Path $pe)) { continue }
  foreach ($dep in (Get-PeDependents $pe)) {
    if (Find-BundledDll $dep) { continue }
    # A DLL the Visual C++ redistributable provides is ALWAYS copied app-local,
    # even on this builder where System32 happens to have one: a clean Windows
    # install has no VC++ redistributable, and an app-local copy wins the DLL
    # search order when both exist.
    $source = Find-CrtDll $dep
    if ($null -ne $source) {
      foreach ($dir in $appDirs) {
        Copy-Item -Path $source -Destination (Join-Path $dir $dep) -Force
        $known[$dep.ToLowerInvariant()] = (Join-Path $dir $dep)
      }
      $copiedCrt[$dep.ToLowerInvariant()] = $source
      $importQueue.Enqueue($source)
      continue
    }
    if (Test-SystemDll $dep) { continue }
    throw "staged PE $pe imports $dep which is neither a Windows system DLL nor in the app folder, and no VC++ redistributable copy was found"
  }
}
if ($copiedCrt.Count -gt 0) {
  Write-Output ("APP_LOCAL_VC_RUNTIME=" + (($copiedCrt.Keys | Sort-Object) -join ','))
}
foreach ($dir in $appDirs) {
  foreach ($file in (Get-AppPeFiles $dir)) {
    foreach ($dep in (Get-PeDependents $file.FullName)) {
      if (-not (Find-BundledDll $dep) -and -not (Test-SystemDll $dep)) {
        throw "app-local import gate: $($file.Name) imports $dep which neither ships in the app folder nor is a Windows system DLL"
      }
    }
  }
}

$originalPath = $env:PATH
try {
  $env:PATH = "$runtimeDir;$Bundle;$env:SystemRoot\System32;$env:SystemRoot"
  $bridgeHandle = [System.Runtime.InteropServices.NativeLibrary]::Load($bridge.FullName)
  [System.Runtime.InteropServices.NativeLibrary]::Free($bridgeHandle)
  & (Join-Path $runtimeDir 'ffmpeg-link-probe.exe')
  if ($LASTEXITCODE -ne 0) { throw 'the production media probe failed against the staged runtime' }

  # The staged helpers must run on bundled libraries alone.
  $env:PATH = "$Bundle;$env:SystemRoot\System32;$env:SystemRoot"
  & (Join-Path $Bundle 'ffprobe.exe') -hide_banner -version
  if ($LASTEXITCODE -ne 0) { throw 'staged ffprobe did not run on bundled libraries' }
  $encoders = & (Join-Path $Bundle 'ffmpeg.exe') -hide_banner -encoders
  if ($LASTEXITCODE -ne 0) { throw 'staged ffmpeg did not run on bundled libraries' }
  if (-not ($encoders | Select-String ' png ' -SimpleMatch)) { throw 'staged ffmpeg lacks the png encoder' }
  if (-not ($encoders | Select-String ' mpeg4 ' -SimpleMatch)) { throw 'staged ffmpeg lacks the mpeg4 encoder' }
}
finally {
  $env:PATH = $originalPath
}

# Third-party licence texts. The package ships LGPL FFmpeg shared libraries,
# ffmpeg.exe/ffprobe.exe (which statically link libvpx and Opus) and the
# whisper.cpp speech engine, so each licence travels with the binaries: shipping
# them without the texts is a licence violation, and the Debian package has
# staged the same layout for a while. `scripts/ffmpeg-notice.txt` is the same
# file `scripts/stage_codec_licences.sh` installs on Linux and macOS, so the two
# packagers cannot state the obligation differently. A missing input fails the
# build here rather than in a published archive.
function Find-LicenceFile {
  param([string[]]$Candidates, [string]$Name, [string[]]$FileNames)
  foreach ($candidate in $Candidates) {
    if ([string]::IsNullOrWhiteSpace($candidate)) { continue }
    foreach ($fileName in $FileNames) {
      $direct = Join-Path $candidate $fileName
      if (Test-Path $direct -PathType Leaf) { return $direct }
    }
    foreach ($fileName in $FileNames) {
      $found = @(Get-ChildItem -Path $candidate -Filter $fileName -Recurse -File -Depth 2 -ErrorAction SilentlyContinue) | Select-Object -First 1
      if ($null -ne $found) { return $found.FullName }
    }
  }
  throw "$Name licence text not found (looked for $($FileNames -join ', ') under: $(($Candidates | Where-Object { $_ }) -join ', '))"
}

$buildRoot = Split-Path -Parent $FfmpegPrefix
$ffmpegSources = @($env:FFMPEG_SOURCE_DIR, (Join-Path $buildRoot 'ffmpeg-8.1.3'))
if ($env:RUNNER_TEMP) { $ffmpegSources += @($env:RUNNER_TEMP, (Join-Path $env:RUNNER_TEMP 'ffmpeg-8.1.3')) }
$codecSources = @($env:CODEC_NOTICES_DIR, (Join-Path $buildRoot 'desktop-export-codecs'))
if ($env:RUNNER_TEMP) { $codecSources += @((Join-Path $env:RUNNER_TEMP 'desktop-export-codecs'), $env:RUNNER_TEMP) }

$licenceFiles = [ordered]@{
  'licenses/FFmpeg/COPYING.LGPLv2.1' = (Find-LicenceFile -Candidates $ffmpegSources -Name 'FFmpeg' -FileNames @('COPYING.LGPLv2.1', 'FFmpeg-COPYING.LGPLv2.1'))
  'licenses/Opus/COPYING' = (Find-LicenceFile -Candidates $codecSources -Name 'Opus' -FileNames @('OPUS-COPYING', 'COPYING'))
  'licenses/libvpx/LICENSE' = (Find-LicenceFile -Candidates $codecSources -Name 'libvpx' -FileNames @('LIBVPX-LICENSE', 'LICENSE'))
  'licenses/libvpx/PATENTS' = (Find-LicenceFile -Candidates $codecSources -Name 'libvpx' -FileNames @('LIBVPX-PATENTS', 'PATENTS'))
}
foreach ($entry in $licenceFiles.GetEnumerator()) {
  $destination = Join-Path $Bundle $entry.Key
  $directory = Split-Path -Parent $destination
  if (-not (Test-Path $directory)) { New-Item -ItemType Directory -Path $directory -Force | Out-Null }
  Copy-Item -Path $entry.Value -Destination $destination -Force
}
$noticeSource = Join-Path $RepoRoot 'scripts/ffmpeg-notice.txt'
if (-not (Test-Path $noticeSource -PathType Leaf)) { throw "the FFmpeg notice text is missing: $noticeSource" }
$ffmpegNoticeDir = Join-Path $Bundle 'licenses/FFmpeg'
if (-not (Test-Path $ffmpegNoticeDir)) { New-Item -ItemType Directory -Path $ffmpegNoticeDir -Force | Out-Null }
Copy-Item -Path $noticeSource -Destination (Join-Path $ffmpegNoticeDir 'FFmpeg-NOTICE.txt') -Force

$whisperNoticeDir = Join-Path $Bundle 'licenses/whisper.cpp'
if (-not (Test-Path $whisperNoticeDir)) { New-Item -ItemType Directory -Path $whisperNoticeDir -Force | Out-Null }
Set-Content -Path (Join-Path $whisperNoticeDir 'LICENSE') -Encoding utf8 -Value @'
MIT License

Copyright (c) 2023-2024 The ggml authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
'@
foreach ($required in @('licenses/FFmpeg/COPYING.LGPLv2.1', 'licenses/FFmpeg/FFmpeg-NOTICE.txt', 'licenses/Opus/COPYING', 'licenses/libvpx/LICENSE', 'licenses/libvpx/PATENTS', 'licenses/whisper.cpp/LICENSE')) {
  if (-not (Test-Path (Join-Path $Bundle $required) -PathType Leaf)) { throw "packaged licence tree is incomplete: $required" }
}

# Strip builder paths from every staged PE/string (the same contract the Linux
# and macOS packagers run through the same script): the builder HOME
# (`C:\Users\<name>`) plus the explicit builder trees this lane built in
# (`--tree`), which FFmpeg's `__FILE__` assertions and MSVC PDB paths record
# (`C:\orb\rel-build\ffmpeg-8.1.3\...`, `/c/orb/rel-build/...`). Runtime
# constants (`C:\Program Files`, `%LOCALAPPDATA%`, `C:\Windows`) never match.
$builderTrees = @()
$candidateTrees = @($FfmpegPrefix, $RepoRoot, $env:CARGO_TARGET_DIR, $env:OR_BUILD_ROOT, $env:RUNNER_TEMP)
# The FFmpeg install prefix sits beside its source tree (`<root>\ffmpeg-8.1.3-install`
# next to `<root>\ffmpeg-8.1.3`); FFmpeg's `__FILE__` assertions record the
# source path, so the whole build root has to be stripped, not only the prefix.
if (-not [string]::IsNullOrWhiteSpace($FfmpegPrefix)) {
  $parent = Split-Path -Parent ([System.IO.Path]::GetFullPath($FfmpegPrefix))
  if ($parent -and (Test-Path $parent)) { $candidateTrees += $parent }
}
foreach ($candidateTree in $candidateTrees) {
  if (-not [string]::IsNullOrWhiteSpace($candidateTree) -and (Test-Path $candidateTree)) {
    $builderTrees += [System.IO.Path]::GetFullPath($candidateTree).TrimEnd('\')
  }
}
$sanitizeArgs = @((Join-Path $RepoRoot 'scripts/sanitize_bundle_paths.py'), $Bundle)
if ($env:USERPROFILE) { $sanitizeArgs += [System.IO.Path]::GetFullPath($env:USERPROFILE) }
foreach ($tree in ($builderTrees | Select-Object -Unique)) {
  $sanitizeArgs += '--tree'
  $sanitizeArgs += $tree
}
& $python.Source @pythonArgs @sanitizeArgs
if ($LASTEXITCODE -ne 0) { throw 'the bundle path sanitiser failed' }
$verify = @'
import pathlib, sys
root = pathlib.Path(sys.argv[1])
needles = [sys.argv[2].encode(), sys.argv[2].encode("utf-16le")]
hits = []
for path in root.rglob("*"):
    if not path.is_file() or path.is_symlink():
        continue
    try:
        data = path.read_bytes()
    except OSError:
        continue
    if any(needle in data for needle in needles):
        hits.append(str(path))
print("builder-home files:", len(hits))
if hits:
    print("\n".join(hits[:10]))
    raise SystemExit(1)
'@
$verifyPath = Join-Path $env:TEMP 'or-verify-builder-home.py'
Set-Content -Path $verifyPath -Value $verify -Encoding utf8
& $python.Source @pythonArgs $verifyPath $Bundle $env:USERPROFILE
if ($LASTEXITCODE -ne 0) { throw 'builder home path still present after sanitising' }

# The probe exists to prove the staged runtime links and runs; it is a build
# diagnostic, not part of the shipped application. The Linux packager removes
# its copy for the same reason.
foreach ($probe in @((Join-Path $runtimeDir 'ffmpeg-link-probe.exe'), (Join-Path $Bundle 'ffmpeg-link-probe.exe'))) {
  if (Test-Path $probe -PathType Leaf) { Remove-Item -Path $probe -Force }
}

Write-Output "WINDOWS_BUNDLE=$Bundle"
Write-Output "OR_PACKAGED_BRIDGE_DIRECTORY=$runtimeDir"
Write-Output 'STEP_DONE=stage'
