param(
  [switch]$Release
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$toolchains = if ($env:CAM_TOOLCHAINS) { $env:CAM_TOOLCHAINS } else { 'D:\Code\CAM-Toolchains' }

$vsDevCmd = Join-Path $toolchains 'VSBuildTools\Common7\Tools\VsDevCmd.bat'
$rustHome = Join-Path $toolchains 'rust'
$bundleArgs = if ($Release) { '' } else { ' --debug --no-bundle' }

cmd /d /c "set `"RUSTUP_HOME=$rustHome\rustup`" && set `"CARGO_HOME=$rustHome\cargo`" && set `"PATH=$rustHome\cargo\bin;%PATH%`" && call `"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && cd /d `"$root`" && pnpm exec tauri build$bundleArgs"
if ($LASTEXITCODE -ne 0) { throw 'Tauri build failed.' }
