param([string]$OutputDirectory = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'build\fastcopy' }
$source = Join-Path $root 'third_party\fastcopy-source'
if (-not (Test-Path -LiteralPath (Join-Path $source 'src\fastcopy.cpp'))) {
  throw 'Pinned upstream source is missing. Restore third_party/fastcopy-source from fastcopy-upstream.zip.'
}
$toolchain = Join-Path (Split-Path -Parent $root) 'CAM-Toolchains\VSBuildTools'
$cmake = if ($env:CMAKE_EXE) { $env:CMAKE_EXE } else {
  $candidate = Join-Path $toolchain 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
  if (Test-Path -LiteralPath $candidate) { $candidate } else {
    $command = Get-Command cmake -ErrorAction SilentlyContinue
    if ($command) { $command.Source }
  }
}
if (-not $cmake) { throw 'CMake is missing. Set CMAKE_EXE or add cmake to PATH.' }
$arguments = @('-S', (Join-Path $root 'native\fastcopy'), '-B', $OutputDirectory,
  '-G', 'Visual Studio 17 2022', '-A', 'x64')
if (Test-Path -LiteralPath $toolchain) { $arguments += "-DCMAKE_GENERATOR_INSTANCE=$toolchain" }
& $cmake @arguments | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'Native configure failed.' }
& $cmake --build $OutputDirectory --config Release --parallel 8 | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'Native build failed.' }
Join-Path $OutputDirectory 'Release\cam_fastcopy_worker.exe'
