param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
if (-not $SkipBuild) {
  & (Join-Path $PSScriptRoot 'flutter.ps1') -Task build
}
$source = Join-Path $projectRoot 'build\windows\x64\runner\Release'
$release = Join-Path $projectRoot 'release'
$bundle = Join-Path $release 'CAM-2.2.0-win64'
if (-not (Test-Path -LiteralPath (Join-Path $source 'guizhen_cam.exe'))) {
  throw 'Release executable is missing. Build the application before packaging.'
}
New-Item -ItemType Directory -Path $bundle -Force | Out-Null
Get-ChildItem -LiteralPath $source | Copy-Item -Destination $bundle -Recurse -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'README.md') -Destination $bundle -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'THIRD-PARTY-NOTICES.md') -Destination $bundle -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'LICENSING.md') -Destination $bundle -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'CHANGELOG.md') -Destination $bundle -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'docs') -Destination $bundle -Recurse -Force
$licenses = Join-Path $projectRoot 'licenses'
if (Test-Path -LiteralPath $licenses) {
  Copy-Item -LiteralPath $licenses -Destination $bundle -Recurse -Force
}
$corresponding = Join-Path $bundle 'source'
New-Item -ItemType Directory -Path $corresponding -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $projectRoot 'native') -Destination $corresponding -Recurse -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'third_party') -Destination $corresponding -Recurse -Force
New-Item -ItemType Directory -Path (Join-Path $corresponding 'scripts') -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $projectRoot 'scripts\build-fastcopy.ps1') -Destination (Join-Path $corresponding 'scripts') -Force
$worker = Join-Path $bundle 'engines\fastcopy\cam_fastcopy_worker.exe'
if (-not (Test-Path -LiteralPath $worker)) { throw 'Embedded engine is missing; refusing to package a partial build.' }
$archive = Join-Path $release 'CAM-2.2.0-win64.zip'
Compress-Archive -LiteralPath $bundle -DestinationPath $archive -Force
Get-FileHash -LiteralPath $archive -Algorithm SHA256
