param(
  [ValidateSet('doctor', 'get', 'analyze', 'test', 'run', 'build', 'verify')]
  [string]$Task = 'run'
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$sdkCandidates = @()
if ($env:FLUTTER_SDK) { $sdkCandidates += Join-Path $env:FLUTTER_SDK 'bin\flutter.bat' }
$sdkCandidates += Join-Path (Split-Path -Parent $projectRoot) 'CAM-Toolchains\flutter\bin\flutter.bat'
$fromPath = Get-Command flutter -ErrorAction SilentlyContinue
if ($fromPath) { $sdkCandidates += $fromPath.Source }
$flutterCommand = $sdkCandidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $flutterCommand) {
  throw 'Flutter SDK not found. Set FLUTTER_SDK or add flutter to PATH.'
}
$toolchains = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $flutterCommand))
$env:PUB_CACHE = Join-Path $toolchains 'pub-cache'
$env:FLUTTER_SUPPRESS_ANALYTICS = 'true'
$env:CI = 'true'
Push-Location -LiteralPath $projectRoot
try {
  switch ($Task) {
    'doctor' { & $flutterCommand doctor -v }
    'get' { & $flutterCommand pub get }
    'analyze' { & $flutterCommand analyze }
    'test' { & $flutterCommand test test --reporter expanded }
    'run' { & $flutterCommand run -d windows }
    'verify' { & $flutterCommand test integration_test/desktop_test.dart -d windows --reporter expanded }
    'build' { & $flutterCommand build windows --release }
  }
  if ($LASTEXITCODE -ne 0) { throw "Flutter $Task failed with exit code $LASTEXITCODE." }
} finally {
  Pop-Location
}
