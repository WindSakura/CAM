param(
  [switch]$Release
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$toolchains = if ($env:CAM_TOOLCHAINS) { $env:CAM_TOOLCHAINS } else { 'D:\Code\CAM-Toolchains' }

$gradleTask = if ($Release) { 'wasmJsBrowserDistribution' } else { 'wasmJsBrowserDevelopmentWebpack' }
$gradleBat = Get-ChildItem "$env:USERPROFILE\.gradle\wrapper\dists\gradle-9.6.1-bin" -Recurse -Filter "gradle.bat" -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
if (-not $gradleBat) { $gradleBat = Join-Path (Split-Path -Parent $root) 'gradlew.bat' }

& $gradleBat -p $root $gradleTask --no-daemon --console=plain
if ($LASTEXITCODE -ne 0) { throw "WasmJs build failed ($gradleTask)." }

$dist = Join-Path $root 'dist-dev'
if (Test-Path $dist) { Remove-Item "$dist\*" -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
if ($Release) {
  Copy-Item (Join-Path $root 'build\dist\wasmJs\productionExecutable\*') $dist -Recurse -Force
} else {
  Copy-Item (Join-Path $root 'build\processedResources\wasmJs\main\*') $dist -Recurse -Force
  Copy-Item (Join-Path $root 'build\kotlin-webpack\wasmJs\developmentExecutable\*') $dist -Force
}

$vsDevCmd = Join-Path $toolchains 'VSBuildTools\Common7\Tools\VsDevCmd.bat'
$rustHome = Join-Path $toolchains 'rust'
$cargoArgs = if ($Release) { 'build --release --features tauri/custom-protocol' } else { 'build --features tauri/custom-protocol' }

cmd /c "call `"$vsDevCmd`" -arch=amd64 -host_arch=amd64 >nul && set RUSTUP_HOME=$rustHome\rustup&& set CARGO_HOME=$rustHome\cargo&& set PATH=$rustHome\cargo\bin;%PATH%&& cd /d `"$root\src-tauri`" && cargo $cargoArgs"
if ($LASTEXITCODE -ne 0) { throw 'Tauri Rust build failed.' }
Write-Output 'CAM Tauri v2 + COUI Windows build succeeded.'
