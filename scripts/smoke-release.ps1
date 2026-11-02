param(
  [string]$Executable,
  [string]$Output,
  [ValidateSet('system', 'light', 'dark')]
  [string]$ThemeMode = 'system'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Executable) { $Executable = Join-Path $root 'release\CAM-2.2.0-win64\guizhen_cam.exe' }
if (-not $Output) { $Output = Join-Path $root 'verification\appearance-20261102\release-smoke.json' }
$previous = $env:CAM_FLUTTER_DATA
$env:CAM_FLUTTER_DATA = Join-Path ([IO.Path]::GetTempPath()) ('cam-release-smoke-' + [guid]::NewGuid().ToString('N'))
$result = [ordered]@{
  passed = $false
  executable = $Executable
  config = $env:CAM_FLUTTER_DATA
  timestamp = (Get-Date -Format o)
  themeMode = $ThemeMode
}
try {
  New-Item -ItemType Directory -Path $env:CAM_FLUTTER_DATA -Force | Out-Null
  @{ themeMode = $ThemeMode; sound = $false } |
    ConvertTo-Json | Set-Content -LiteralPath (Join-Path $env:CAM_FLUTTER_DATA 'settings.json') -Encoding UTF8
  $process = Start-Process -FilePath $Executable -WorkingDirectory (Split-Path $Executable -Parent) -WindowStyle Hidden -PassThru
  Start-Sleep -Seconds 4
  $process.Refresh()
  if ($process.HasExited) { throw "CAM exited before the close request: $($process.ExitCode)" }
  $result.title = $process.MainWindowTitle
  if ($result.title -ne 'CAM') { throw "Unexpected window title: $($result.title)" }
  if (-not $process.CloseMainWindow()) { throw 'Native close request failed' }
  if (-not $process.WaitForExit(10000)) { throw 'CAM did not exit within 10 seconds' }
  $result.exitCode = $process.ExitCode
  if ($result.exitCode -ne 0) { throw "Abnormal exit code: $($result.exitCode)" }
  $settings = Get-Content -LiteralPath (Join-Path $env:CAM_FLUTTER_DATA 'settings.json') -Raw | ConvertFrom-Json
  if ($settings.themeMode -ne $ThemeMode) { throw 'Appearance preference was not preserved' }
  $result.preferencePreserved = $true
  $result.passed = $true
} catch {
  $result.error = $_.Exception.Message
  throw
} finally {
  $env:CAM_FLUTTER_DATA = $previous
  New-Item -ItemType Directory -Path (Split-Path $Output -Parent) -Force | Out-Null
  $result | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath $Output
  $result | ConvertTo-Json | Write-Output
}
