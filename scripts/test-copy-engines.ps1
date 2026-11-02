param([string]$ExternalFastCopy = '', [switch]$Network)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$env:CAM_FASTCOPY_WORKER = & (Join-Path $PSScriptRoot 'build-fastcopy.ps1')
if ($Network) { $env:CAM_TEST_SMB = '1' }
if ($ExternalFastCopy) {
  $env:CAM_TEST_EXTERNAL_FASTCOPY = (Resolve-Path -LiteralPath $ExternalFastCopy).Path
} else {
  Write-Host 'External mode tests require -ExternalFastCopy. Missing external tests are explicitly skipped.'
}
& (Join-Path $PSScriptRoot 'flutter.ps1') -Task test
